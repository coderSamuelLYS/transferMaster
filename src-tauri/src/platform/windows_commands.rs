use std::{
    fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
};

use crate::models::CleanupJournal;

pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Persists write-ahead cleanup journal to `%LOCALAPPDATA%\transferMaster\state.json` (or OS local data dir).
#[derive(Debug, Clone)]
pub struct CleanupJournalStore {
    path: PathBuf,
}

impl CleanupJournalStore {
    pub fn default_store() -> Self {
        let base = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
        Self {
            path: base.join("transferMaster").join("state.json"),
        }
    }

    pub fn with_path(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn save(&self, journal: &CleanupJournal) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建状态目录失败: {e}"))?;
        }
        let content =
            serde_json::to_string_pretty(journal).map_err(|e| format!("序列化状态日志失败: {e}"))?;
        fs::write(&self.path, content).map_err(|e| format!("写入 state.json 失败: {e}"))
    }

    pub fn load(&self) -> Result<Option<CleanupJournal>, String> {
        if !self.path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&self.path).map_err(|e| format!("读取 state.json 失败: {e}"))?;
        let journal: CleanupJournal =
            serde_json::from_str(&raw).map_err(|e| format!("解析 state.json 失败: {e}"))?;
        Ok(Some(journal))
    }

    pub fn clear(&self) -> Result<(), String> {
        if self.path.exists() {
            fs::remove_file(&self.path).map_err(|e| format!("删除 state.json 失败: {e}"))?;
        }
        Ok(())
    }
}

/// PowerShell script to create a restricted temporary local user for network SMB access only.
/// Reads password from `LANSWIFT_TMP_PWD` env var so secrets never appear in command arguments.
pub fn build_create_user_ps(username: &str) -> String {
    let u = ps_quote(username);
    format!(
        r#"$ErrorActionPreference = 'Stop'
$pwdPlain = $env:LANSWIFT_TMP_PWD
if (-not $pwdPlain) {{ throw 'Missing LANSWIFT_TMP_PWD' }}
$secPwd = ConvertTo-SecureString $pwdPlain -AsPlainText -Force
if (Get-LocalUser -Name {u} -ErrorAction SilentlyContinue) {{
  Remove-LocalUser -Name {u} -ErrorAction SilentlyContinue
}}
New-LocalUser -Name {u} -Password $secPwd -PasswordNeverExpires -UserMayNotChangePassword -Description 'transferMaster temporary migration account' | Out-Null
"#
    )
}

pub fn build_create_share_ps(share_name: &str, path: &str, username: &str) -> String {
    let s = ps_quote(share_name);
    let p = ps_quote(path);
    let u = ps_quote(username);
    format!(
        r#"$ErrorActionPreference = 'Stop'
if (Get-SmbShare -Name {s} -ErrorAction SilentlyContinue) {{
  Remove-SmbShare -Name {s} -Force -ErrorAction SilentlyContinue
}}
New-SmbShare -Name {s} -Path {p} -ReadAccess {u} -Description 'transferMaster temporary read-only share' | Out-Null
"#
    )
}

pub fn build_icacls_grant_args(path: &str, username: &str) -> Vec<String> {
    vec![
        path.to_string(),
        "/grant:r".to_string(),
        format!("{username}:(OI)(CI)(RX)"),
        "/Q".to_string(),
    ]
}

pub fn build_icacls_remove_args(path: &str, username: &str) -> Vec<String> {
    vec![
        path.to_string(),
        "/remove:g".to_string(),
        username.to_string(),
        "/Q".to_string(),
    ]
}

