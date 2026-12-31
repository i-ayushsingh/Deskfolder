// ============================================================
// DeskFolder — Tauri Commands Bridge
// ============================================================
//
// Exposes all authoritative Rust state mutations, window positioning,
// application launching, and shortcut operations to the frontend.

use crate::config;
use crate::icons;
use crate::launcher;
use crate::models::{AppEntry, Folder, FoldersConfig};
use crate::state::{AppEntryPatch, AppState};
use tauri::{AppHandle, Emitter, Manager, State, Window};
use uuid::Uuid;

/// Load authoritative state from Rust.
#[tauri::command]
pub fn load_state(state: State<'_, AppState>) -> Result<FoldersConfig, String> {
    Ok(state.get_config())
}

/// Create a new folder with an automatic desktop shortcut.
#[tauri::command]
pub fn create_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> Result<Folder, String> {
    state.create_folder(&app, name)
}

/// Rename an existing folder and update desktop shortcut metadata.
#[tauri::command]
pub fn rename_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<Folder, String> {
    state.rename_folder(&app, id, name)
}

/// Delete a folder and remove its desktop shortcut.
#[tauri::command]
pub fn delete_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    state.delete_folder(&app, id)
}

/// Add an application entry into a folder.
#[tauri::command]
pub fn add_app(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
    name: String,
    path: String,
    arguments: Option<String>,
    working_dir: Option<String>,
    icon: String,
) -> Result<AppEntry, String> {
    state.add_app(&app, folder_id, name, path, arguments, working_dir, icon)
}

/// Update an application entry.
#[tauri::command]
pub fn update_app(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
    app_id: String,
    patch: AppEntryPatch,
) -> Result<AppEntry, String> {
    state.update_app(&app, folder_id, app_id, patch)
}

/// Remove an application entry from a folder.
#[tauri::command]
pub fn remove_app(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
    app_id: String,
) -> Result<(), String> {
    state.remove_app(&app, folder_id, app_id)
}

/// Reorder application entries in a folder.
#[tauri::command]
pub fn reorder_apps(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
    ordered_ids: Vec<String>,
) -> Result<(), String> {
    state.reorder_apps(&app, folder_id, ordered_ids)
}

/// Deterministic open folder sequence.
#[tauri::command]
pub fn open_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
) -> Result<(), String> {
    state.open_folder(&app, &folder_id, None)
}

/// Close and hide the calling overlay window if `open_seq` matches the active
/// session. Prevents stale exit-animation callbacks from hiding or stripping
/// `WS_EX_TOPMOST` from a newly opened folder session.
#[tauri::command]
pub fn close_overlay(
    app: AppHandle,
    window: Window,
    state: State<'_, AppState>,
    open_seq: Option<u64>,
) -> Result<(), String> {
    let _op_guard = state
        .overlay_op_mutex
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let cur_seq = state.current_open_seq();
    if !state.try_close_session(open_seq) {
        return Ok(());
    }
    if let Some(overlay) = app.get_webview_window(window.label()) {
        return state.hide_overlay_native(&app, &overlay, cur_seq);
    }
    crate::hook::notify_overlay_hidden(cur_seq);
    let _ = window.set_always_on_top(false);
    window
        .hide()
        .map_err(|e| format!("hide overlay failed: {}", e))?;
    Ok(())
}

/// Adapt the open overlay window's bounds when Search or Edit Mode toggles.
/// Ignores stale requests belonging to a previous `open_seq` or different folder.
#[tauri::command]
pub fn resize_overlay(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
    search_visible: bool,
    edit_mode: bool,
    open_seq: Option<u64>,
) -> Result<Option<crate::monitor::LayoutDimensions>, String> {
    state.resize_active_overlay(&app, &folder_id, search_visible, edit_mode, open_seq)
}

/// Broadcast updated UI preferences (theme, motion) to all DeskFolder windows.
#[tauri::command]
pub fn broadcast_preferences(
    app: AppHandle,
    theme: String,
    motion: String,
) -> Result<(), String> {
    #[derive(serde::Serialize, Clone)]
    struct PrefsPayload {
        theme: String,
        motion: String,
    }
    let _ = app.emit("preferences-updated", PrefsPayload { theme, motion });
    Ok(())
}

