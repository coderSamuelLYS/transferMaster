pub mod commands;
pub mod crypto;
pub mod discovery;
pub mod models;
pub mod parser;
pub mod platform;
pub mod scanner;
pub mod server;
pub mod state;

use std::sync::Arc;
use tauri::Manager;
use uuid::Uuid;

use crate::{
    crypto::generate_pin,
    discovery::{detect_lan_ipv4_and_broadcasts, start_discovery, DEFAULT_UDP_PORT},
    models::AppRole,
    platform::{
        create_smb_manager, create_transfer_engine, windows_commands::parse_startup_args,
    },
    server::{start_server, DEFAULT_CONTROL_PORT},
    state::AppState,
};

fn resolve_hostname() -> String {
    sysinfo::System::host_name().unwrap_or_else(|| "transferMaster-Device".to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let (arg_role, orig_profile) = parse_startup_args(&args);
    let initial_role = match arg_role.as_deref() {
        Some("sender") => Some(AppRole::Sender),
        Some("receiver") => Some(AppRole::Receiver),
        _ => None,
    };
    let standby_pin = if initial_role == Some(AppRole::Sender) {
        Some(generate_pin())
    } else {
        None
    };

    let udp_port = std::env::var("TRANSFER_MASTER_UDP_PORT")
        .or_else(|_| std::env::var("LANSWIFT_UDP_PORT"))
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(DEFAULT_UDP_PORT);

    let device_id = Uuid::new_v4().to_string();
    let hostname = resolve_hostname();
    let (local_ip, _) = detect_lan_ipv4_and_broadcasts();
    let smb_manager = create_smb_manager();
    let transfer_engine = create_transfer_engine();

    let app_state = Arc::new(AppState::with_startup_options(
        device_id,
        hostname,
        local_ip,
        DEFAULT_CONTROL_PORT,
        udp_port,
        initial_role,
        orig_profile,
        standby_pin,
        smb_manager,
        transfer_engine,
    ));

    let exit_state = app_state.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state.clone())
        .setup(move |app| {
            let setup_state = app.state::<Arc<AppState>>().inner().clone();
            let handle = app.handle().clone();

            tauri::async_runtime::spawn(async move {
                *setup_state.app_handle.write().await = Some(handle);

                if let Ok(steps) = setup_state.smb_manager.recover_stale_resources().await {
                    if !steps.is_empty() {
                        *setup_state.recovery_notice.write().await = steps;
                    }
                }

                match start_server(setup_state.clone()).await {
                    Ok(bound_port) => {
                        if setup_state.initial_role == Some(AppRole::Sender) {
                            let _ = setup_state
                                .smb_manager
                                .open_control_firewall(setup_state.udp_port, bound_port)
                                .await;
                        }
                    }
                    Err(e) => {
                        eprintln!("[transferMaster startup server error] {e}");
                    }
                }

                start_discovery(setup_state);
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_local_device_info,
            commands::get_recovery_notice,
            commands::set_role,
            commands::get_discovered_peers,
            commands::probe_manual_peer,
            commands::get_smart_presets,
            commands::scan_selected_folders,
            commands::request_admin_elevation,
            commands::sender_start_sharing,
            commands::sender_simulate_pair_request,
            commands::sender_stop_and_cleanup,
            commands::sender_get_status,
            commands::receiver_request_pair,
            commands::receiver_verify_pair,
            commands::receiver_fetch_manifest,
            commands::receiver_check_disk_space,
            commands::receiver_start_transfer,
            commands::receiver_pause_transfer,
            commands::receiver_resume_transfer,
            commands::receiver_cancel_transfer,
            commands::receiver_retry_failed,
            commands::receiver_finish_and_cleanup,
        ])
        .build(tauri::generate_context!())
        .expect("error while building transferMaster application");

    app.run(move |_app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            tauri::async_runtime::block_on(async {
                let _ = exit_state.smb_manager.cleanup().await;
            });
        }
    });
}
