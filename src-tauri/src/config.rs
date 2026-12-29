// ============================================================
// DeskFolder — Configuration & Persistence Engine
// ============================================================
//
// Manages reading, writing, migration, backup, and recovery of `folders.json`.
// Implements safe atomic replacement on Windows, schema versioning, and
// automatic fallback to `folders.json.bak` when corruption is detected.

use crate::models::{AppEntry, Folder, FoldersConfig};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

/// Return the directory for application data (%APPDATA%\com.deskfolder.app or %APPDATA%\DeskFolder).
pub fn app_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app_data_dir failed: {}", e))?;
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir failed: {}", e))?;
    Ok(dir)
}

/// Primary configuration file path.
pub fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app_data_dir(app)?;
    Ok(dir.join("folders.json"))
}

/// Backup configuration file path.
pub fn backup_config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app_data_dir(app)?;
    Ok(dir.join("folders.json.bak"))
}

/// Preserve corrupt config/backup files by copying them to timestamped `.corrupt.*`
/// paths (never overwriting existing archives). Returns paths of preserved copies.
pub fn preserve_corrupt_files(path: &Path, backup_path: &Path) -> Vec<PathBuf> {
    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let mut preserved = Vec::new();
    for src in [path, backup_path] {
        if !src.exists() {
            continue;
        }
        let file_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("folders.json");
        let parent = match src.parent() {
            Some(p) => p,
            None => continue,
        };
        let mut dest = parent.join(format!("{}.corrupt.{}", file_name, ts));
        if dest.exists() {
            let short_id: String = Uuid::new_v4().to_string().chars().take(8).collect();
            dest = parent.join(format!("{}.corrupt.{}.{}", file_name, ts, short_id));
        }
        if fs::copy(src, &dest).is_ok() {
            preserved.push(dest);
        }
    }
    preserved
}

/// Core testable loader returning `(config, optional_user_warning)`.
pub fn load_with_notice_in_paths(path: &Path, backup_path: &Path) -> (FoldersConfig, Option<String>) {
    if !path.exists() {
        if backup_path.exists() {
            match load_and_migrate_file(backup_path) {
                Ok(cfg) => {
                    let _ = save_atomic(path, backup_path, &cfg);
                    return (
                        cfg,
                        Some(
                            "Primary configuration file was missing; restored your groups from backup."
                                .to_string(),
                        ),
                    );
                }
                Err(err) => {
                    let preserved = preserve_corrupt_files(path, backup_path);
                    let list = preserved
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    eprintln!("[DeskFolder] Backup corrupt ({}); preserved: {}", err, list);
                    let msg = if list.is_empty() {
                        "Your backup configuration file could not be read. DeskFolder started with an empty configuration.".to_string()
                    } else {
                        format!(
                            "Your backup configuration file could not be read. A copy was preserved at: {}. DeskFolder started with an empty configuration.",
                            list
                        )
                    };
                    return (FoldersConfig::default(), Some(msg));
                }
            }
        }
        return (FoldersConfig::default(), None);
    }

    match load_and_migrate_file(path) {
        Ok(cfg) => (cfg, None),
        Err(err) => {
            eprintln!("[DeskFolder] Primary config corrupt: {}. Attempting backup recovery...", err);
            if backup_path.exists() {
                if let Ok(backup_cfg) = load_and_migrate_file(backup_path) {
                    // Preserve the corrupt primary before saving over it.
                    let preserved = preserve_corrupt_files(path, Path::new(""));
                    let _ = save_atomic(path, backup_path, &backup_cfg);
                    let note = if let Some(p) = preserved.first() {
                        format!(
                            "Your config file was unreadable and restored from backup. The unreadable file was preserved at: {}",
                            p.display()
                        )
                    } else {
                        "Your config file was unreadable and restored from backup.".to_string()
                    };
                    eprintln!("[DeskFolder] Successfully restored state from backup config.");
                    return (backup_cfg, Some(note));
                }
            }
            // Both primary and backup are corrupt (or primary corrupt & backup missing):
            // preserve copies BEFORE anything can overwrite them.
            let preserved = preserve_corrupt_files(path, backup_path);
            let list = preserved
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            eprintln!("[DeskFolder] Primary and backup config unreadable. Preserved: {}", list);
            let msg = if list.is_empty() {
                "Your configuration and backup files could not be read. DeskFolder started with an empty configuration.".to_string()
            } else {
                format!(
                    "Your configuration and backup files could not be read. Copies were preserved before starting fresh: {}",
                    list
                )
            };
            (FoldersConfig::default(), Some(msg))
        }
    }
}