/// Show (or recreate) the settings / dashboard window and bring it to foreground.
#[tauri::command]
pub fn show_dashboard(app: AppHandle) -> Result<(), String> {
    crate::state::ensure_and_show_dashboard(&app)?;
    Ok(())
}

/// Hide the settings / dashboard window.
#[tauri::command]
pub fn hide_dashboard(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        win.hide().map_err(|e| format!("hide dashboard: {}", e))?;
    }
    Ok(())
}

/// Minimize the settings / dashboard window.
#[tauri::command]
pub fn minimize_dashboard(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        win.minimize().map_err(|e| format!("minimize dashboard: {}", e))?;
    }
    Ok(())
}

/// Toggle maximize / unmaximize for the dashboard window.
#[tauri::command]
pub fn toggle_maximize_dashboard(app: AppHandle) -> Result<bool, String> {
    if let Some(win) = app.get_webview_window("main") {
        let is_max = win.is_maximized().unwrap_or(false);
        if is_max {
            win.unmaximize().map_err(|e| format!("unmaximize dashboard: {}", e))?;
            return Ok(false);
        } else {
            win.maximize().map_err(|e| format!("maximize dashboard: {}", e))?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Query whether the management dashboard window is currently maximized.
#[tauri::command]
pub fn is_dashboard_maximized(app: AppHandle) -> Result<bool, String> {
    if let Some(win) = app.get_webview_window("main") {
        return Ok(win.is_maximized().unwrap_or(false));
    }
    Ok(false)
}

/// Query whether the desktop single-click hook is currently paused.
#[tauri::command]
pub fn get_hook_paused() -> Result<bool, String> {
    Ok(crate::hook::is_hook_paused())
}

/// Pause or resume the desktop single-click hook, keeping the system tray in sync.
#[tauri::command]
pub fn set_hook_paused(app: AppHandle, paused: bool) -> Result<(), String> {
    crate::tray::set_hook_paused_synced(&app, paused);
    Ok(())
}

/// Resolve a clean human-readable display name for an executable or shortcut path.
#[tauri::command]
pub fn resolve_target_name(path: String) -> Result<Option<String>, String> {
    Ok(crate::system::resolve_display_name_for_path(&path))
}

/// Dismiss overlay, restore/recreate dashboard, and navigate directly to folder editor.
#[tauri::command]
pub fn edit_folder_in_dashboard(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
) -> Result<(), String> {
    state.dismiss_overlay_for_navigation(&app);
    state.set_pending_dashboard_nav("edit", folder_id.clone());
    let win = crate::state::ensure_and_show_dashboard(&app)?;
    let _ = win.emit("open-edit-folder", folder_id);
    Ok(())
}

/// Dismiss overlay, restore/recreate dashboard, navigate to folder editor, and open Add applications dialog.
#[tauri::command]
pub fn add_app_in_dashboard(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
) -> Result<(), String> {
    state.dismiss_overlay_for_navigation(&app);
    state.set_pending_dashboard_nav("add_app", folder_id.clone());
    let win = crate::state::ensure_and_show_dashboard(&app)?;
    let _ = win.emit("open-add-app-folder", folder_id);
    Ok(())
}

/// Atomically consume any pending management-window navigation request.
#[tauri::command]
pub fn take_pending_dashboard_nav(
    state: State<'_, AppState>,
) -> Result<Option<crate::state::PendingDashboardNav>, String> {
    Ok(state.take_pending_dashboard_nav())
}

/// Save or update an entire folder (including apps, customization, name, icons).
#[tauri::command]
pub fn save_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: Folder,
) -> Result<Folder, String> {
    state.save_folder(&app, folder)
}

/// Validate application target path existence.
#[tauri::command]
pub fn validate_app(path: String) -> Result<bool, String> {
    Ok(launcher::validate_target(&path))
}

/// Re-check shortcut + target health for all folders and apps.
/// Detection only (never recreates anything): persists and broadcasts via
/// `state-updated` when any `shortcutStatus`/`missing` flag changes, so the
/// dashboard banner ("Desktop icon deleted — re-add or remove?") stays
/// current while the app runs, not just after a restart.
#[tauri::command]
pub fn refresh_health(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.validate_all_apps(&app)
}

/// Repair missing or broken desktop shortcut.
#[tauri::command]
pub fn repair_shortcut(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
) -> Result<String, String> {
    state.repair_shortcut(&app, folder_id)
}

/// Reorder folders for dashboard display.
#[tauri::command]
pub fn reorder_folders(
    app: AppHandle,
    state: State<'_, AppState>,
    ordered_ids: Vec<String>,
) -> Result<(), String> {
    state.reorder_folders(&app, ordered_ids)
}

/// Reveal an executable or shortcut in Windows File Explorer.
#[tauri::command]
pub fn reveal_in_explorer(path: String) -> Result<(), String> {
    if path.is_empty() {
        return Err("reveal_in_explorer: empty path".to_string());
    }
    if path.len() > 32767 {
        return Err("reveal_in_explorer: path too long".to_string());
    }
    if path.contains('\0') || path.chars().any(|c| c.is_control()) {
        return Err("reveal_in_explorer: path contains invalid control characters".to_string());
    }
    #[cfg(windows)]
    {
        use std::process::Command;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let clean_path = path.replace('/', "\\");
        Command::new("explorer")
            .arg(format!("/select,{}", clean_path))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to reveal in explorer: {}", e))?;
    }
    Ok(())
}

/// Validate an open_url target: allowlist http/https/mailto only.
fn validate_open_url(url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Err("open_url: empty URL".to_string());
    }
    if url.len() > 2048 {
        return Err("open_url: URL too long".to_string());
    }
    if url.contains('\0') {
        return Err("open_url: URL contains NUL".to_string());
    }
    if url.chars().any(|c| c.is_control()) {
        return Err("open_url: URL contains control characters".to_string());
    }
    if url.contains('"') || url.contains('\'') || url.contains('`') {
        return Err("open_url: URL contains quotes".to_string());
    }
    if url.starts_with("\\\\") {
        return Err("open_url: UNC paths not allowed".to_string());
    }
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
        Ok(())
    } else {
        Err("open_url: only http://, https:// and mailto: URLs are allowed".to_string())
    }
}

