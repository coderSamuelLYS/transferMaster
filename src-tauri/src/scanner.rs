use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use sysinfo::{Disks, System};
use walkdir::WalkDir;

use crate::models::{DiskSpaceInfo, PresetFolder, ScanProgressEvent, SelectedFolder};

pub fn default_exclude_dirs() -> Vec<String> {
    vec![
        "node_modules".to_string(),
        ".git".to_string(),
        "target".to_string(),
        "__pycache__".to_string(),
        "$RECYCLE.BIN".to_string(),
        "System Volume Information".to_string(),
        ".DS_Store".to_string(),
    ]
}

fn resolve_base_home(orig_profile: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = orig_profile {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }
    dirs::home_dir()
}

pub fn detect_smart_presets(orig_profile: Option<&str>) -> Vec<PresetFolder> {
    let home = resolve_base_home(orig_profile);
    let mut presets = Vec::new();

    let push_dir = |list: &mut Vec<PresetFolder>,
                    id: &str,
                    name: &str,
                    category: &str,
                    candidate: Option<PathBuf>,
                    default_selected: bool| {
        if let Some(path) = candidate {
            let exists = path.exists() && path.is_dir();
            list.push(PresetFolder {
                id: id.to_string(),
                name: name.to_string(),
                category: category.to_string(),
                path: path.to_string_lossy().to_string(),
                exists,
                estimated_hint: if exists {
                    None
                } else {
                    Some("未检测到该目录".to_string())
                },
                selected: default_selected && exists,
                is_mock: false,
            });
        }
    };

    let desktop = home
        .as_ref()
        .map(|h| h.join("Desktop"))
        .or_else(dirs::desktop_dir);
    let documents = home
        .as_ref()
        .map(|h| h.join("Documents"))
        .or_else(dirs::document_dir);
    let downloads = home
        .as_ref()
        .map(|h| h.join("Downloads"))
        .or_else(dirs::download_dir);
    let pictures = home
        .as_ref()
        .map(|h| h.join("Pictures"))
        .or_else(dirs::picture_dir);
    let videos = home
        .as_ref()
        .map(|h| {
            if cfg!(target_os = "windows") {
                h.join("Videos")
            } else {
                h.join("Movies")
            }
        })
        .or_else(dirs::video_dir);

    push_dir(&mut presets, "sys-desktop", "桌面 (Desktop)", "system", desktop, true);
    push_dir(&mut presets, "sys-documents", "文档 (Documents)", "system", documents.clone(), true);
    push_dir(&mut presets, "sys-downloads", "下载 (Downloads)", "system", downloads, false);
    push_dir(&mut presets, "sys-pictures", "图片 (Pictures)", "system", pictures, false);
    push_dir(&mut presets, "sys-videos", "视频 (Videos)", "system", videos, false);

    if cfg!(target_os = "windows") {
        let wechat_candidates = [
            documents.as_ref().map(|d| d.join("WeChat Files")),
            Some(PathBuf::from(r"D:\WeChat Files")),
            Some(PathBuf::from(r"E:\WeChat Files")),
        ];
        let wechat_path = wechat_candidates
            .into_iter()
            .flatten()
            .find(|p| p.exists() && p.is_dir())
            .or_else(|| documents.as_ref().map(|d| d.join("WeChat Files")));

        let qq_candidates = [
            documents.as_ref().map(|d| d.join("Tencent Files")),
            Some(PathBuf::from(r"D:\Tencent Files")),
        ];
        let qq_path = qq_candidates
            .into_iter()
            .flatten()
            .find(|p| p.exists() && p.is_dir())
            .or_else(|| documents.as_ref().map(|d| d.join("Tencent Files")));

        push_dir(&mut presets, "app-wechat", "微信聊天数据 (WeChat Files)", "app", wechat_path, false);
        push_dir(&mut presets, "app-qq", "QQ 数据 (Tencent Files)", "app", qq_path, false);
    } else {
        // On macOS/Linux dev mode, include realistic Windows app presets so full UI/flow is testable
        presets.push(PresetFolder {
            id: "app-wechat-mock".to_string(),
            name: "微信聊天数据 (WeChat Files · 模拟)".to_string(),
            category: "app".to_string(),
            path: "mock://C:\\Users\\Alice\\Documents\\WeChat Files".to_string(),
            exists: true,
            estimated_hint: Some("模拟 1.84 GB · 1,240 个文件".to_string()),
            selected: false,
            is_mock: true,
        });
        presets.push(PresetFolder {
            id: "app-qq-mock".to_string(),
            name: "QQ 数据 (Tencent Files · 模拟)".to_string(),
            category: "app".to_string(),
            path: "mock://C:\\Users\\Alice\\Documents\\Tencent Files".to_string(),
            exists: true,
            estimated_hint: Some("模拟 620 MB · 480 个文件".to_string()),
            selected: false,
            is_mock: true,
        });
    }

    presets
}

