use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{atomic::Ordering, Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use chrono::Utc;
use tauri::Emitter;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

use crate::{
    crypto::{generate_smb_password, generate_temp_username},
    models::{
        CleanupJournal, FailedFileItem, LogLineEvent, SelectedFolder, SmbCredentials, SmbShareSpec,
        TransferProgressEvent, TransferStatus,
    },
    parser::{decode_robocopy_bytes, ParsedRobocopyLine, RobocopyLineParser},
    platform::{
        windows_commands::{
            build_cleanup_actions, build_control_firewall_allow_ps, build_create_share_ps,
            build_create_user_ps, build_elevate_ps, build_firewall_allow_ps,
            build_icacls_grant_args, build_robocopy_args, robocopy_exit_code_is_success,
            CleanupAction, CleanupJournalStore, CONTROL_FW_TCP_RULE, CONTROL_FW_UDP_RULE,
        },
        SmbManager, TransferControl, TransferEngine,
    },
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn run_hidden_powershell(script: &str, extra_env: Option<(&str, &str)>) -> Result<String, String> {
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW);
    if let Some((k, v)) = extra_env {
        cmd.env(k, v);
    }
    let output = cmd.output().map_err(|e| format!("执行 PowerShell 失败: {e}"))?;
    if !output.status.success() {
        let stderr = decode_robocopy_bytes(&output.stderr);
        let stdout = decode_robocopy_bytes(&output.stdout);
        return Err(format!(
            "PowerShell 命令失败 ({}): {} {}",
            output.status.code().unwrap_or(-1),
            stderr.trim(),
            stdout.trim()
        ));
    }
    Ok(decode_robocopy_bytes(&output.stdout))
}

fn run_hidden_exec(program: &str, args: &[String]) -> Result<String, String> {
    let output = std::process::Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("执行 {program} 失败: {e}"))?;
    if !output.status.success() {
        let stderr = decode_robocopy_bytes(&output.stderr);
        let stdout = decode_robocopy_bytes(&output.stdout);
        return Err(format!(
            "{program} 失败 ({}): {} {}",
            output.status.code().unwrap_or(-1),
            stderr.trim(),
            stdout.trim()
        ));
    }
    Ok(decode_robocopy_bytes(&output.stdout))
}

fn execute_cleanup_journal(journal: &CleanupJournal) -> Vec<String> {
    let mut completed = Vec::new();
    for (desc, action) in build_cleanup_actions(journal) {
        let res = match action {
            CleanupAction::PowerShell(ps) => run_hidden_powershell(&ps, None),
            CleanupAction::Executable { program, args } => run_hidden_exec(&program, &args),
        };
        match res {
            Ok(_) => completed.push(desc),
            Err(e) => completed.push(format!("{desc} (警告: {e})")),
        }
    }
    completed
}

pub struct WindowsSmbManager {
    journal_store: CleanupJournalStore,
    active_journal: Mutex<Option<CleanupJournal>>,
}

impl Default for WindowsSmbManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsSmbManager {
    pub fn new() -> Self {
        Self {
            journal_store: CleanupJournalStore::default_store(),
            active_journal: Mutex::new(None),
        }
    }
}

#[async_trait]
impl SmbManager for WindowsSmbManager {
    async fn is_admin(&self) -> bool {
        tokio::task::spawn_blocking(|| {
            let script = "([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)";
            run_hidden_powershell(script, None)
                .map(|s| s.trim().eq_ignore_ascii_case("True"))
                .unwrap_or(false)
        })
        .await
        .unwrap_or(false)
    }