/// Open a URL in the user's default web browser.
#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    let clean = url.trim().to_string();
    validate_open_url(&clean)?;
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let wide_verb: Vec<u16> = std::ffi::OsStr::new("open").encode_wide().chain(Some(0)).collect();
        let wide_url: Vec<u16> = std::ffi::OsStr::new(&clean).encode_wide().chain(Some(0)).collect();
        unsafe {
            let result = ShellExecuteW(
                None,
                PCWSTR::from_raw(wide_verb.as_ptr()),
                PCWSTR::from_raw(wide_url.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if (result.0 as usize) <= 32 {
                return Err(format!("Failed to open URL: ShellExecuteW code {}", result.0 as usize));
            }
        }
    }
    #[cfg(not(windows))]
    {
        return Err("open_url only supported on Windows in v0.2.0".to_string());
    }
    Ok(())
}

/// Launch application detached from DeskFolder.
#[tauri::command]
pub fn launch_app(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    arguments: Option<String>,
    working_dir: Option<String>,
    folder_id: Option<String>,
    app_id: Option<String>,
) -> Result<(), String> {
    let result = launcher::launch_app(&path, arguments.as_deref(), working_dir.as_deref());
    // Record MRU timestamp only after a successful launch (never on failure).
    match &result {
        Ok(()) => {
            if let (Some(fid), Some(aid)) = (folder_id.as_ref(), app_id.as_ref()) {
                state.record_app_launch(&app, fid, aid);
            }
        }
        Err(err) => {
            // Log error category only — never log user arguments.
            config::log_diag(&app, "launch_failed", err);
        }
    }
    result
}