pub fn build_firewall_allow_ps(rule_name: &str, peer_ip: Option<&str>) -> String {
    let r = ps_quote(rule_name);
    let remote_clause = match peer_ip.and_then(|ip| ip.parse::<Ipv4Addr>().ok()) {
        Some(ip) => format!(" -RemoteAddress {}", ps_quote(&ip.to_string())),
        None => String::new(),
    };
    format!(
        r#"$ErrorActionPreference = 'Stop'
Remove-NetFirewallRule -DisplayName {r} -ErrorAction SilentlyContinue
New-NetFirewallRule -DisplayName {r} -Direction Inbound -Action Allow -Protocol TCP -LocalPort 445 -Profile Any{remote_clause} | Out-Null
"#
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupAction {
    PowerShell(String),
    Executable { program: String, args: Vec<String> },
}

pub fn build_cleanup_actions(journal: &CleanupJournal) -> Vec<(String, CleanupAction)> {
    let mut actions = Vec::new();

    for share in &journal.share_names {
        let s = ps_quote(share);
        actions.push((
            format!("移除 SMB 共享 {share}"),
            CleanupAction::PowerShell(format!(
                "Remove-SmbShare -Name {s} -Force -ErrorAction SilentlyContinue"
            )),
        ));
    }

    if let Some(user) = &journal.temp_username {
        for path in &journal.acl_paths {
            actions.push((
                format!("撤销目录只读 NTFS ACL ({path})"),
                CleanupAction::Executable {
                    program: "icacls".to_string(),
                    args: build_icacls_remove_args(path, user),
                },
            ));
        }
    }

    if let Some(rule) = &journal.firewall_rule_name {
        let r = ps_quote(rule);
        actions.push((
            format!("删除临时防火墙规则 {rule}"),
            CleanupAction::PowerShell(format!(
                "Remove-NetFirewallRule -DisplayName {r} -ErrorAction SilentlyContinue"
            )),
        ));
    }

    if let Some(user) = &journal.temp_username {
        let u = ps_quote(user);
        actions.push((
            format!("删除临时本地账号 {user}"),
            CleanupAction::PowerShell(format!(
                "Remove-LocalUser -Name {u} -ErrorAction SilentlyContinue"
            )),
        ));
    }

    actions
}

pub fn build_robocopy_args(
    src_unc: &str,
    dst_dir: &str,
    exclude_dirs: &[String],
    resume_mode: bool,
    single_file: Option<&str>,
) -> Vec<String> {
    let mut args = vec![src_unc.to_string(), dst_dir.to_string()];

    if let Some(file_name) = single_file {
        args.push(file_name.to_string());
        args.extend([
            "/R:3".to_string(),
            "/W:2".to_string(),
            "/BYTES".to_string(),
            "/NP".to_string(),
            "/NC".to_string(),
            "/NDL".to_string(),
            "/NJH".to_string(),
            "/NJS".to_string(),
            "/XJ".to_string(),
        ]);
        return args;
    }

    args.extend([
        "/E".to_string(),
        "/MT:16".to_string(),
        "/R:2".to_string(),
        "/W:3".to_string(),
        "/BYTES".to_string(),
        "/NP".to_string(),
        "/NC".to_string(),
        "/NDL".to_string(),
        "/NJH".to_string(),
        "/NJS".to_string(),
        "/XJ".to_string(),
    ]);

    if resume_mode {
        args.push("/XO".to_string());
    }

    if !exclude_dirs.is_empty() {
        args.push("/XD".to_string());
        for d in exclude_dirs {
            args.push(d.clone());
        }
    }

    args
}

/// Robocopy exit codes 0..=7 indicate success (copied/extra/mismatched without fatal errors).
/// Exit codes >= 8 indicate one or more files failed to copy.
pub fn robocopy_exit_code_is_success(code: i32) -> bool {
    (0..=7).contains(&code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn powershell_quoting_handles_spaces_and_single_quotes() {
        let script = build_create_share_ps(
            "LANSwift_0",
            r"C:\Users\O'Connor\Desktop\My Files",
            "LANSwift_A1B2",
        );
        assert!(script.contains(r"'C:\Users\O''Connor\Desktop\My Files'"));
        assert!(script.contains("'LANSwift_0'"));
        assert!(script.contains("'LANSwift_A1B2'"));
    }

    #[test]
    fn firewall_rule_scopes_remote_ip_when_valid() {
        let scoped = build_firewall_allow_ps("LANSwift_SMB_Temp", Some("192.168.1.88"));
        assert!(scoped.contains("-RemoteAddress '192.168.1.88'"));
        assert!(scoped.contains("-Profile Any"));

        let unscoped = build_firewall_allow_ps("LANSwift_SMB_Temp", Some("not-an-ip"));
        assert!(!unscoped.contains("-RemoteAddress"));
    }

    #[test]
    fn robocopy_args_normal_resume_and_single_file() {
        let normal = build_robocopy_args(
            r"\\192.168.1.5\LANSwift_0",
            r"D:\Migrated\Desktop",
            &["node_modules".to_string(), ".git".to_string()],
            false,
            None,
        );
        assert!(normal.contains(&"/E".to_string()));
        assert!(normal.contains(&"/MT:16".to_string()));
        assert!(normal.contains(&"/XJ".to_string()));
        assert!(normal.contains(&"/NC".to_string()));
        assert!(normal.contains(&"/BYTES".to_string()));
        assert!(!normal.contains(&"/NFL".to_string()));
        assert!(!normal.contains(&"/XO".to_string()));
        assert!(normal.contains(&"/XD".to_string()));

        let resume = build_robocopy_args(
            r"\\192.168.1.5\LANSwift_0",
            r"D:\Migrated\Desktop",
            &[],
            true,
            None,
        );
        assert!(resume.contains(&"/XO".to_string()));

        let retry = build_robocopy_args(
            r"\\192.168.1.5\LANSwift_0\Sub",
            r"D:\Migrated\Desktop\Sub",
            &[],
            false,
            Some("MicroMsg.db"),
        );
        assert!(retry.contains(&"MicroMsg.db".to_string()));
        assert!(!retry.contains(&"/E".to_string()));
    }

    #[test]
    fn cleanup_journal_roundtrip_and_action_order() {
        let dir = tempdir().unwrap();
        let store = CleanupJournalStore::with_path(dir.path().join("state.json"));
        assert!(store.load().unwrap().is_none());

        let journal = CleanupJournal {
            created_at: "2026-11-30T16:00:00Z".to_string(),
            temp_username: Some("LANSwift_ABCD".to_string()),
            share_names: vec!["LANSwift_0".to_string()],
            acl_paths: vec![r"C:\Users\Alice\Desktop".to_string()],
            firewall_rule_name: Some("LANSwift_SMB_Temp".to_string()),
            mounted_ipc_target: None,
        };
        store.save(&journal).unwrap();
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(loaded.temp_username.as_deref(), Some("LANSwift_ABCD"));

        let actions = build_cleanup_actions(&loaded);
        assert_eq!(actions.len(), 4);
        assert!(actions[0].0.contains("SMB 共享"));
        assert!(actions[1].0.contains("NTFS ACL"));
        assert!(actions[2].0.contains("防火墙"));
        assert!(actions[3].0.contains("临时本地账号"));

        store.clear().unwrap();
        assert!(store.load().unwrap().is_none());
    }

    #[test]
    fn robocopy_exit_codes() {
        assert!(robocopy_exit_code_is_success(0));
        assert!(robocopy_exit_code_is_success(1));
        assert!(robocopy_exit_code_is_success(7));
        assert!(!robocopy_exit_code_is_success(8));
        assert!(!robocopy_exit_code_is_success(16));
    }
}