    async fn request_elevation(&self, orig_profile: Option<String>) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| format!("获取当前可执行文件失败: {e}"))?;
        let exe_str = exe.to_string_lossy().to_string();
        let profile_arg = orig_profile.unwrap_or_else(|| {
            dirs::home_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default()
        });

        let script = build_elevate_ps(&exe_str, &profile_arg, "sender");
        tokio::task::spawn_blocking(move || run_hidden_powershell(&script, None))
            .await
            .map_err(|e| format!("提权任务异常: {e}"))??;
        std::process::exit(0);
    }

    async fn open_control_firewall(&self, udp_port: u16, tcp_port: u16) -> Result<(), String> {
        if !self.is_admin().await {
            return Ok(());
        }

        let mut journal = {
            let guard = self.active_journal.lock().map_err(|e| e.to_string())?;
            guard.clone()
        }
        .or_else(|| self.journal_store.load().ok().flatten())
        .unwrap_or_else(|| CleanupJournal {
            created_at: Utc::now().to_rfc3339(),
            ..Default::default()
        });

        for rule in [CONTROL_FW_UDP_RULE, CONTROL_FW_TCP_RULE] {
            if !journal.extra_firewall_rules.iter().any(|r| r == rule) {
                journal.extra_firewall_rules.push(rule.to_string());
            }
        }
        self.journal_store.save(&journal)?;
        if let Ok(mut guard) = self.active_journal.lock() {
            *guard = Some(journal);
        }

        let script = build_control_firewall_allow_ps(udp_port, tcp_port);
        tokio::task::spawn_blocking(move || run_hidden_powershell(&script, None))
            .await
            .map_err(|e| format!("放行控制面防火墙失败: {e}"))??;
        Ok(())
    }

    async fn prepare_shares(
        &self,
        folders: &[SelectedFolder],
        _host_ip: &str,
        peer_ip: Option<&str>,
    ) -> Result<(String, String, Vec<SmbShareSpec>, String), String> {
        let username = generate_temp_username();
        let password = generate_smb_password();
        let suffix = username.rsplit('_').next().unwrap_or("0000");
        let firewall_rule = format!("transferMaster_SMB_{suffix}");

        let mut share_specs = Vec::with_capacity(folders.len());
        let mut share_names = Vec::with_capacity(folders.len());
        let mut acl_paths = Vec::with_capacity(folders.len());

        for (idx, folder) in folders.iter().enumerate() {
            let share_name = format!("TM_{suffix}_{idx}");
            share_names.push(share_name.clone());
            acl_paths.push(folder.path.clone());
            share_specs.push(SmbShareSpec {
                share_name,
                folder_name: folder.name.clone(),
                source_path: folder.path.clone(),
                file_count: folder.file_count,
                total_bytes: folder.total_bytes,
            });
        }

        let existing_extra_fw = self
            .active_journal
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|j| j.extra_firewall_rules.clone()))
            .unwrap_or_default();

        let journal = CleanupJournal {
            created_at: Utc::now().to_rfc3339(),
            temp_username: Some(username.clone()),
            share_names: share_names.clone(),
            acl_paths: acl_paths.clone(),
            firewall_rule_name: Some(firewall_rule.clone()),
            extra_firewall_rules: existing_extra_fw,
            mounted_ipc_target: None,
        };

        // Write-ahead persistence BEFORE mutating Windows accounts/shares/ACLs
        self.journal_store.save(&journal)?;
        if let Ok(mut guard) = self.active_journal.lock() {
            *guard = Some(journal.clone());
        }

        let u_clone = username.clone();
        let p_clone = password.clone();
        let fw_clone = firewall_rule.clone();
        let peer_owned = peer_ip.map(str::to_string);
        let specs_clone = share_specs.clone();

        let setup_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
            let user_ps = build_create_user_ps(&u_clone);
            run_hidden_powershell(&user_ps, Some(("LANSWIFT_TMP_PWD", &p_clone)))?;

            for spec in &specs_clone {
                let icacls_args = build_icacls_grant_args(&spec.source_path, &u_clone);
                run_hidden_exec("icacls", &icacls_args)?;

                let share_ps =
                    build_create_share_ps(&spec.share_name, &spec.source_path, &u_clone);
                run_hidden_powershell(&share_ps, None)?;
            }

            let fw_ps = build_firewall_allow_ps(&fw_clone, peer_owned.as_deref());
            run_hidden_powershell(&fw_ps, None)?;
            Ok(())
        })
        .await
        .map_err(|e| format!("准备共享任务失败: {e}"))?;

        if let Err(err) = setup_res {
            // Rollback partial setup immediately
            let _ = self.cleanup().await;
            return Err(err);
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

        let steps = tokio::task::spawn_blocking(move || execute_cleanup_journal(&journal))
            .await
            .map_err(|e| format!("清理任务异常: {e}"))?;
        let _ = self.journal_store.clear();
        Ok(steps)
    }

    async fn recover_stale_resources(&self) -> Result<Vec<String>, String> {
        let Some(journal) = self.journal_store.load()? else {
            return Ok(Vec::new());
        };
        let steps = tokio::task::spawn_blocking(move || execute_cleanup_journal(&journal))
            .await
            .map_err(|e| format!("残留清理任务异常: {e}"))?;
        self.journal_store.clear()?;
        Ok(steps)
    }
}

