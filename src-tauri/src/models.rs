use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum AppRole {
    #[default]
    Idle,
    Sender,
    Receiver,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalDeviceInfo {
    pub device_id: String,
    pub hostname: String,
    pub ip: String,
    pub control_port: u16,
    pub os: String,
    pub is_mock_platform: bool,
    pub is_admin: bool,
    pub version: String,
    pub running_conflicting_apps: Vec<String>,
    pub initial_role: Option<AppRole>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerInfo {
    pub device_id: String,
    pub hostname: String,
    pub ip: String,
    pub control_port: u16,
    pub role: AppRole,
    pub version: String,
    pub os: String,
    pub is_mock: bool,
    pub last_seen_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetFolder {
    pub id: String,
    pub name: String,
    pub category: String, // "system" | "app" | "custom"
    pub path: String,
    pub exists: bool,
    pub estimated_hint: Option<String>,
    pub selected: bool,
    pub is_mock: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedFolder {
    pub id: String,
    pub name: String,
    pub path: String,
    pub share_name: Option<String>,
    pub file_count: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgressEvent {
    pub scanning: bool,
    pub current_path: String,
    pub files_found: u64,
    pub bytes_found: u64,
    pub folders: Vec<SelectedFolder>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequestPayload {
    pub receiver_device_id: String,
    pub receiver_hostname: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequestResponse {
    pub pair_id: String,
    pub salt_hex: String,
    pub sender_hostname: String,
    pub expires_in_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairVerifyPayload {
    pub pair_id: String,
    pub receiver_device_id: String,
    pub proof_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairVerifyResponse {
    pub session_token: String,
    pub sender_hostname: String,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncryptedBlob {
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmbShareSpec {
    pub share_name: String,
    pub folder_name: String,
    pub source_path: String,
    pub file_count: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmbCredentials {
    pub username: String,
    pub password: String,
    pub host_ip: String,
    pub shares: Vec<SmbShareSpec>,
    pub exclude_dirs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferManifestResponse {
    pub ready: bool,
    pub sender_hostname: String,
    pub folders: Vec<SmbShareSpec>,
    pub total_files: u64,
    pub total_bytes: u64,
    pub exclude_dirs: Vec<String>,
    pub encrypted_credentials: Option<EncryptedBlob>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiverManifestSummary {
    pub ready: bool,
    pub sender_hostname: String,
    pub folders: Vec<SmbShareSpec>,
    pub total_files: u64,
    pub total_bytes: u64,
    pub exclude_dirs: Vec<String>,
    pub default_target_root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedFileItem {
    pub relative_path: String,
    pub source_path: String,
    pub target_path: String,
    pub share_name: String,
    pub error_code: Option<u32>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLineEvent {
    pub timestamp: String,
    pub level: String, // "info" | "warn" | "error"
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TransferStatus {
    #[default]
    Idle,
    Preparing,
    Connecting,
    Running,
    Paused,
    Retrying,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgressEvent {
    pub status: TransferStatus,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub total_files: u64,
    pub transferred_files: u64,
    pub speed_bps: u64,
    pub avg_speed_bps: u64,
    pub eta_seconds: Option<u64>,
    pub current_file: String,
    pub elapsed_seconds: u64,
    pub failed_files: Vec<FailedFileItem>,
    pub cleanup_verified: bool,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpaceInfo {
    pub target_path: String,
    pub available_bytes: u64,
    pub total_bytes: u64,
    pub sufficient: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CleanupJournal {
    pub created_at: String,
    pub temp_username: Option<String>,
    pub share_names: Vec<String>,
    pub acl_paths: Vec<String>,
    pub firewall_rule_name: Option<String>,
    #[serde(default)]
    pub extra_firewall_rules: Vec<String>,
    pub mounted_ipc_target: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SenderSessionStatus {
    pub active: bool,
    pub is_admin: bool,
    pub phase: String,
    pub pending_pin: Option<String>,
    pub pending_peer_hostname: Option<String>,
    pub pending_peer_ip: Option<String>,
    pub paired_peer: Option<String>,
    pub temp_username: Option<String>,
    pub active_shares: Vec<String>,
    pub firewall_rule: Option<String>,
    pub receiver_progress: Option<TransferProgressEvent>,
    pub cleanup_steps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequestedEvent {
    pub pair_id: String,
    pub pin: String,
    pub peer_hostname: String,
    pub peer_ip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedEvent {
    pub peer_hostname: String,
    pub peer_ip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishPayload {
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishResponse {
    pub cleaned: bool,
    pub steps: Vec<String>,
}