/// Extract icon from .exe or .lnk asynchronously and cache as PNG.
#[tauri::command]
pub async fn extract_icon(app: AppHandle, target_path: String) -> Result<String, String> {
    std::thread::spawn(move || icons::extract_icon(&app, &target_path))
        .join()
        .map_err(|_| "Icon extraction thread panicked".to_string())?
}

/// Export configuration to a file.
#[tauri::command]
pub fn export_config(
    app: AppHandle,
    state: State<'_, AppState>,
    destination_path: String,
) -> Result<(), String> {
    if destination_path.is_empty() || destination_path.chars().any(|c| c.is_control()) {
        return Err("export_config: invalid destination path".to_string());
    }
    if !destination_path.to_ascii_lowercase().ends_with(".json") {
        return Err("export_config: destination must end with .json".to_string());
    }
    let lower = destination_path.to_ascii_lowercase();
    if lower.contains("start menu\\programs\\startup") || lower.contains("system32") {
        return Err("export_config: destination inside Startup/System32 is not allowed".to_string());
    }
    let cfg = state.get_config();
    config::export_config(&app, &destination_path, &cfg)
}

/// Import configuration from a file and reconcile desktop shortcuts.
#[tauri::command]
pub fn import_config(
    app: AppHandle,
    state: State<'_, AppState>,
    source_path: String,
) -> Result<FoldersConfig, String> {
    // Size cap before parsing (2 MB).
    let meta = std::fs::metadata(&source_path).map_err(|e| format!("import stat failed: {}", e))?;
    if meta.len() > 2 * 1024 * 1024 {
        return Err("import_config: file exceeds 2 MB cap".to_string());
    }
    let mut imported = config::import_config(&app, &source_path)?;
    // Count caps after parse.
    let total_apps: usize = imported.folders.values().map(|f| f.apps.len()).sum();
    if imported.folders.len() > 100 || total_apps > 2000 {
        return Err("import_config: config exceeds caps (max 100 folders / 2000 apps)".to_string());
    }
    // Sanitize: regen non-UUID ids, remap folder_order, strip untrusted shortcut/icon paths, reset missing flags.
    let mut id_remap: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut remapped_folders: std::collections::HashMap<String, Folder> = std::collections::HashMap::new();
    for (orig_key, mut folder) in imported.folders.into_iter() {
        let new_id = if Uuid::parse_str(&folder.id).is_err() {
            Uuid::new_v4().to_string()
        } else {
            folder.id.clone()
        };
        id_remap.insert(orig_key, new_id.clone());
        id_remap.insert(folder.id.clone(), new_id.clone());
        folder.id = new_id.clone();
        folder.shortcut_path = None;
        folder.shortcut_status = None;
        folder.custom_icon_path = None;
        for app_entry in folder.apps.iter_mut() {
            if Uuid::parse_str(&app_entry.id).is_err() {
                app_entry.id = Uuid::new_v4().to_string();
            }
            app_entry.missing = !launcher::validate_target(&app_entry.path);
        }
        remapped_folders.insert(new_id, folder);
    }
    imported.folders = remapped_folders;
    if let Some(order) = imported.folder_order.as_mut() {
        let mut seen = std::collections::HashSet::new();
        *order = order
            .iter()
            .filter_map(|old| id_remap.get(old).cloned())
            .filter(|id| imported.folders.contains_key(id) && seen.insert(id.clone()))
            .collect();
    }
    config::sanitize_config(&mut imported);
    // Reconcile desktop shortcuts for all imported folders (Fix B8)
    for folder in imported.folders.values_mut() {
        match crate::shortcut::create_or_update(&app, folder) {
            Ok(sc_path) => {
                folder.shortcut_path = Some(sc_path.to_string_lossy().to_string());
                folder.shortcut_status = Some("ok".to_string());
            }
            Err(e) => {
                folder.shortcut_status = Some("error".to_string());
                config::log_diag(&app, "import_shortcut_failed", &e);
            }
        }
    }
    state.persist_and_broadcast(&app, imported.clone())?;
    Ok(imported)
}

