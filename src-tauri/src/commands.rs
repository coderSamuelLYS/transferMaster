use std::{
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
    time::Duration,
};

use chrono::Utc;
use tauri::{Emitter, State};

use crate::{
    crypto::{
        compute_pin_proof, derive_session_aes_key, encrypt_json, generate_pin, generate_salt_hex,
        generate_session_token,
    },
    discovery::mock_peer_entry,
    models::{
        AppRole, DiskSpaceInfo, FailedFileItem, FinishPayload, FinishResponse, LocalDeviceInfo,
        PairRequestPayload, PairRequestResponse, PairRequestedEvent, PairVerifyPayload,
        PairVerifyResponse, PairedEvent, PeerInfo, PresetFolder, ReceiverManifestSummary,
        SelectedFolder, SenderSessionStatus, SmbCredentials, SmbShareSpec, TransferManifestResponse,
        TransferProgressEvent, TransferStatus,
    },
    platform::TransferControl,
    scanner::{
        check_disk_space, default_exclude_dirs, detect_running_conflicting_apps,
        detect_smart_presets, scan_folders,
    },
    server::HealthResponse,
    state::AppState,
};

fn default_receiver_root() -> String {
    if cfg!(target_os = "windows") {
        r"C:\transferMaster_Migrated".to_string()
    } else {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("transferMaster_Migrated")
            .to_string_lossy()
            .to_string()
    }
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))
}

async fn extract_http_error(resp: reqwest::Response) -> String {
    let status = resp.status();
    if let Ok(val) = resp.json::<serde_json::Value>().await {
        if let Some(msg) = val.get("error").and_then(|v| v.as_str()) {
            return msg.to_string();
        }
    }
    format!("请求失败 (HTTP {status})")
}

#[tauri::command]
pub async fn get_local_device_info(state: State<'_, Arc<AppState>>) -> Result<LocalDeviceInfo, String> {
    let ip = state.local_ip.read().await.clone();
    let port = *state.control_port.read().await;
    let is_admin = state.smb_manager.is_admin().await;
    let conflicting = tokio::task::spawn_blocking(detect_running_conflicting_apps)
        .await
        .unwrap_or_default();

    Ok(LocalDeviceInfo {
        device_id: state.device_id.clone(),
        hostname: state.hostname.clone(),
        ip,
        control_port: port,
        os: std::env::consts::OS.to_string(),
        is_mock_platform: cfg!(not(target_os = "windows")),
        is_admin,
        version: env!("CARGO_PKG_VERSION").to_string(),
        running_conflicting_apps: conflicting,
        initial_role: state.initial_role,
    })
}

#[tauri::command]
pub async fn get_recovery_notice(state: State<'_, Arc<AppState>>) -> Result<Vec<String>, String> {
    Ok(state.recovery_notice.read().await.clone())
}

#[tauri::command]
pub async fn set_role(state: State<'_, Arc<AppState>>, role: AppRole) -> Result<(), String> {
    let current = *state.role.read().await;
    if current == AppRole::Sender && role != AppRole::Sender {
        let _ = state.smb_manager.cleanup().await;
        let mut s = state.sender.write().await;
        s.active = false;
        s.phase = "idle".to_string();
        s.smb_creds = None;
        s.session = None;
        s.challenge = None;
        s.standby_pin = None;
    }
    *state.role.write().await = role;

    if role == AppRole::Sender {
        {
            let mut s = state.sender.write().await;
            if s.standby_pin.is_none() {
                s.standby_pin = Some(generate_pin());
            }
        }
        let tcp_port = *state.control_port.read().await;
        let _ = state
            .smb_manager
            .open_control_firewall(state.udp_port, tcp_port)
            .await;
    }
    Ok(())
}

