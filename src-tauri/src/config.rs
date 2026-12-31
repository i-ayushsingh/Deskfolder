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

/// Return the directory for application data (%APPDATA%\com.deskfolder.desktop).
/// Under `--features qa-isolation`, respects `DESKFOLDER_QA_CONFIG_DIR`.
pub fn app_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(feature = "qa-isolation")]
    if let Ok(custom) = std::env::var("DESKFOLDER_QA_CONFIG_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            let dir = PathBuf::from(trimmed);
            fs::create_dir_all(&dir).map_err(|e| format!("QA mkdir failed: {}", e))?;
            return Ok(dir);
        }
    }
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
/// paths (never overwriting existing archives) and bounding total retained archives
/// to `MAX_CORRUPT_BACKUPS`. Returns paths of preserved copies.
pub fn preserve_corrupt_files(path: &Path, backup_path: &Path) -> Vec<PathBuf> {
    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let mut preserved = Vec::new();
    let mut pruned_dirs: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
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
            pruned_dirs.insert(parent.to_path_buf());
        }
    }
    for dir in pruned_dirs {
        prune_corrupt_backups(&dir, MAX_CORRUPT_BACKUPS);
    }
    preserved
}

/// Keep at most `max_keep` `.corrupt.*` archive files in `dir` (newest retained).
pub fn prune_corrupt_backups(dir: &Path, max_keep: usize) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut archives: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.contains(".corrupt.") {
            let mt = fs::metadata(&p)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            archives.push((mt, p));
        }
    }
    if archives.len() <= max_keep {
        return;
    }
    archives.sort_by_key(|a| a.0); // oldest first
    let remove_count = archives.len() - max_keep;
    for (_, p) in archives.into_iter().take(remove_count) {
        let _ = fs::remove_file(p);
    }
}

/// Minimal local diagnostic logger (bounded at 64 KB, no network/telemetry,
/// never logs launch arguments, environment variables, or full config contents).
pub const MAX_DIAG_LOG_BYTES: u64 = 64 * 1024;

pub fn append_diag_log(dir: &Path, event: &str, detail: &str) {
    let log_path = dir.join("deskfolder.diag.log");
    let ts = chrono::Utc::now().to_rfc3339();
    // Sanitize newlines / control chars and bound message length.
    let clean_detail: String = detail
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(240)
        .collect();
    let line = format!("[{}] {}: {}\n", ts, event, clean_detail);

    if let Ok(meta) = fs::metadata(&log_path) {
        if meta.len() >= MAX_DIAG_LOG_BYTES {
            let old_path = dir.join("deskfolder.diag.log.old");
            let _ = fs::rename(&log_path, &old_path);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Convenience helper logging to the active app data directory.
pub fn log_diag(app: &AppHandle, event: &str, detail: &str) {
    if let Ok(dir) = app_data_dir(app) {
        append_diag_log(&dir, event, detail);
    }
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
/// files and returning `(config, optional_warning, config_file_existed)`.
pub fn load_with_notice_and_existence(
    app: &AppHandle,
) -> Result<(FoldersConfig, Option<String>, bool), String> {
    let path = config_path(app)?;
    let backup_path = backup_config_path(app)?;
    let existed = path.exists() || backup_path.exists();
    let (cfg, warning) = load_with_notice_in_paths(&path, &backup_path);
    Ok((cfg, warning, existed))
}

/// Load configuration with automatic recovery from backup, preserving corrupt
/// files and returning an optional warning message for the UI.
pub fn load_with_notice(app: &AppHandle) -> Result<(FoldersConfig, Option<String>), String> {
    let (cfg, warning, _existed) = load_with_notice_and_existence(app)?;
    Ok((cfg, warning))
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
        if cfg.version > CURRENT_SCHEMA_VERSION {
            return Err(format!(
                "Unsupported configuration schema version {} (this build supports up to {}).",
                cfg.version, CURRENT_SCHEMA_VERSION
            ));
        }
        if cfg.version < CURRENT_SCHEMA_VERSION {
            cfg = migrate_v1_to_v2(cfg);
        }
        sanitize_config(&mut cfg);
        check_config_caps(&cfg)?;
        return Ok(cfg);
    }

    // Fallback: try parsing generic JSON if schema changed
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("JSON parse failed for {:?}: {}", path, e))?;

    let version = val.get("version").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
    if version > CURRENT_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported configuration schema version {} (this build supports up to {}).",
            version, CURRENT_SCHEMA_VERSION
        ));
    }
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
        onboarding_completed: None,
        autostart_configured: None,
        autostart_enabled: None,
    };
    if cfg.version < CURRENT_SCHEMA_VERSION {
        cfg = migrate_v1_to_v2(cfg);
    }
    sanitize_config(&mut cfg);
    eprintln!("[DeskFolder] salvage path: dropped {} folders, {} apps", dropped_folders, dropped_apps);
    check_config_caps(&cfg)?;
    Ok(cfg)
}