pub fn mock_stats_for_virtual_path(path: &str) -> (u64, u64) {
    if path.contains("WeChat") {
        (1_240, 1_975_684_956)
    } else if path.contains("Tencent") {
        (480, 650_117_120)
    } else {
        (320, 419_430_400)
    }
}

pub fn should_exclude_entry(name: &str, exclude_dirs: &[String]) -> bool {
    exclude_dirs
        .iter()
        .any(|ex| ex.eq_ignore_ascii_case(name.trim()))
}

pub fn scan_folders<F>(
    folders: Vec<SelectedFolder>,
    exclude_dirs: Vec<String>,
    cancel_flag: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<Vec<SelectedFolder>, String>
where
    F: FnMut(ScanProgressEvent),
{
    let mut results: Vec<SelectedFolder> = Vec::with_capacity(folders.len());
    let mut grand_files: u64 = 0;
    let mut grand_bytes: u64 = 0;
    let mut last_emit = Instant::now();

    for mut folder in folders {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("扫描已取消".to_string());
        }

        if folder.path.starts_with("mock://") {
            let (files, bytes) = mock_stats_for_virtual_path(&folder.path);
            folder.file_count = files;
            folder.total_bytes = bytes;
            grand_files += files;
            grand_bytes += bytes;
            results.push(folder.clone());
            on_progress(ScanProgressEvent {
                scanning: true,
                current_path: folder.path.clone(),
                files_found: grand_files,
                bytes_found: grand_bytes,
                folders: results.clone(),
            });
            continue;
        }

        let root = Path::new(&folder.path);
        if !root.exists() {
            return Err(format!("目录不存在: {}", folder.path));
        }

        let mut dir_files: u64 = 0;
        let mut dir_bytes: u64 = 0;

        let walker = WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                if entry.depth() == 0 {
                    return true;
                }
                if entry.file_type().is_dir() {
                    if let Some(name) = entry.file_name().to_str() {
                        return !should_exclude_entry(name, &exclude_dirs);
                    }
                }
                true
            });

        for entry in walker.flatten() {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err("扫描已取消".to_string());
            }
            if entry.file_type().is_file() {
                dir_files += 1;
                grand_files += 1;
                if let Ok(meta) = entry.metadata() {
                    let len = meta.len();
                    dir_bytes += len;
                    grand_bytes += len;
                }
                if last_emit.elapsed() >= Duration::from_millis(120) {
                    last_emit = Instant::now();
                    on_progress(ScanProgressEvent {
                        scanning: true,
                        current_path: entry.path().to_string_lossy().to_string(),
                        files_found: grand_files,
                        bytes_found: grand_bytes,
                        folders: results.clone(),
                    });
                }
            }
        }

        folder.file_count = dir_files;
        folder.total_bytes = dir_bytes;
        results.push(folder);
    }

    on_progress(ScanProgressEvent {
        scanning: false,
        current_path: String::new(),
        files_found: grand_files,
        bytes_found: grand_bytes,
        folders: results.clone(),
    });

    Ok(results)
}