#[tauri::command]
pub async fn get_discovered_peers(
    state: State<'_, Arc<AppState>>,
    include_mock: bool,
) -> Result<Vec<PeerInfo>, String> {
    let mut list: Vec<PeerInfo> = state.peers.read().await.values().cloned().collect();
    list.sort_by(|a, b| a.hostname.cmp(&b.hostname));

    if cfg!(not(target_os = "windows")) && include_mock {
        list.push(mock_peer_entry());
    }

    Ok(list)
}

#[tauri::command]
pub async fn probe_manual_peer(
    state: State<'_, Arc<AppState>>,
    ip: String,
    port: u16,
) -> Result<PeerInfo, String> {
    let clean_ip = ip.trim().to_string();
    let url = format!("http://{clean_ip}:{port}/api/health");
    let resp = http_client()?
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("无法连接到 {clean_ip}:{port} ({e})"))?;

    if !resp.status().is_success() {
        return Err(extract_http_error(resp).await);
    }

    let health: HealthResponse = resp
        .json()
        .await
        .map_err(|e| format!("解析设备信息失败: {e}"))?;

    if health.device_id == state.device_id {
        return Err("不能连接当前正在使用的本机实例".to_string());
    }

    let peer = PeerInfo {
        device_id: health.device_id.clone(),
        hostname: health.hostname,
        ip: clean_ip,
        control_port: port,
        role: health.role,
        version: health.version,
        os: health.os,
        is_mock: false,
        last_seen_ms: Utc::now().timestamp_millis(),
    };
    state
        .peers
        .write()
        .await
        .insert(peer.device_id.clone(), peer.clone());
    Ok(peer)
}

#[tauri::command]
pub async fn get_smart_presets(state: State<'_, Arc<AppState>>) -> Result<Vec<PresetFolder>, String> {
    let orig_profile = state
        .orig_profile
        .clone()
        .or_else(|| std::env::var("LANSWIFT_ORIG_USERPROFILE").ok());
    tokio::task::spawn_blocking(move || detect_smart_presets(orig_profile.as_deref()))
        .await
        .map_err(|e| format!("探测预设目录失败: {e}"))
}

