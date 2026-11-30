use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use chrono::Utc;
use rand::Rng;
use tauri::Emitter;

use crate::{
    crypto::{generate_smb_password, generate_temp_username},
    models::{
        CleanupJournal, FailedFileItem, LogLineEvent, SelectedFolder, SmbCredentials, SmbShareSpec,
        TransferProgressEvent, TransferStatus,
    },
    platform::{windows_commands::CleanupJournalStore, SmbManager, TransferControl, TransferEngine},
};

pub struct MockSmbManager {
    journal_store: CleanupJournalStore,
    active_journal: Mutex<Option<CleanupJournal>>,
}

impl Default for MockSmbManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MockSmbManager {
    pub fn new() -> Self {
        Self {
            journal_store: CleanupJournalStore::default_store(),
            active_journal: Mutex::new(None),
        }
    }
}

#[async_trait]
impl SmbManager for MockSmbManager {
    async fn is_admin(&self) -> bool {
        true
    }

    async fn request_elevation(&self, _orig_profile: Option<String>) -> Result<(), String> {
        Ok(())
    }

    async fn open_control_firewall(&self, _udp_port: u16, _tcp_port: u16) -> Result<(), String> {
        Ok(())
    }

    async fn prepare_shares(
        &self,
        folders: &[SelectedFolder],
        _host_ip: &str,
        _peer_ip: Option<&str>,
    ) -> Result<(String, String, Vec<SmbShareSpec>, String), String> {
        let username = generate_temp_username();
        let password = generate_smb_password();
        let suffix = username.rsplit('_').next().unwrap_or("0000");
        let firewall_rule = format!("transferMaster_SMB_{suffix}");

        let mut share_specs = Vec::with_capacity(folders.len());
        let mut share_names = Vec::with_capacity(folders.len());
        let mut acl_paths = Vec::with_capacity(folders.len());

        for (idx, f) in folders.iter().enumerate() {
            let share_name = format!("TM_{suffix}_{idx}");
            share_names.push(share_name.clone());
            acl_paths.push(f.path.clone());
            share_specs.push(SmbShareSpec {
                share_name,
                folder_name: f.name.clone(),
                source_path: f.path.clone(),
                file_count: f.file_count,
                total_bytes: f.total_bytes,
            });
        }

        let journal = CleanupJournal {
            created_at: Utc::now().to_rfc3339(),
            temp_username: Some(username.clone()),
            share_names,
            acl_paths,
            firewall_rule_name: Some(firewall_rule.clone()),
            extra_firewall_rules: Vec::new(),
            mounted_ipc_target: None,
        };
        self.journal_store.save(&journal)?;
        if let Ok(mut guard) = self.active_journal.lock() {
            *guard = Some(journal);
        }

        Ok((username, password, share_specs, firewall_rule))
    }

    async fn cleanup(&self) -> Result<Vec<String>, String> {
        let journal = {
            let mut guard = self.active_journal.lock().map_err(|e| e.to_string())?;
            guard.take()
        }
        .or_else(|| self.journal_store.load().ok().flatten());

        let Some(journal) = journal else {
            return Ok(Vec::new());
        };

        let mut steps = Vec::new();
        for share in &journal.share_names {
            steps.push(format!("已移除 SMB 共享 ({share})"));
        }
        if !journal.acl_paths.is_empty() {
            steps.push(format!(
                "已撤销 {} 个目录的只读 NTFS ACL",
                journal.acl_paths.len()
            ));
        }
        if let Some(fw) = &journal.firewall_rule_name {
            steps.push(format!("已移除临时防火墙规则 {fw}"));
        }
        if let Some(u) = &journal.temp_username {
            steps.push(format!("已删除临时本地账号 {u}"));
        }
        let _ = self.journal_store.clear();
        Ok(steps)
    }