pub struct WindowsTransferEngine;

impl Default for WindowsTransferEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsTransferEngine {
    pub fn new() -> Self {
        Self
    }
}

fn emit_log(app: &tauri::AppHandle, level: &str, message: impl Into<String>) {
    let _ = app.emit(
        "transfer:log",
        LogLineEvent {
            timestamp: Utc::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            message: message.into(),
        },
    );
}

fn mount_ipc(host_ip: &str, username: &str, password: &str) -> Result<(), String> {
    let ipc = format!(r"\\{host_ip}\IPC$");
    // Clean any pre-existing connection to avoid Error 1219 credential conflicts
    let _ = run_hidden_exec("net", &["use".into(), ipc.clone(), "/delete".into(), "/y".into()]);

    let output = std::process::Command::new("net")
        .args([
            "use",
            &ipc,
            password,
            &format!("/user:{host_ip}\\{username}"),
            "/persistent:no",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("执行 net use 失败: {e}"))?;

    if !output.status.success() {
        let stderr = decode_robocopy_bytes(&output.stderr);
        let stdout = decode_robocopy_bytes(&output.stdout);
        return Err(format!(
            "SMB 挂载失败 ({}): {} {}",
            output.status.code().unwrap_or(-1),
            stderr.trim(),
            stdout.trim()
        ));
    }
    Ok(())
}

#[async_trait]
impl TransferEngine for WindowsTransferEngine {
    async fn start_transfer(
        &self,
        creds: SmbCredentials,
        target_root: String,
        total_files: u64,
        total_bytes: u64,
        app_handle: tauri::AppHandle,
        control: Arc<TransferControl>,
    ) -> Result<TransferProgressEvent, String> {
        let started = Instant::now();
        emit_log(
            &app_handle,
            "info",
            format!("正在挂载 SMB 共享 \\\\{}\\IPC$ ...", creds.host_ip),
        );

        let host_ip = creds.host_ip.clone();
        let user = creds.username.clone();
        let pwd = creds.password.clone();
        tokio::task::spawn_blocking(move || mount_ipc(&host_ip, &user, &pwd))
            .await
            .map_err(|e| format!("挂载线程异常: {e}"))??;

        emit_log(&app_handle, "info", "SMB 凭据挂载成功，启动 Robocopy /MT:16 多线程拷贝");

        let mut progress = TransferProgressEvent {
            status: TransferStatus::Running,
            total_bytes,
            total_files,
            ..Default::default()
        };
        let _ = app_handle.emit("transfer:progress", &progress);

        let mut prev_bytes: u64 = 0;
        let mut last_tick = Instant::now();

        for share in &creds.shares {
            let src_unc = format!(r"\\{}\{}", creds.host_ip, share.share_name);
            let dst_dir = PathBuf::from(&target_root).join(&share.folder_name);
            let _ = std::fs::create_dir_all(&dst_dir);
            let dst_str = dst_dir.to_string_lossy().to_string();
            let mut resume_mode = false;

            loop {
                if control.is_cancelled() {
                    progress.status = TransferStatus::Cancelled;
                    let _ = app_handle.emit("transfer:progress", &progress);
                    let _ = self.disconnect_mount(&creds.host_ip).await;
                    return Ok(progress);
                }

                while control.is_paused() {
                    progress.status = TransferStatus::Paused;
                    progress.speed_bps = 0;
                    let _ = app_handle.emit("transfer:progress", &progress);
                    control.notify.notified().await;
                    if control.is_cancelled() {
                        progress.status = TransferStatus::Cancelled;
                        let _ = app_handle.emit("transfer:progress", &progress);
                        let _ = self.disconnect_mount(&creds.host_ip).await;
                        return Ok(progress);
                    }
                }

                progress.status = TransferStatus::Running;
                let args = build_robocopy_args(
                    &src_unc,
                    &dst_str,
                    &creds.exclude_dirs,
                    resume_mode,
                    None,
                );

                let mut child = Command::new("robocopy.exe")
                    .args(&args)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map_err(|e| format!("启动 robocopy.exe 失败: {e}"))?;

                if let Some(pid) = child.id() {
                    control.active_pid.store(pid, Ordering::SeqCst);
                }

                let stdout = child.stdout.take().ok_or("无法读取 robocopy stdout")?;
                let mut reader = BufReader::new(stdout);
                let mut parser = RobocopyLineParser::new();
                let mut raw_buf = Vec::new();
                let mut interrupted_by_pause_or_cancel = false;

                loop {
                    raw_buf.clear();
                    tokio::select! {
                        _ = control.notify.notified() => {
                            if control.is_paused() || control.is_cancelled() {
                                interrupted_by_pause_or_cancel = true;
                                let _ = child.kill().await;
                                break;
                            }
                        }
                        read_res = reader.read_until(b'\n', &mut raw_buf) => {
                            match read_res {
                                Ok(0) => break,
                                Ok(_) => {
                                    let line = decode_robocopy_bytes(&raw_buf);
                                    for evt in parser.parse_line(&line) {
                                        match evt {
                                            ParsedRobocopyLine::FileCopied { bytes, path } => {
                                                progress.transferred_files = progress.transferred_files.saturating_add(1);
                                                progress.transferred_bytes = progress.transferred_bytes.saturating_add(bytes).min(total_bytes.max(progress.transferred_bytes));
                                                progress.current_file = path;
                                            }
                                            ParsedRobocopyLine::ErrorDetected { error_code, path, reason } => {
                                                let rel = path.strip_prefix(&src_unc).unwrap_or(&path).trim_start_matches('\\').to_string();
                                                let tgt = PathBuf::from(&dst_str).join(&rel).to_string_lossy().to_string();
                                                emit_log(&app_handle, "error", format!("[错误 {:?}] {}: {}", error_code, rel, reason));
                                                progress.failed_files.push(FailedFileItem {
                                                    relative_path: rel,
                                                    source_path: path,
                                                    target_path: tgt,
                                                    share_name: share.share_name.clone(),
                                                    error_code,
                                                    reason,
                                                });
                                            }
                                            ParsedRobocopyLine::LogInfo(msg) => {
                                                if !msg.is_empty() {
                                                    emit_log(&app_handle, "info", msg);
                                                }
                                            }
                                        }
                                    }

                                    if last_tick.elapsed() >= Duration::from_millis(350) {
                                        let dt = last_tick.elapsed().as_secs_f64().max(0.1);
                                        let delta = progress.transferred_bytes.saturating_sub(prev_bytes);
                                        progress.speed_bps = (delta as f64 / dt) as u64;
                                        let elapsed = started.elapsed().as_secs().max(1);
                                        progress.elapsed_seconds = elapsed;
                                        progress.avg_speed_bps = progress.transferred_bytes / elapsed;
                                        let rem = progress.total_bytes.saturating_sub(progress.transferred_bytes);
                                        progress.eta_seconds = rem.checked_div(progress.avg_speed_bps);
                                        prev_bytes = progress.transferred_bytes;
                                        last_tick = Instant::now();
                                        let _ = app_handle.emit("transfer:progress", &progress);
                                    }
                                }
                                Err(e) => {
                                    emit_log(&app_handle, "warn", format!("读取日志流中断: {e}"));
                                    break;
                                }
                            }
                        }
                    }
                }

                if let Some(ParsedRobocopyLine::ErrorDetected { error_code, path, reason }) = parser.flush() {
                    let rel = path.strip_prefix(&src_unc).unwrap_or(&path).trim_start_matches('\\').to_string();
                    let tgt = PathBuf::from(&dst_str).join(&rel).to_string_lossy().to_string();
                    progress.failed_files.push(FailedFileItem {
                        relative_path: rel,
                        source_path: path,
                        target_path: tgt,
                        share_name: share.share_name.clone(),
                        error_code,
                        reason,
                    });
                }

                let status = child.wait().await.ok();
                control.active_pid.store(0, Ordering::SeqCst);

                if interrupted_by_pause_or_cancel {
                    if control.is_cancelled() {
                        progress.status = TransferStatus::Cancelled;
                        let _ = app_handle.emit("transfer:progress", &progress);
                        let _ = self.disconnect_mount(&creds.host_ip).await;
                        return Ok(progress);
                    }
                    // Paused: loop back, wait for resume, and restart share with /XO
                    resume_mode = true;
                    continue;
                }

                let exit_code = status.and_then(|s| s.code()).unwrap_or(16);
                if !robocopy_exit_code_is_success(exit_code) {
                    emit_log(
                        &app_handle,
                        "warn",
                        format!("目录 {} 完成，Robocopy 退出码 {}（存在失败项）", share.folder_name, exit_code),
                    );
                } else {
                    emit_log(&app_handle, "info", format!("目录 {} 同步完成", share.folder_name));
                }
                break;
            }
        }

        progress.status = TransferStatus::Completed;
        progress.speed_bps = 0;
        progress.eta_seconds = Some(0);
        progress.elapsed_seconds = started.elapsed().as_secs();
        progress.avg_speed_bps = progress
            .transferred_bytes
            .checked_div(progress.elapsed_seconds.max(1))
            .unwrap_or(0);
        let _ = app_handle.emit("transfer:progress", &progress);
        Ok(progress)
    }

    async fn retry_failed(
        &self,
        creds: SmbCredentials,
        failed_items: Vec<FailedFileItem>,
        app_handle: tauri::AppHandle,
        _control: Arc<TransferControl>,
    ) -> Result<Vec<FailedFileItem>, String> {
        let host_ip = creds.host_ip.clone();
        let user = creds.username.clone();
        let pwd = creds.password.clone();
        tokio::task::spawn_blocking(move || mount_ipc(&host_ip, &user, &pwd))
            .await
            .map_err(|e| format!("重新挂载异常: {e}"))??;

        let mut remaining = Vec::new();
        for item in failed_items {
            let src_path = Path::new(&item.source_path);
            let dst_path = Path::new(&item.target_path);
            let Some(file_name) = src_path.file_name().and_then(|n| n.to_str()) else {
                remaining.push(item);
                continue;
            };
            let src_parent = src_path
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let dst_parent = dst_path
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let _ = std::fs::create_dir_all(&dst_parent);

            let args = build_robocopy_args(&src_parent, &dst_parent, &[], false, Some(file_name));
            let res = tokio::task::spawn_blocking(move || {
                std::process::Command::new("robocopy.exe")
                    .args(&args)
                    .creation_flags(CREATE_NO_WINDOW)
                    .status()
            })
            .await
            .map_err(|e| format!("重试线程失败: {e}"))?;

            match res {
                Ok(st) if robocopy_exit_code_is_success(st.code().unwrap_or(16)) => {
                    emit_log(&app_handle, "info", format!("重试成功: {}", item.relative_path));
                }
                _ => {
                    emit_log(&app_handle, "error", format!("重试仍失败: {}", item.relative_path));
                    remaining.push(item);
                }
            }
        }
        Ok(remaining)
    }

    async fn disconnect_mount(&self, host_ip: &str) -> Result<(), String> {
        let ipc = format!(r"\\{host_ip}\IPC$");
        tokio::task::spawn_blocking(move || {
            let _ = run_hidden_exec("net", &["use".into(), ipc, "/delete".into(), "/y".into()]);
        })
        .await
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}