#[tauri::command]
pub async fn scan_selected_folders(
    state: State<'_, Arc<AppState>>,
    app: tauri::AppHandle,
    folders: Vec<SelectedFolder>,
    exclude_dirs: Vec<String>,
) -> Result<Vec<SelectedFolder>, String> {
    if let Some(prev) = state.scan_cancel.write().await.take() {
        prev.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    let cancel_flag = Arc::new(AtomicBool::new(false));
    *state.scan_cancel.write().await = Some(cancel_flag.clone());

    let app_clone = app.clone();
    tokio::task::spawn_blocking(move || {
        scan_folders(folders, exclude_dirs, cancel_flag, |ev| {
            let _ = app_clone.emit("scan:progress", &ev);
        })
    })
    .await
    .map_err(|e| format!("扫描线程异常: {e}"))?
}

#[tauri::command]
pub async fn request_admin_elevation(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let orig_profile = dirs::home_dir().map(|p| p.to_string_lossy().to_string());
    state.smb_manager.request_elevation(orig_profile).await
}

#[tauri::command]
pub async fn sender_start_sharing(
    state: State<'_, Arc<AppState>>,
    folders: Vec<SelectedFolder>,
    exclude_dirs: Vec<String>,
) -> Result<SenderSessionStatus, String> {
    if folders.is_empty() {
        return Err("请至少选择一个待迁移目录".to_string());
    }
    if !state.smb_manager.is_admin().await {
        return Err("Windows 共享创建需要管理员权限，请先点击提权重启".to_string());
    }

    *state.role.write().await = AppRole::Sender;
    let host_ip = state.local_ip.read().await.clone();
    let paired_peer_ip = state
        .sender
        .read()
        .await
        .session
        .as_ref()
        .map(|sess| sess.peer_ip.clone());

    let (username, password, shares, firewall_rule) = state
        .smb_manager
        .prepare_shares(&folders, &host_ip, paired_peer_ip.as_deref())
        .await?;

    let total_files: u64 = shares.iter().map(|s| s.file_count).sum();
    let total_bytes: u64 = shares.iter().map(|s| s.total_bytes).sum();

    let creds = SmbCredentials {
        username: username.clone(),
        password,
        host_ip,
        shares: shares.clone(),
        exclude_dirs: exclude_dirs.clone(),
    };

    {
        let mut s = state.sender.write().await;
        s.active = true;
        s.phase = "sharing".to_string();
        s.selected_folders = folders;
        s.exclude_dirs = exclude_dirs;
        s.total_files = total_files;
        s.total_bytes = total_bytes;
        s.smb_creds = Some(creds);
        s.firewall_rule = Some(firewall_rule.clone());
        s.cleanup_steps.clear();
        s.receiver_progress = None;
    }

    sender_get_status(state).await
}

#[tauri::command]
pub async fn sender_simulate_pair_request(
    state: State<'_, Arc<AppState>>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let pin = generate_pin();
    let pair_id = uuid::Uuid::new_v4().to_string();
    let peer_hostname = "WIN11-NEW-LAPTOP (模拟)".to_string();
    let peer_ip = "192.168.1.166".to_string();

    {
        let mut s = state.sender.write().await;
        if !s.active {
            return Err("请先启动安全共享服务".to_string());
        }
        s.phase = "pairing".to_string();
        s.challenge = Some(crate::state::ActivePairChallenge {
            pair_id: pair_id.clone(),
            pin: pin.clone(),
            salt_hex: generate_salt_hex(),
            receiver_device_id: "mock-recv-01".into(),
            receiver_hostname: peer_hostname.clone(),
            receiver_ip: peer_ip.clone(),
            attempts: 0,
            created_at: std::time::Instant::now(),
        });
    }

    let _ = app.emit(
        "sender:pair_requested",
        PairRequestedEvent {
            pair_id,
            pin,
            peer_hostname: peer_hostname.clone(),
            peer_ip: peer_ip.clone(),
        },
    );

    // Simulate the receiver verifying the PIN and pulling data over ~6s
    let state_bg = state.inner().clone();
    let app_bg = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1600)).await;
        {
            let mut s = state_bg.sender.write().await;
            if !s.active {
                return;
            }
            s.challenge = None;
            s.phase = "transferring".to_string();
            s.session = Some(crate::state::ActiveSession {
                session_token: "mock-session".into(),
                aes_key: [0u8; 32],
                peer_hostname: peer_hostname.clone(),
                peer_ip: peer_ip.clone(),
                expires_at_ms: Utc::now().timestamp_millis() + 600_000,
            });
        }
        let _ = app_bg.emit(
            "sender:paired",
            PairedEvent {
                peer_hostname: peer_hostname.clone(),
                peer_ip: peer_ip.clone(),
            },
        );

        let total_bytes = state_bg.sender.read().await.total_bytes.max(100 * 1024 * 1024);
        let total_files = state_bg.sender.read().await.total_files.max(120);

        for i in 1..=10u64 {
            tokio::time::sleep(Duration::from_millis(450)).await;
            if !state_bg.sender.read().await.active {
                return;
            }
            let prog = TransferProgressEvent {
                status: if i == 10 {
                    TransferStatus::Completed
                } else {
                    TransferStatus::Running
                },
                total_bytes,
                transferred_bytes: (total_bytes * i) / 10,
                total_files,
                transferred_files: (total_files * i) / 10,
                speed_bps: if i == 10 { 0 } else { 195_000_000 },
                avg_speed_bps: 185_000_000,
                eta_seconds: Some(10 - i),
                current_file: format!("Desktop\\项目文件_{i}.zip"),
                elapsed_seconds: i / 2,
                failed_files: Vec::new(),
                cleanup_verified: false,
                error_message: None,
            };
            state_bg.sender.write().await.receiver_progress = Some(prog.clone());
            let _ = app_bg.emit("sender:receiver_progress", &prog);
        }

        tokio::time::sleep(Duration::from_millis(700)).await;
        if state_bg.sender.read().await.active {
            let steps = state_bg.smb_manager.cleanup().await.unwrap_or_default();
            let mut s = state_bg.sender.write().await;
            s.active = false;
            s.phase = "completed_cleaned".to_string();
            s.smb_creds = None;
            s.session = None;
            s.cleanup_steps = steps.clone();
            let _ = app_bg.emit("sender:finished", &steps);
        }
    });

    Ok(())
}