pub fn check_disk_space(target_path: &str, required_bytes: u64) -> DiskSpaceInfo {
    let disks = Disks::new_with_refreshed_list();
    let target = PathBuf::from(target_path);

    // Find the nearest existing ancestor so sysinfo mount matching works even for non-existent new subdirs
    let mut probe = target.clone();
    while !probe.exists() {
        if !probe.pop() {
            break;
        }
    }
    let canonical_probe = std::fs::canonicalize(&probe).unwrap_or(probe);
    let probe_str = canonical_probe.to_string_lossy().to_lowercase();

    let mut best_match: Option<(usize, u64, u64)> = None;
    for disk in disks.list() {
        let mount_str = disk.mount_point().to_string_lossy().to_lowercase();
        if probe_str.starts_with(&mount_str) || target_path.to_lowercase().starts_with(&mount_str) {
            let score = mount_str.len();
            if best_match.is_none_or(|(best_len, _, _)| score > best_len) {
                best_match = Some((score, disk.available_space(), disk.total_space()));
            }
        }
    }

    let (_, available, total) = best_match.unwrap_or_else(|| {
        disks
            .list()
            .first()
            .map(|d| (0, d.available_space(), d.total_space()))
            .unwrap_or((0, 0, 0))
    });

    DiskSpaceInfo {
        target_path: target_path.to_string(),
        available_bytes: available,
        total_bytes: total,
        sufficient: available == 0 && total == 0 || available >= required_bytes,
    }
}

pub fn detect_running_conflicting_apps() -> Vec<String> {
    let mut sys = System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);

    let mut found = Vec::new();
    for proc_info in sys.processes().values() {
        let name = proc_info.name().to_string_lossy().to_lowercase();
        if (name == "wechat.exe" || name == "weixin.exe" || name == "wechat")
            && !found.iter().any(|x| x == "微信 (WeChat)")
        {
            found.push("微信 (WeChat)".to_string());
        } else if (name == "qq.exe" || name == "qq")
            && !found.iter().any(|x| x == "QQ")
        {
            found.push("QQ".to_string());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn scan_respects_exclusions_and_counts_accurately() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path();

        fs::write(root.join("readme.txt"), b"hello").unwrap(); // 5 bytes
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/spec.pdf"), vec![1u8; 100]).unwrap(); // 100 bytes

        // Excluded directories
        fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        fs::write(root.join("node_modules/pkg/index.js"), vec![2u8; 500]).unwrap();
        fs::create_dir_all(root.join(".git/objects")).unwrap();
        fs::write(root.join(".git/objects/abc"), vec![3u8; 300]).unwrap();

        let input = vec![SelectedFolder {
            id: "f1".to_string(),
            name: "Project".to_string(),
            path: root.to_string_lossy().to_string(),
            share_name: None,
            file_count: 0,
            total_bytes: 0,
        }];

        let cancel = Arc::new(AtomicBool::new(false));
        let mut events = Vec::new();
        let scanned = scan_folders(input, default_exclude_dirs(), cancel, |ev| {
            events.push(ev);
        })
        .expect("scan ok");

        assert_eq!(scanned.len(), 1);
        assert_eq!(scanned[0].file_count, 2);
        assert_eq!(scanned[0].total_bytes, 105);
        assert!(events.last().is_some_and(|e| !e.scanning));
    }

    #[test]
    fn scan_handles_mock_virtual_paths() {
        let input = vec![SelectedFolder {
            id: "m1".to_string(),
            name: "WeChat".to_string(),
            path: "mock://C:\\Users\\Alice\\Documents\\WeChat Files".to_string(),
            share_name: None,
            file_count: 0,
            total_bytes: 0,
        }];
        let cancel = Arc::new(AtomicBool::new(false));
        let scanned = scan_folders(input, default_exclude_dirs(), cancel, |_| {}).unwrap();
        assert_eq!(scanned[0].file_count, 1_240);
        assert_eq!(scanned[0].total_bytes, 1_975_684_956);
    }
}
