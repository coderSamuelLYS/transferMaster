pub mod windows_commands;

#[cfg(not(target_os = "windows"))]
pub mod mock;
#[cfg(target_os = "windows")]
pub mod windows;

use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc,
};
use async_trait::async_trait;
use tokio::sync::Notify;

use crate::models::{
    FailedFileItem, SelectedFolder, SmbCredentials, SmbShareSpec, TransferProgressEvent,
};

#[derive(Debug, Default)]
pub struct TransferControl {
    pub pause_flag: AtomicBool,
    pub cancel_flag: AtomicBool,
    pub active_pid: AtomicU32,
    pub notify: Notify,
}

impl TransferControl {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn request_pause(&self) {
        self.pause_flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn request_resume(&self) {
        self.pause_flag.store(false, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn request_cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.pause_flag.store(false, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_paused(&self) -> bool {
        self.pause_flag.load(Ordering::SeqCst)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel_flag.load(Ordering::SeqCst)
    }
}

#[async_trait]
pub trait SmbManager: Send + Sync {
    async fn is_admin(&self) -> bool;

    async fn request_elevation(&self, orig_profile: Option<String>) -> Result<(), String>;

    /// Opens temporary Windows inbound firewall rules for discovery UDP & control TCP ports when elevated.
    async fn open_control_firewall(&self, udp_port: u16, tcp_port: u16) -> Result<(), String>;

    /// Creates temporary restricted user, grants NTFS read ACL + SMB read share, opens scoped firewall rule,
    /// and writes write-ahead state.json journal.
    /// Returns `(username, password, shares, firewall_rule_name)`.
    async fn prepare_shares(
        &self,
        folders: &[SelectedFolder],
        host_ip: &str,
        peer_ip: Option<&str>,
    ) -> Result<(String, String, Vec<SmbShareSpec>, String), String>;

    /// Cleans up all temporary shares, NTFS ACLs, firewall rule, and local account, then clears state.json.
    async fn cleanup(&self) -> Result<Vec<String>, String>;

    /// Recovers and cleans up any orphaned resources recorded in state.json from an unexpected crash.
    async fn recover_stale_resources(&self) -> Result<Vec<String>, String>;
}

#[async_trait]
pub trait TransferEngine: Send + Sync {
    async fn start_transfer(
        &self,
        creds: SmbCredentials,
        target_root: String,
        total_files: u64,
        total_bytes: u64,
        app_handle: tauri::AppHandle,
        control: Arc<TransferControl>,
    ) -> Result<TransferProgressEvent, String>;

    async fn retry_failed(
        &self,
        creds: SmbCredentials,
        failed_items: Vec<FailedFileItem>,
        app_handle: tauri::AppHandle,
        control: Arc<TransferControl>,
    ) -> Result<Vec<FailedFileItem>, String>;

    async fn disconnect_mount(&self, host_ip: &str) -> Result<(), String>;
}

pub fn create_smb_manager() -> Arc<dyn SmbManager> {
    #[cfg(target_os = "windows")]
    {
        Arc::new(windows::WindowsSmbManager::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Arc::new(mock::MockSmbManager::new())
    }
}

pub fn create_transfer_engine() -> Arc<dyn TransferEngine> {
    #[cfg(target_os = "windows")]
    {
        Arc::new(windows::WindowsTransferEngine::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Arc::new(mock::MockTransferEngine::new())
    }
}