#[tauri::command]
pub async fn sender_stop_and_cleanup(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<String>, String> {
    let steps = state.smb_manager.cleanup().await?;
    let mut s = state.sender.write().await;
    s.active = false;
    s.phase = "idle".to_string();
    s.smb_creds = None;
    s.session = None;
    s.challenge = None;
    s.cleanup_steps = steps.clone();
    Ok(steps)
}

#[tauri::command]
pub async fn sender_get_status(
    state: State<'_, Arc<AppState>>,
) -> Result<SenderSessionStatus, String> {
    let is_admin = state.smb_manager.is_admin().await;
    let s = state.sender.read().await;
    Ok(SenderSessionStatus {
        active: s.active,
        is_admin,
        phase: s.phase.clone(),
        pending_pin: s
            .challenge
            .as_ref()
            .map(|c| c.pin.clone())
            .or_else(|| s.standby_pin.clone()),
        pending_peer_hostname: s.challenge.as_ref().map(|c| c.receiver_hostname.clone()),
        pending_peer_ip: s.challenge.as_ref().map(|c| c.receiver_ip.clone()),
        paired_peer: s.session.as_ref().map(|sess| sess.peer_hostname.clone()),
        temp_username: s.smb_creds.as_ref().map(|c| c.username.clone()),
        active_shares: s
            .smb_creds
            .as_ref()
            .map(|c| c.shares.iter().map(|sh| sh.share_name.clone()).collect())
            .unwrap_or_default(),
        firewall_rule: s.firewall_rule.clone(),
        receiver_progress: s.receiver_progress.clone(),
        cleanup_steps: s.cleanup_steps.clone(),
    })
}

#[tauri::command]
pub async fn receiver_request_pair(
    state: State<'_, Arc<AppState>>,
    peer_ip: String,
    peer_port: u16,
    is_mock: bool,
) -> Result<PairRequestResponse, String> {
    *state.role.write().await = AppRole::Receiver;

    if is_mock {
        let pair_id = uuid::Uuid::new_v4().to_string();
        let salt_hex = generate_salt_hex();
        let mut r = state.receiver.write().await;
        r.peer_ip = Some(peer_ip);
        r.peer_port = Some(peer_port);
        r.peer_is_mock = true;
        r.mock_challenge_pin = Some("123456".to_string());
        r.mock_challenge_salt = Some(salt_hex.clone());
        r.mock_challenge_pair_id = Some(pair_id.clone());

        return Ok(PairRequestResponse {
            pair_id,
            salt_hex,
            sender_hostname: "WIN11-WORKSTATION-OLD".to_string(),
            expires_in_secs: 300,
        });
    }

    let url = format!("http://{peer_ip}:{peer_port}/api/pair/request");
    let resp = http_client()?
        .post(&url)
        .json(&PairRequestPayload {
            receiver_device_id: state.device_id.clone(),
            receiver_hostname: state.hostname.clone(),
        })
        .send()
        .await
        .map_err(|e| format!("连接发送端失败: {e}"))?;

    if !resp.status().is_success() {
        return Err(extract_http_error(resp).await);
    }
    let data: PairRequestResponse = resp
        .json()
        .await
        .map_err(|e| format!("解析配对响应失败: {e}"))?;

    let mut r = state.receiver.write().await;
    r.peer_ip = Some(peer_ip);
    r.peer_port = Some(peer_port);
    r.peer_is_mock = false;
    Ok(data)
}

#[tauri::command]
pub async fn receiver_verify_pair(
    state: State<'_, Arc<AppState>>,
    peer_ip: String,
    peer_port: u16,
    pair_id: String,
    salt_hex: String,
    pin: String,
    is_mock: bool,
) -> Result<PairVerifyResponse, String> {
    let proof_hex = compute_pin_proof(&pin, &salt_hex, &pair_id, &state.device_id);

    if is_mock {
        let expected = state
            .receiver
            .read()
            .await
            .mock_challenge_pin
            .clone()
            .unwrap_or_else(|| "123456".to_string());
        if pin.trim() != expected {
            return Err("模拟设备配对码错误，请输入 123456".to_string());
        }
        let token = generate_session_token();
        let aes_key = derive_session_aes_key(&pin, &salt_hex, &token);
        let mut r = state.receiver.write().await;
        r.session_token = Some(token.clone());
        r.aes_key = Some(aes_key);
        return Ok(PairVerifyResponse {
            session_token: token,
            sender_hostname: "WIN11-WORKSTATION-OLD".to_string(),
            expires_at_ms: Utc::now().timestamp_millis() + 3_600_000,
        });
    }

    let url = format!("http://{peer_ip}:{peer_port}/api/pair/verify");
    let resp = http_client()?
        .post(&url)
        .json(&PairVerifyPayload {
            pair_id,
            receiver_device_id: state.device_id.clone(),
            proof_hex,
        })
        .send()
        .await
        .map_err(|e| format!("验证配对码请求失败: {e}"))?;

    if !resp.status().is_success() {
        return Err(extract_http_error(resp).await);
    }

    let data: PairVerifyResponse = resp
        .json()
        .await
        .map_err(|e| format!("解析验证结果失败: {e}"))?;
    let aes_key = derive_session_aes_key(&pin, &salt_hex, &data.session_token);

    let mut r = state.receiver.write().await;
    r.session_token = Some(data.session_token.clone());
    r.aes_key = Some(aes_key);
    Ok(data)
}

#[tauri::command]
pub async fn receiver_fetch_manifest(
    state: State<'_, Arc<AppState>>,
    peer_ip: String,
    peer_port: u16,
    is_mock: bool,
) -> Result<ReceiverManifestSummary, String> {
    let (token, aes_key) = {
        let r = state.receiver.read().await;
        (
            r.session_token.clone().ok_or("会话未建立")?,
            r.aes_key.ok_or("会话密钥缺失")?,
        )
    };

    if is_mock {
        let shares = vec![
            SmbShareSpec {
                share_name: "TM_MOCK_0".into(),
                folder_name: "Desktop".into(),
                source_path: r"C:\Users\Alice\Desktop".into(),
                file_count: 148,
                total_bytes: 342_000_000,
            },
            SmbShareSpec {
                share_name: "TM_MOCK_1".into(),
                folder_name: "Documents".into(),
                source_path: r"C:\Users\Alice\Documents".into(),
                file_count: 512,
                total_bytes: 820_000_000,
            },
            SmbShareSpec {
                share_name: "TM_MOCK_2".into(),
                folder_name: "WeChat Files".into(),
                source_path: r"C:\Users\Alice\Documents\WeChat Files".into(),
                file_count: 1_240,
                total_bytes: 1_975_684_956,
            },
        ];
        let total_files: u64 = shares.iter().map(|s| s.file_count).sum();
        let total_bytes: u64 = shares.iter().map(|s| s.total_bytes).sum();
        let creds = SmbCredentials {
            username: "TM_Tmp_MOCK".into(),
            password: "MockPassword!123".into(),
            host_ip: peer_ip,
            shares: shares.clone(),
            exclude_dirs: default_exclude_dirs(),
        };
        // Exercise real AES encryption/decryption even in mock path
        let encrypted = encrypt_json(&aes_key, &creds)?;
        let decrypted: SmbCredentials = crate::crypto::decrypt_json(&aes_key, &encrypted)?;

        let mut r = state.receiver.write().await;
        r.creds = Some(decrypted);
        r.total_files = total_files;
        r.total_bytes = total_bytes;

        return Ok(ReceiverManifestSummary {
            ready: true,
            sender_hostname: "WIN11-WORKSTATION-OLD".into(),
            folders: shares,
            total_files,
            total_bytes,
            exclude_dirs: default_exclude_dirs(),
            default_target_root: default_receiver_root(),
        });
    }

    let url = format!("http://{peer_ip}:{peer_port}/api/transfer/manifest");
    let resp = http_client()?
        .get(&url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("获取迁移清单失败: {e}"))?;

    if !resp.status().is_success() {
        return Err(extract_http_error(resp).await);
    }

    let mf: TransferManifestResponse = resp
        .json()
        .await
        .map_err(|e| format!("解析迁移清单失败: {e}"))?;

    if mf.ready {
        if let Some(blob) = mf.encrypted_credentials.as_ref() {
            let creds: SmbCredentials = crate::crypto::decrypt_json(&aes_key, blob)?;
            let mut r = state.receiver.write().await;
            r.creds = Some(creds);
            r.total_files = mf.total_files;
            r.total_bytes = mf.total_bytes;
        }
    }

    Ok(ReceiverManifestSummary {
        ready: mf.ready,
        sender_hostname: mf.sender_hostname,
        folders: mf.folders,
        total_files: mf.total_files,
        total_bytes: mf.total_bytes,
        exclude_dirs: mf.exclude_dirs,
        default_target_root: default_receiver_root(),
    })
}

#[tauri::command]
pub async fn receiver_check_disk_space(
    target_path: String,
    required_bytes: u64,
) -> Result<DiskSpaceInfo, String> {
    tokio::task::spawn_blocking(move || check_disk_space(&target_path, required_bytes))
        .await
        .map_err(|e| format!("检查磁盘空间失败: {e}"))
}

#[tauri::command]
pub async fn receiver_start_transfer(
    state: State<'_, Arc<AppState>>,
    app: tauri::AppHandle,
    target_root: String,
) -> Result<(), String> {
    let (creds, total_files, total_bytes, peer_ip, peer_port, token, is_mock) = {
        let r = state.receiver.read().await;
        (
            r.creds.clone().ok_or("发送端尚未准备就绪，请等待发送端启动共享")?,
            r.total_files,
            r.total_bytes,
            r.peer_ip.clone().unwrap_or_default(),
            r.peer_port.unwrap_or(48556),
            r.session_token.clone().unwrap_or_default(),
            r.peer_is_mock,
        )
    };

    let control = Arc::new(TransferControl::new());
    *state.transfer_control.write().await = Some(control.clone());

    let state_bg = state.inner().clone();
    let app_bg = app.clone();

    tokio::spawn(async move {
        // Periodic progress reporter to sender's control plane
        let reporter_state = state_bg.clone();
        let reporter_cancel = control.clone();
        let reporter_handle = if !is_mock && !peer_ip.is_empty() && !token.is_empty() {
            Some(tokio::spawn(async move {
                let client = http_client().ok();
                let mut tick = tokio::time::interval(Duration::from_millis(800));
                while !reporter_cancel.is_cancelled() {
                    tick.tick().await;
                    let prog = reporter_state.receiver.read().await.latest_progress.clone();
                    if let (Some(c), Some(p)) = (client.as_ref(), prog) {
                        let url = format!("http://{peer_ip}:{peer_port}/api/transfer/progress");
                        let _ = c.post(&url).bearer_auth(&token).json(&p).send().await;
                        if matches!(
                            p.status,
                            TransferStatus::Completed | TransferStatus::Cancelled | TransferStatus::Failed
                        ) {
                            break;
                        }
                    }
                }
            }))
        } else {
            None
        };

        let result = state_bg
            .transfer_engine
            .start_transfer(creds, target_root, total_files, total_bytes, app_bg.clone(), control)
            .await;

        match result {
            Ok(prog) => {
                state_bg.receiver.write().await.latest_progress = Some(prog.clone());
                let _ = app_bg.emit("transfer:progress", &prog);
            }
            Err(err) => {
                let failed_prog = TransferProgressEvent {
                    status: TransferStatus::Failed,
                    total_bytes,
                    total_files,
                    error_message: Some(err),
                    ..Default::default()
                };
                state_bg.receiver.write().await.latest_progress = Some(failed_prog.clone());
                let _ = app_bg.emit("transfer:progress", &failed_prog);
            }
        }

        if let Some(h) = reporter_handle {
            h.abort();
        }
    });

    Ok(())
}

#[tauri::command]
pub async fn receiver_pause_transfer(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    if let Some(ctrl) = state.transfer_control.read().await.as_ref() {
        ctrl.request_pause();
    }
    Ok(())
}

#[tauri::command]
pub async fn receiver_resume_transfer(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    if let Some(ctrl) = state.transfer_control.read().await.as_ref() {
        ctrl.request_resume();
    }
    Ok(())
}

#[tauri::command]
pub async fn receiver_cancel_transfer(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    if let Some(ctrl) = state.transfer_control.read().await.as_ref() {
        ctrl.request_cancel();
    }
    Ok(())
}

#[tauri::command]
pub async fn receiver_retry_failed(
    state: State<'_, Arc<AppState>>,
    app: tauri::AppHandle,
    failed_items: Vec<FailedFileItem>,
) -> Result<Vec<FailedFileItem>, String> {
    let creds = state
        .receiver
        .read()
        .await
        .creds
        .clone()
        .ok_or("未找到当前传输凭据")?;

    let ctrl = state
        .transfer_control
        .read()
        .await
        .clone()
        .unwrap_or_else(|| Arc::new(TransferControl::new()));

    let remaining = state
        .transfer_engine
        .retry_failed(creds, failed_items, app, ctrl)
        .await?;

    if let Some(prog) = state.receiver.write().await.latest_progress.as_mut() {
        prog.failed_files = remaining.clone();
    }
    Ok(remaining)
}

#[tauri::command]
pub async fn receiver_finish_and_cleanup(
    state: State<'_, Arc<AppState>>,
    cancelled: bool,
) -> Result<FinishResponse, String> {
    let (creds, peer_ip, peer_port, token, is_mock) = {
        let r = state.receiver.read().await;
        (
            r.creds.clone(),
            r.peer_ip.clone().unwrap_or_default(),
            r.peer_port.unwrap_or(48556),
            r.session_token.clone().unwrap_or_default(),
            r.peer_is_mock,
        )
    };

    if let Some(c) = creds {
        let _ = state.transfer_engine.disconnect_mount(&c.host_ip).await;
    }

    if is_mock {
        let mut r = state.receiver.write().await;
        r.creds = None;
        r.session_token = None;
        return Ok(FinishResponse {
            cleaned: true,
            steps: vec![
                "已断开 SMB 网络挂载".into(),
                "旧电脑已移除临时 SMB 共享与 NTFS ACL".into(),
                "旧电脑已删除临时账号 TM_Tmp_MOCK".into(),
            ],
        });
    }

    if !peer_ip.is_empty() && !token.is_empty() {
        let url = format!("http://{peer_ip}:{peer_port}/api/transfer/finish");
        let resp = http_client()?
            .post(&url)
            .bearer_auth(&token)
            .json(&FinishPayload { cancelled })
            .send()
            .await
            .map_err(|e| format!("通知发送端清理失败: {e}"))?;

        if resp.status().is_success() {
            let fin: FinishResponse = resp
                .json()
                .await
                .map_err(|e| format!("解析清理回执失败: {e}"))?;
            let mut r = state.receiver.write().await;
            r.creds = None;
            r.session_token = None;
            return Ok(fin);
        }
    }

    Ok(FinishResponse {
        cleaned: true,
        steps: vec!["已断开本地 SMB 挂载".into()],
    })
}