/// Load configuration with automatic recovery from backup, preserving corrupt
/// files and returning an optional warning message for the UI.
pub fn load_with_notice(app: &AppHandle) -> Result<(FoldersConfig, Option<String>), String> {
    let path = config_path(app)?;
    let backup_path = backup_config_path(app)?;
    Ok(load_with_notice_in_paths(&path, &backup_path))
}

/// Load configuration with automatic recovery from backup and schema migration.
pub fn load(app: &AppHandle) -> Result<FoldersConfig, String> {
    Ok(load_with_notice(app)?.0)
}

/// Parse and migrate a configuration file from a specific path.
pub fn load_and_migrate_file(path: &Path) -> Result<FoldersConfig, String> {
    // Import/size caps (defense in depth): reject oversized files before parsing.
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_IMPORT_BYTES {
            return Err(format!("config file {:?} exceeds 2 MB cap", path));
        }
    }
    let raw = fs::read_to_string(path).map_err(|e| format!("read failed for {:?}: {}", path, e))?;
    if raw.len() as u64 > MAX_IMPORT_BYTES {
        return Err(format!("config file {:?} exceeds 2 MB cap", path));
    }

    // First try raw deserialization
    if let Ok(mut cfg) = serde_json::from_str::<FoldersConfig>(&raw) {
        if cfg.version < 2 {
            cfg = migrate_v1_to_v2(cfg);
        }
        check_config_caps(&cfg)?;
        return Ok(cfg);
    }

    // Fallback: try parsing generic JSON if schema changed
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("JSON parse failed for {:?}: {}", path, e))?;

    let version = val.get("version").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
    let folders_val = val.get("folders").cloned().unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let mut folders = std::collections::HashMap::new();
    let mut dropped_folders: usize = 0;
    let mut dropped_apps: usize = 0;
    if let serde_json::Value::Object(map) = folders_val {
        let total_folders = map.len();
        for (k, v) in map {
            if let Ok(folder) = serde_json::from_value::<Folder>(v.clone()) {
                folders.insert(k, folder);
            } else if let Some(obj) = v.as_object() {
                // Manually salvage folder fields
                let id = obj.get("id").and_then(|s| s.as_str()).unwrap_or(&k).to_string();
                let name = obj.get("name").and_then(|s| s.as_str()).unwrap_or("Recovered Folder").to_string();
                let created_at = obj
                    .get("createdAt")
                    .and_then(|s| s.as_str())
                    .unwrap_or("2026-01-01T00:00:00Z")
                    .to_string();
                let apps_raw = obj.get("apps").and_then(|a| a.as_array());

                let mut apps = Vec::new();
                if let Some(app_arr) = apps_raw {
                    let total = app_arr.len();
                    for a in app_arr {
                        if let Ok(app_entry) = serde_json::from_value::<AppEntry>(a.clone()) {
                            apps.push(app_entry);
                        }
                    }
                    dropped_apps += total.saturating_sub(apps.len());
                }

                folders.insert(
                    id.clone(),
                    Folder {
                        id,
                        name,
                        apps,
                        created_at,
                        shortcut_path: None,
                        shortcut_status: None,
                        icon_type: None,
                        custom_icon_path: None,
                        grid_preview: None,
                        columns: None,
                        layout: None,
                        show_header: None,
                        show_labels: None,
                        show_on_tray: None,
                        sort_by: None,
                    },
                );
            }
        }
        dropped_folders += total_folders.saturating_sub(folders.len());
    }

    let mut cfg = FoldersConfig {
        version,
        folders,
        folder_order: None,
    };
    if cfg.version < 2 {
        cfg = migrate_v1_to_v2(cfg);
    }
    eprintln!("[DeskFolder] salvage path: dropped {} folders, {} apps", dropped_folders, dropped_apps);
    check_config_caps(&cfg)?;
    Ok(cfg)
}