/// Handshake from an overlay WebView signaling ready state. Flushes that
/// window's pending open request (each folder window boots independently).
#[tauri::command]
pub fn overlay_ready(app: AppHandle, window: Window, state: State<'_, AppState>) -> Result<(), String> {
    state.handle_overlay_ready(&app, window.label());
    Ok(())
}

/// Exit the entire DeskFolder process completely.
#[tauri::command]
pub fn quit_app(app: AppHandle) -> Result<(), String> {
    crate::state::mark_app_quitting();
    crate::hook::shutdown_hook();
    crate::tray::remove_tray(&app);
    app.exit(0);
    Ok(())
}

/// Get whether Windows autostart at sign-in is enabled.
#[tauri::command]
pub fn get_autostart() -> Result<bool, String> {
    Ok(crate::system::get_autostart_enabled())
}

/// Enable or disable Windows autostart at sign-in (starts with `--background`)
/// and persist the user's explicit preference so future launches respect it.
#[tauri::command]
pub fn set_autostart(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    crate::system::set_autostart_enabled(enabled)?;
    let _ = state.mutate_config(&app, |cfg| {
        cfg.autostart_configured = Some(true);
        cfg.autostart_enabled = Some(enabled);
        Ok(())
    });
    Ok(())
}

/// Retrieve any config/backup recovery warning message recorded at startup.
#[tauri::command]
pub fn get_recovery_warning(state: State<'_, AppState>) -> Result<Option<String>, String> {
    Ok(state.get_recovery_warning())
}

/// Dismiss the startup config/backup recovery warning banner.
#[tauri::command]
pub fn dismiss_recovery_warning(state: State<'_, AppState>) -> Result<(), String> {
    state.dismiss_recovery_warning();
    Ok(())
}

/// Open the DeskFolder configuration directory in File Explorer.
#[tauri::command]
pub fn open_config_dir(app: AppHandle) -> Result<(), String> {
    let dir = config::app_data_dir(&app)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        Command::new("explorer")
            .arg(dir)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to open config folder: {}", e))?;
    }
    Ok(())
}

/// Export the raw on-disk `folders.json` file (even if malformed) without parsing or modifying it.
#[tauri::command]
pub fn export_raw_config(app: AppHandle, destination_path: String) -> Result<(), String> {
    if destination_path.is_empty() || destination_path.chars().any(|c| c.is_control()) {
        return Err("export_raw_config: invalid destination path".to_string());
    }
    if !destination_path.to_ascii_lowercase().ends_with(".json") {
        return Err("export_raw_config: destination must end with .json".to_string());
    }
    let src = config::config_path(&app)?;
    if !src.exists() {
        return Err("No configuration file exists to export.".to_string());
    }
    std::fs::copy(&src, &destination_path)
        .map_err(|e| format!("Failed to export raw config: {}", e))?;
    Ok(())
}

/// Explicitly reset configuration to empty after preserving any existing files as `.corrupt.*` backups.
#[tauri::command]
pub fn reset_config_with_backup(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let path = config::config_path(&app)?;
    let backup_path = config::backup_config_path(&app)?;
    let _ = config::preserve_corrupt_files(&path, &backup_path);
    let empty = FoldersConfig::default();
    state.persist_and_broadcast(&app, empty)?;
    state.dismiss_recovery_warning();
    Ok(())
}

/// Retrieve the Windows 11 system accent color hex code.
#[tauri::command]
pub fn get_system_accent() -> Result<String, String> {
    Ok(crate::system::get_system_accent_color())
}

/// Retrieve installed applications from Windows Start Menu and Desktop (cached, with optional rescan).
#[tauri::command]
pub async fn get_installed_apps(
    app: AppHandle,
    force_refresh: Option<bool>,
) -> Result<Vec<crate::system::InstalledAppEntry>, String> {
    let refresh = force_refresh.unwrap_or(false);
    let handle = app.clone();
    std::thread::spawn(move || {
        let state = handle.state::<AppState>();
        state.get_or_scan_installed_apps(&handle, refresh)
    })
    .join()
    .map_err(|_| "Installed apps scan thread panicked".to_string())
}