/// Normalize and sanitize loaded or imported configuration invariants without
/// dropping valid user data (keeps existing schema 100% compatible).
pub fn sanitize_config(cfg: &mut FoldersConfig) {
    // Drop empty keys and enforce folder.id == map key.
    cfg.folders.retain(|k, _| !k.trim().is_empty() && !k.contains('\0'));
    for (key, folder) in cfg.folders.iter_mut() {
        if folder.id != *key {
            folder.id = key.clone();
        }
        folder.name = folder.name.replace('\0', "").trim().chars().take(120).collect();
        if folder.name.is_empty() {
            folder.name = "Folder".to_string();
        }
        if let Some(cols) = folder.columns {
            folder.columns = Some(cols.clamp(3, 6));
        }
        if let Some(ref layout) = folder.layout {
            let norm = match layout.trim().to_ascii_lowercase().as_str() {
                "acrylic" => "Acrylic",
                "solid" => "Solid",
                "minimal" => "Minimal",
                _ => "Default",
            };
            folder.layout = Some(norm.to_string());
        }
        if let Some(ref sort_by) = folder.sort_by {
            let norm = match sort_by.trim().to_ascii_lowercase().as_str() {
                "mru" => "mru",
                "alphabetical" => "alphabetical",
                _ => "custom",
            };
            folder.sort_by = Some(norm.to_string());
        }
        if let Some(ref gp) = folder.grid_preview {
            folder.grid_preview = Some(if gp == "3x3" { "3x3" } else { "2x2" }.to_string());
        }
        // Sanitize app entries: strip NUL, cap oversized icon payloads (> 512 KB), dedupe IDs.
        let mut seen_app_ids = std::collections::HashSet::new();
        for app in folder.apps.iter_mut() {
            if app.id.trim().is_empty()
                || app.id.contains('\0')
                || !seen_app_ids.insert(app.id.clone())
            {
                app.id = Uuid::new_v4().to_string();
                seen_app_ids.insert(app.id.clone());
            }
            app.name = app.name.replace('\0', "").trim().chars().take(120).collect();
            if app.name.is_empty() {
                app.name = "App".to_string();
            }
            app.path = app.path.replace('\0', "").trim().to_string();
            if app.icon.len() > MAX_ICON_DATA_URL_BYTES || app.icon.contains('\0') {
                app.icon = "icon:app".to_string();
            }
            if app.icon.trim().is_empty() {
                app.icon = "icon:app".to_string();
            }
            app.arguments = app
                .arguments
                .take()
                .map(|s| s.replace('\0', ""))
                .filter(|s| !s.trim().is_empty());
            app.working_dir = app
                .working_dir
                .take()
                .map(|s| s.replace('\0', ""))
                .filter(|s| !s.trim().is_empty());
        }
    }

    // Deduplicate and prune stale IDs from `folder_order`.
    if let Some(order) = cfg.folder_order.as_mut() {
        let mut seen = std::collections::HashSet::new();
        order.retain(|id| cfg.folders.contains_key(id) && seen.insert(id.clone()));
    }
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
/// Includes a tiny bounded retry for transient Windows sharing/AV locks (`32`, `5`).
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
        let mut last_err = None;
        for attempt in 0..3u32 {
            let res = unsafe {
                MoveFileExW(
                    PCWSTR::from_raw(src_w.as_ptr()),
                    PCWSTR::from_raw(dest_w.as_ptr()),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            };
            match res {
                Ok(()) => return Ok(()),
                Err(e) => {
                    let code = e.code().0 & 0xFFFF;
                    let io_err = std::io::Error::from_raw_os_error(code);
                    if (code == 32 || code == 5) && attempt < 2 {
                        last_err = Some(io_err);
                        std::thread::sleep(std::time::Duration::from_millis(20 * (attempt as u64 + 1)));
                        continue;
                    }
                    return Err(io_err);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| std::io::Error::other("replace failed")))
    }
    #[cfg(not(windows))]
    {
        fs::rename(src, dest)
    }
}

/// Supported schema version, storage bounds, and validation caps.
pub const CURRENT_SCHEMA_VERSION: u32 = 2;
pub const MAX_CORRUPT_BACKUPS: usize = 5;
pub const MAX_ICON_DATA_URL_BYTES: usize = 512 * 1024;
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

/// Read and validate configuration from user-specified source WITHOUT mutating
/// the live `folders.json` yet; the caller (`commands::import_config`) persists
/// only after sanitization, count caps, and validation succeed.
pub fn import_config(_app: &AppHandle, source_path: &str) -> Result<FoldersConfig, String> {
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
    Ok(cfg)
}