fn migrate_v1_to_v2(mut cfg: FoldersConfig) -> FoldersConfig {
    cfg.version = 2;
    for folder in cfg.folders.values_mut() {
        for app in folder.apps.iter_mut() {
            if app.icon.is_empty() {
                app.icon = "icon:app".to_string();
            }
        }
    }
    cfg
}

/// Atomically write configuration to disk, maintaining a `.bak` backup file.
pub fn save(app: &AppHandle, cfg: &FoldersConfig) -> Result<(), String> {
    let path = config_path(app)?;
    let backup_path = backup_config_path(app)?;
    save_atomic(&path, &backup_path, cfg)
}

/// Core atomic save implementation.
pub fn save_atomic(path: &Path, backup_path: &Path, cfg: &FoldersConfig) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| "No parent directory for config path".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {}", e))?;

    let unique_id = Uuid::new_v4().to_string();
    let tmp_path = parent.join(format!("folders.{}.tmp", unique_id));

    let body = serde_json::to_string_pretty(cfg).map_err(|e| format!("serialize: {}", e))?;

    // Write to unique temp file and flush
    {
        let mut file = fs::File::create(&tmp_path).map_err(|e| format!("create tmp file: {}", e))?;
        file.write_all(body.as_bytes()).map_err(|e| format!("write tmp file: {}", e))?;
        file.sync_all().map_err(|e| format!("sync tmp file: {}", e))?;
    }

    // Update backup file before replacing primary — only if primary is valid JSON
    // or if we don't want to clobber a good backup with a corrupt file.
    if path.exists() && load_and_migrate_file(path).is_ok() {
        let _ = fs::copy(path, backup_path);
    }

    // Safely replace destination on Windows
    if let Err(e) = replace_file_safe(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("atomic replace failed: {}", e));
    }

    Ok(())
}

/// Atomically replace `dest` with `src` without ever deleting `dest` on failure.
pub(crate) fn replace_file_safe(src: &Path, dest: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
        let dest_w: Vec<u16> = dest.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            MoveFileExW(
                PCWSTR::from_raw(src_w.as_ptr()),
                PCWSTR::from_raw(dest_w.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(src, dest)
    }
}

/// Import/size caps (defense in depth, mirrored in commands::import_config).
pub const MAX_IMPORT_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_FOLDERS: usize = 100;
pub const MAX_APPS: usize = 2000;

/// Reject configs exceeding folder/app caps (return Err, never silently truncate).
pub fn check_config_caps(cfg: &FoldersConfig) -> Result<(), String> {
    let total_apps: usize = cfg.folders.values().map(|f| f.apps.len()).sum();
    if cfg.folders.len() > MAX_FOLDERS || total_apps > MAX_APPS {
        return Err(format!(
            "config exceeds caps (max {} folders / {} apps)",
            MAX_FOLDERS, MAX_APPS
        ));
    }
    Ok(())
}

/// Export configuration to user-specified destination.
pub fn export_config(_app: &AppHandle, destination_path: &str, cfg: &FoldersConfig) -> Result<(), String> {
    let body = serde_json::to_string_pretty(cfg).map_err(|e| format!("serialize: {}", e))?;
    fs::write(destination_path, body).map_err(|e| format!("write export file: {}", e))?;
    Ok(())
}

/// Import configuration from user-specified source.
pub fn import_config(app: &AppHandle, source_path: &str) -> Result<FoldersConfig, String> {
    let path = Path::new(source_path);
    if !path.exists() {
        return Err("Import file does not exist".to_string());
    }
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_IMPORT_BYTES {
            return Err("Import file exceeds 2 MB cap".to_string());
        }
    }
    let cfg = load_and_migrate_file(path)?;
    check_config_caps(&cfg)?;
    save(app, &cfg)?;
    Ok(cfg)
}
