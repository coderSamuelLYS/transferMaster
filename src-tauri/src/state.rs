use std::{
    collections::HashMap,
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};

use tokio::sync::RwLock;

use crate::{
    models::{
        AppRole, PeerInfo, SelectedFolder, SmbCredentials, TransferProgressEvent,
    },
    platform::{SmbManager, TransferControl, TransferEngine},
    scanner::default_exclude_dirs,
};

#[derive(Debug, Clone)]
pub struct ActivePairChallenge {
    pub pair_id: String,
    pub pin: String,
    pub salt_hex: String,
    pub receiver_device_id: String,
    pub receiver_hostname: String,
    pub receiver_ip: String,
    pub attempts: u8,
    pub created_at: Instant,
}

#[derive(Debug, Clone)]
pub struct ActiveSession {
    pub session_token: String,
    pub aes_key: [u8; 32],
    pub peer_hostname: String,
    pub peer_ip: String,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Default)]
pub struct SenderRuntimeState {
    pub active: bool,
    pub phase: String,
    pub selected_folders: Vec<SelectedFolder>,
    pub exclude_dirs: Vec<String>,
    pub total_files: u64,
    pub total_bytes: u64,
    pub smb_creds: Option<SmbCredentials>,
    pub firewall_rule: Option<String>,
    pub standby_pin: Option<String>,
    pub challenge: Option<ActivePairChallenge>,
    pub session: Option<ActiveSession>,
    pub receiver_progress: Option<TransferProgressEvent>,
    pub cleanup_steps: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ReceiverRuntimeState {
    pub peer_ip: Option<String>,
    pub peer_port: Option<u16>,
    pub peer_is_mock: bool,
    pub session_token: Option<String>,
    pub aes_key: Option<[u8; 32]>,
    pub creds: Option<SmbCredentials>,
    pub total_files: u64,
    pub total_bytes: u64,
    pub latest_progress: Option<TransferProgressEvent>,
    pub mock_challenge_pin: Option<String>,
    pub mock_challenge_salt: Option<String>,
    pub mock_challenge_pair_id: Option<String>,
}

pub struct AppState {
    pub device_id: String,
    pub hostname: String,
    pub local_ip: RwLock<String>,
    pub control_port: RwLock<u16>,
    pub udp_port: u16,
    pub initial_role: Option<AppRole>,
    pub orig_profile: Option<String>,
    pub role: RwLock<AppRole>,
    pub peers: RwLock<HashMap<String, PeerInfo>>,
    pub sender: RwLock<SenderRuntimeState>,
    pub receiver: RwLock<ReceiverRuntimeState>,
    pub smb_manager: Arc<dyn SmbManager>,
    pub transfer_engine: Arc<dyn TransferEngine>,
    pub transfer_control: RwLock<Option<Arc<TransferControl>>>,
    pub scan_cancel: RwLock<Option<Arc<AtomicBool>>>,
    pub app_handle: RwLock<Option<tauri::AppHandle>>,
    pub recovery_notice: RwLock<Vec<String>>,
}

impl AppState {
    pub fn new(
        device_id: String,
        hostname: String,
        local_ip: String,
        control_port: u16,
        smb_manager: Arc<dyn SmbManager>,
        transfer_engine: Arc<dyn TransferEngine>,
    ) -> Self {
        Self::with_startup_options(
            device_id,
            hostname,
            local_ip,
            control_port,
            crate::discovery::DEFAULT_UDP_PORT,
            None,
            None,
            None,
            smb_manager,
            transfer_engine,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_startup_options(
        device_id: String,
        hostname: String,
        local_ip: String,
        control_port: u16,
        udp_port: u16,
        initial_role: Option<AppRole>,
        orig_profile: Option<String>,
        standby_pin: Option<String>,
        smb_manager: Arc<dyn SmbManager>,
        transfer_engine: Arc<dyn TransferEngine>,
    ) -> Self {
        Self {
            device_id,
            hostname,
            local_ip: RwLock::new(local_ip),
            control_port: RwLock::new(control_port),
            udp_port,
            initial_role,
            orig_profile,
            role: RwLock::new(initial_role.unwrap_or(AppRole::Idle)),
            peers: RwLock::new(HashMap::new()),
            sender: RwLock::new(SenderRuntimeState {
                phase: "idle".to_string(),
                exclude_dirs: default_exclude_dirs(),
                standby_pin,
                ..Default::default()
            }),
            receiver: RwLock::new(ReceiverRuntimeState::default()),
            smb_manager,
            transfer_engine,
            transfer_control: RwLock::new(None),
            scan_cancel: RwLock::new(None),
            app_handle: RwLock::new(None),
            recovery_notice: RwLock::new(Vec::new()),
        }
    }
}