    async fn recover_stale_resources(&self) -> Result<Vec<String>, String> {
        let Some(journal) = self.journal_store.load()? else {
            return Ok(Vec::new());
        };
        let mut steps = Vec::new();
        if let Some(u) = &journal.temp_username {
            steps.push(format!("启动自愈：已清理上次异常退出的临时账号 {u} 及关联共享"));
        } else if !journal.share_names.is_empty() {
            steps.push("启动自愈：已清理残留的临时共享配置".to_string());
        }
        self.journal_store.clear()?;
        Ok(steps)
    }
}

pub struct MockTransferEngine;

impl Default for MockTransferEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl MockTransferEngine {
    pub fn new() -> Self {
        Self
    }
}

fn emit_log(app: &tauri::AppHandle, level: &str, msg: impl Into<String>) {
    let _ = app.emit(
        "transfer:log",
        LogLineEvent {
            timestamp: Utc::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            message: msg.into(),
        },
    );
}

#[async_trait]
impl TransferEngine for MockTransferEngine {
    async fn start_transfer(
        &self,
        creds: SmbCredentials,
        target_root: String,
        total_files: u64,
        total_bytes: u64,
        app_handle: tauri::AppHandle,
        control: Arc<TransferControl>,
    ) -> Result<TransferProgressEvent, String> {
        let total_bytes = total_bytes.max(120 * 1024 * 1024);
        let total_files = total_files.max(180);

        emit_log(
            &app_handle,
            "info",
            format!("[模拟 SMB] 正在挂载 \\\\{}\\IPC$ (账号: {})", creds.host_ip, creds.username),
        );
        tokio::time::sleep(Duration::from_millis(350)).await;
        emit_log(
            &app_handle,
            "info",
            format!("[模拟 Robocopy] 已启动 /E /MT:16 /BYTES /XJ，目标路径: {target_root}"),
        );

        let demo_files = [
            "工作文档/2026产品规划_终版.docx",
            "工作文档/财务报表_Q3汇总.xlsx",
            "桌面/项目架构图_v2.png",
            "下载/Windows11_Drivers_Bundle.zip",
            "图片/杭州西湖旅行_RAW/DSC_4082.ARW",
            "图片/团队合照_4K.jpg",
            "WeChat Files/wxid_alice/FileStorage/File/2026-11/合同扫描件.pdf",
            "WeChat Files/wxid_alice/FileStorage/Video/产品演示.mp4",
            "开发工程/transfer_core/Cargo.lock",
        ];

        let mut progress = TransferProgressEvent {
            status: TransferStatus::Running,
            total_bytes,
            total_files,
            ..Default::default()
        };

        let started = Instant::now();
        let total_ticks = 48u64; // ~12 seconds total at 250ms/tick
        let mut tick = 0u64;
        let mut injected_error = false;

        while tick < total_ticks {
            if control.is_cancelled() {
                progress.status = TransferStatus::Cancelled;
                progress.speed_bps = 0;
                emit_log(&app_handle, "warn", "用户已取消迁移任务，正在安全断开挂载...");
                let _ = app_handle.emit("transfer:progress", &progress);
                return Ok(progress);
            }

            if control.is_paused() {
                progress.status = TransferStatus::Paused;
                progress.speed_bps = 0;
                emit_log(&app_handle, "warn", "已暂停传输（Robocopy 增量断点状态保留）");
                let _ = app_handle.emit("transfer:progress", &progress);
                while control.is_paused() {
                    control.notify.notified().await;
                    if control.is_cancelled() {
                        progress.status = TransferStatus::Cancelled;
                        let _ = app_handle.emit("transfer:progress", &progress);
                        return Ok(progress);
                    }
                }
                progress.status = TransferStatus::Running;
                emit_log(&app_handle, "info", "已恢复传输，携带 /XO 增量跳过已完成文件");
            }

            tokio::time::sleep(Duration::from_millis(250)).await;
            tick += 1;

            // Smooth realistic LAN 1GbE / 2.5GbE throughput curve (~140 - 235 MB/s)
            let phase = tick as f64 / total_ticks as f64;
            let wave = (tick as f64 * 0.45).sin() * 26_000_000.0;
            let jitter: f64 = rand::thread_rng().gen_range(-12_000_000.0..14_000_000.0);
            let ramp = (phase * 4.5).min(1.0);
            let speed_bps = ((188_000_000.0 + wave + jitter) * ramp).max(45_000_000.0) as u64;

            let frac = phase.min(1.0);
            progress.transferred_bytes = ((total_bytes as f64) * frac) as u64;
            progress.transferred_files = ((total_files as f64) * frac) as u64;
            progress.speed_bps = speed_bps;

            let elapsed = started.elapsed().as_secs().max(1);
            progress.elapsed_seconds = elapsed;
            progress.avg_speed_bps = progress.transferred_bytes / elapsed;
            let remaining_ticks = total_ticks.saturating_sub(tick);
            progress.eta_seconds = Some((remaining_ticks * 250).div_ceil(1000));

            let share_prefix = creds
                .shares
                .get((tick as usize) % creds.shares.len().max(1))
                .map(|s| s.folder_name.as_str())
                .unwrap_or("Desktop");
            let file_sample = demo_files[(tick as usize) % demo_files.len()];
            progress.current_file = format!(r"\\{}\{}", share_prefix, file_sample.replace('/', r"\"));

            if tick % 4 == 1 {
                emit_log(
                    &app_handle,
                    "info",
                    format!("已同步 {}", progress.current_file),
                );
            }

            // Inject one realistic locked-file error midway so retry UI can be experienced directly on macOS
            if !injected_error && tick == 28 {
                injected_error = true;
                let failed = FailedFileItem {
                    relative_path: r"Msg\MicroMsg.db".to_string(),
                    source_path: format!(r"\\{}\LANSwift_0\Msg\MicroMsg.db", creds.host_ip),
                    target_path: format!("{target_root}/WeChat Files/Msg/MicroMsg.db"),
                    share_name: creds
                        .shares
                        .first()
                        .map(|s| s.share_name.clone())
                        .unwrap_or_else(|| "LANSwift_0".to_string()),
                    error_code: Some(32),
                    reason: "文件正被其他程序占用（例如微信/QQ/浏览器正在运行）".to_string(),
                };
                emit_log(
                    &app_handle,
                    "error",
                    "2026/11/30 ERROR 32 (0x00000020) Copying File Msg\\MicroMsg.db — 另一个程序正在使用此文件",
                );
                progress.failed_files.push(failed);
            }

            let _ = app_handle.emit("transfer:progress", &progress);
        }

        progress.status = TransferStatus::Completed;
        progress.transferred_bytes = total_bytes;
        progress.transferred_files = total_files;
        progress.speed_bps = 0;
        progress.eta_seconds = Some(0);
        emit_log(
            &app_handle,
            "info",
            format!(
                "传输结束：共 {} 个文件，失败 {} 个",
                progress.transferred_files,
                progress.failed_files.len()
            ),
        );
        let _ = app_handle.emit("transfer:progress", &progress);
        Ok(progress)
    }

    async fn retry_failed(
        &self,
        _creds: SmbCredentials,
        failed_items: Vec<FailedFileItem>,
        app_handle: tauri::AppHandle,
        _control: Arc<TransferControl>,
    ) -> Result<Vec<FailedFileItem>, String> {
        for item in &failed_items {
            emit_log(
                &app_handle,
                "info",
                format!("[重试] 正在重新拉取 {} ...", item.relative_path),
            );
            tokio::time::sleep(Duration::from_millis(400)).await;
            emit_log(
                &app_handle,
                "info",
                format!("[重试成功] {} 已完成校验并落盘", item.relative_path),
            );
        }
        Ok(Vec::new())
    }

    async fn disconnect_mount(&self, host_ip: &str) -> Result<(), String> {
        let _ = host_ip;
        Ok(())
    }
}
