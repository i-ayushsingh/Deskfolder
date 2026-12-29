// ============================================================
// DeskFolder — Authoritative Rust Application State Manager
// ============================================================
//
// Rust is the single source of truth for:
//   - Folders, app entries, validation status, and shortcuts.
//   - Single reusable overlay positioning and window lifecycle.
//   - Synchronized broadcast events across all WebViews.

use crate::config;
use crate::launcher;
use crate::models::{AppEntry, Folder, FoldersConfig, OpenFolderPayload, OpenMenuPayload};
use crate::monitor;
use crate::shortcut;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize};
use uuid::Uuid;

/// Single reusable overlay window label (replaces one WebView2 window per folder).
pub const OVERLAY_LABEL: &str = "overlay";

/// Window within which duplicate hook + shortcut launch events for the same
/// folder/action are ignored.
pub const OPEN_DEBOUNCE_WINDOW: Duration = Duration::from_millis(450);

/// Longer window within which a delayed `--open-folder` subprocess launch is
/// ignored after the hook has already opened the folder, preventing the open
/// popover from teleporting to a new mouse position when the subprocess arrives.
pub const CLI_OPEN_DEBOUNCE_WINDOW: Duration = Duration::from_millis(2500);

/// Pure debounce helper (unit-testable).
pub(crate) fn should_debounce_open(last: Option<Instant>, now: Instant, window: Duration) -> bool {
    match last {
        Some(prev) => now.saturating_duration_since(prev) < window,
        None => false,
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AppEntryPatch {
    pub name: Option<String>,
    pub path: Option<String>,
    pub arguments: Option<String>,
    pub working_dir: Option<String>,
    pub icon: Option<String>,
}

/// Shared self-target guard: true when `path` is the DeskFolder executable
/// (file-name compare, not substring) or `arguments` contain `--open-folder`
/// referencing one of the managed folder ids.
pub(crate) fn is_deskfolder_self_target(
    path: &str,
    arguments: Option<&str>,
    managed_ids: &[String],
) -> bool {
    let trimmed = path.trim();
    let file_is_self = Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .map(|n| n.eq_ignore_ascii_case("deskfolder.exe"))
        .unwrap_or(false);
    if file_is_self {
        return true;
    }
    if let Ok(exe) = std::env::current_exe() {
        if exe
            .to_str()
            .map(|s| s.eq_ignore_ascii_case(trimmed))
            .unwrap_or(false)
        {
            return true;
        }
    }
    if let Some(args) = arguments {
        if args.contains("--open-folder") {
            if managed_ids.is_empty() {
                return true;
            }
            return managed_ids.iter().any(|id| args.contains(id));
        }
    }
    false
}

/// A folder-open request waiting for the reusable overlay WebView to boot
/// and call `overlay_ready`.
#[derive(Debug, Clone)]
pub(crate) struct PendingOpen {
    folder_id: String,
    cursor: Option<(i32, i32)>,
    menu: bool,
}

pub struct AppState {
    pub config: Arc<RwLock<FoldersConfig>>,
    /// Serializes disk saves so `config.write()` is never held across disk I/O.
    save_mutex: Arc<Mutex<()>>,
    pub(crate) pending_opens: Arc<Mutex<HashMap<String, PendingOpen>>>,
    pub(crate) ready_windows: Arc<Mutex<HashSet<String>>>,
    pub installed_apps_cache: Arc<Mutex<Option<Vec<crate::system::InstalledAppEntry>>>>,
    /// Tracks recent open/menu requests to debounce hook + shortcut double-fires.
    last_open_events: Arc<Mutex<HashMap<(String, bool), Instant>>>,
    /// Never cleared on `close_overlay`: tracks when each folder was last opened so a
    /// slow `--open-folder` subprocess (600-1500ms) cannot teleport/reopen at a moved cursor.
    last_folder_open_times: Arc<Mutex<HashMap<String, Instant>>>,
    /// Currently displayed `(folder_id, is_menu)` while the overlay window is open.
    active_overlay_view: Arc<Mutex<Option<(String, bool)>>>,
    /// Optional recovery warning shown in the Dashboard if config/backup was corrupt.
    recovery_warning: Arc<Mutex<Option<String>>>,
}

impl AppState {
    pub fn new(initial_config: FoldersConfig) -> Self {
        Self {
            config: Arc::new(RwLock::new(initial_config)),
            save_mutex: Arc::new(Mutex::new(())),
            pending_opens: Arc::new(Mutex::new(HashMap::new())),
            ready_windows: Arc::new(Mutex::new(HashSet::new())),
            installed_apps_cache: Arc::new(Mutex::new(None)),
            last_open_events: Arc::new(Mutex::new(HashMap::new())),
            last_folder_open_times: Arc::new(Mutex::new(HashMap::new())),
            active_overlay_view: Arc::new(Mutex::new(None)),
            recovery_warning: Arc::new(Mutex::new(None)),
        }
    }

    pub fn set_recovery_warning(&self, warning: Option<String>) {
        if let Ok(mut guard) = self.recovery_warning.lock() {
            *guard = warning;
        }
    }

    pub fn get_recovery_warning(&self) -> Option<String> {
        self.recovery_warning
            .lock()
            .ok()
            .and_then(|g| g.clone())
    }

    pub fn dismiss_recovery_warning(&self) {
        self.set_recovery_warning(None);
    }

    /// Clear debounce timestamps when the overlay is explicitly closed so an
    /// immediate deliberate reopen works without waiting.
    pub fn clear_open_debounce(&self) {
        if let Ok(mut map) = self.last_open_events.lock() {
            map.clear();
        }
        if let Ok(mut active) = self.active_overlay_view.lock() {
            *active = None;
        }
    }

    fn check_and_record_open(&self, folder_id: &str, menu: bool) -> bool {
        let now = Instant::now();
        let mut map = self.last_open_events.lock().unwrap_or_else(|e| {
            eprintln!("[DeskFolder] last_open_events lock poisoned, recovering");
            e.into_inner()
        });
        // Keep map tiny.
        map.retain(|_, t| now.saturating_duration_since(*t) < Duration::from_secs(5));
        let key = (folder_id.to_string(), menu);
        if should_debounce_open(map.get(&key).copied(), now, OPEN_DEBOUNCE_WINDOW) {
            return false;
        }
        map.insert(key, now);
        if !menu {
            if let Ok(mut times) = self.last_folder_open_times.lock() {
                times.retain(|_, t| now.saturating_duration_since(*t) < Duration::from_secs(10));
                times.insert(folder_id.to_string(), now);
            }
        }
        true
    }

    /// Retrieve cached installed apps or scan on demand.
    pub fn get_or_scan_installed_apps(
        &self,
        app: &AppHandle,
        force_refresh: bool,
    ) -> Vec<crate::system::InstalledAppEntry> {
        if !force_refresh {
            let guard = self.installed_apps_cache.lock().unwrap_or_else(|e| {
                eprintln!("[DeskFolder] installed_apps_cache lock poisoned, recovering");
                e.into_inner()
            });
            if let Some(cached) = guard.as_ref() {
                return cached.clone();
            }
        }

        let scanned = crate::system::scan_installed_apps(app);
        let mut guard = self.installed_apps_cache.lock().unwrap_or_else(|e| {
            eprintln!("[DeskFolder] installed_apps_cache lock poisoned, recovering");
            e.into_inner()
        });
        *guard = Some(scanned.clone());
        scanned
    }

    /// Read current config snapshot.
    pub fn get_config(&self) -> FoldersConfig {
        self.config
            .read()
            .unwrap_or_else(|e| {
                eprintln!("[DeskFolder] config lock poisoned, recovering");
                e.into_inner()
            })
            .clone()
    }

    /// Atomically mutate in-memory state under a SHORT write lock, release the
    /// write lock before any disk I/O, serialize persistence via `save_mutex`,
    /// update the hook lookup cache, and broadcast to all windows.
    pub fn mutate_config<F, R>(&self, app: &AppHandle, f: F) -> Result<R, String>
    where
        F: FnOnce(&mut FoldersConfig) -> Result<R, String>,
    {
        let result = {
            let mut lock = self.config.write().unwrap_or_else(|e| {
                eprintln!("[DeskFolder] config lock poisoned, recovering");
                e.into_inner()
            });
            f(&mut lock)?
        };
        // Persist latest state under save_mutex (never holding config.write() during disk I/O).
        let snapshot = {
            let _save_guard = self.save_mutex.lock().unwrap_or_else(|e| {
                eprintln!("[DeskFolder] save_mutex poisoned, recovering");
                e.into_inner()
            });
            let latest = self.get_config();
            config::save(app, &latest)?;
            latest
        };
        crate::hook::update_hook_cache(&snapshot);
        let _ = app.emit("state-updated", &snapshot);
        Ok(result)
    }

    /// Update in-memory state, persist to disk, and broadcast to all windows.
    pub fn persist_and_broadcast(&self, app: &AppHandle, new_cfg: FoldersConfig) -> Result<(), String> {
        self.mutate_config(app, |cfg| {
            *cfg = new_cfg;
            Ok(())
        })
    }

    /// Validate all applications and shortcuts OUTSIDE any config lock, then
    /// briefly acquire the write lock only to apply changed status flags.
    pub fn validate_all_apps(&self, app: &AppHandle) -> Result<(), String> {
        let snapshot = self.get_config();
        let mut shortcut_updates: Vec<(String, Option<String>, String)> = Vec::new();
        let mut app_updates: Vec<(String, String, String, bool)> = Vec::new();

        for (fid, folder) in &snapshot.folders {
            let sc_exists = shortcut::exists(app, folder);
            let status = if sc_exists { "ok" } else { "missing" };
            if folder.shortcut_status.as_deref() != Some(status) {
                shortcut_updates.push((fid.clone(), folder.shortcut_path.clone(), status.to_string()));
            }
            for app_entry in &folder.apps {
                let exists = launcher::validate_target(&app_entry.path);
                let missing = !exists;
                if app_entry.missing != missing {
                    app_updates.push((fid.clone(), app_entry.id.clone(), app_entry.path.clone(), missing));
                }
            }
        }

        if shortcut_updates.is_empty() && app_updates.is_empty() {
            return Ok(());
        }

        let mut changed = false;
        let mut shortcut_changed = false;
        {
            let mut lock = self.config.write().unwrap_or_else(|e| {
                eprintln!("[DeskFolder] config lock poisoned, recovering");
                e.into_inner()
            });
            for (fid, checked_sc_path, status) in shortcut_updates {
                if let Some(folder) = lock.folders.get_mut(&fid) {
                    // Only apply if shortcut_path wasn't concurrently updated.
                    if folder.shortcut_path == checked_sc_path
                        && folder.shortcut_status.as_deref() != Some(status.as_str())
                    {
                        folder.shortcut_status = Some(status);
                        changed = true;
                        shortcut_changed = true;
                    }
                }
            }
            for (fid, aid, checked_path, missing) in app_updates {
                if let Some(folder) = lock.folders.get_mut(&fid) {
                    if let Some(entry) = folder.apps.iter_mut().find(|a| a.id == aid) {
                        if entry.path == checked_path && entry.missing != missing {
                            entry.missing = missing;
                            changed = true;
                        }
                    }
                }
            }
        }

        if changed {
            let latest = {
                let _save_guard = self.save_mutex.lock().unwrap_or_else(|e| {
                    eprintln!("[DeskFolder] save_mutex poisoned, recovering");
                    e.into_inner()
                });
                let latest = self.get_config();
                config::save(app, &latest)?;
                latest
            };
            if shortcut_changed {
                crate::hook::update_hook_cache(&latest);
            }
            let _ = app.emit("state-updated", &latest);
        }

        Ok(())
    }

    /// Create a new folder, persist first, then create its desktop shortcut outside locks.
    pub fn create_folder(&self, app: &AppHandle, name: String) -> Result<Folder, String> {
        let id = Uuid::new_v4().to_string();
        let folder_name = if name.trim().is_empty() {
            "New Folder".to_string()
        } else {
            name.trim().to_string()
        };

        let mut folder = Folder {
            id: id.clone(),
            name: folder_name.clone(),
            apps: Vec::new(),
            created_at: chrono_timestamp(),
            shortcut_path: None,
            shortcut_status: Some("missing".to_string()),
            icon_type: Some("grid".to_string()),
            custom_icon_path: None,
            grid_preview: Some("2x2".to_string()),
            columns: Some(4),
            layout: Some("default".to_string()),
            show_header: Some(true),
            show_labels: Some(true),
            show_on_tray: Some(false),
            sort_by: None,
        };

        // Persist to disk first (outside lock)
        self.mutate_config(app, |cfg| {
            cfg.folders.insert(id.clone(), folder.clone());
            if let Some(order) = &mut cfg.folder_order {
                if !order.contains(&id) {
                    order.push(id.clone());
                }
            }
            Ok(())
        })?;

        // Then create shortcut on desktop (outside any lock)
        if let Ok(sc_path) = shortcut::create_or_update(app, &folder) {
            let sc_str = sc_path.to_string_lossy().to_string();
            folder.shortcut_path = Some(sc_str);
            folder.shortcut_status = Some("ok".to_string());
            let _ = self.mutate_config(app, |cfg| {
                if let Some(f) = cfg.folders.get_mut(&id) {
                    f.shortcut_path = folder.shortcut_path.clone();
                    f.shortcut_status = folder.shortcut_status.clone();
                }
                Ok(())
            });
        }

        Ok(folder)
    }

    /// Save or update an entire folder (including apps, customization, name, icons).
    pub fn save_folder(&self, app: &AppHandle, folder: Folder) -> Result<Folder, String> {
        let id = folder.id.clone();
        // Self-target guard OUTSIDE any lock (inspects target/arguments, never folder name).
        {
            let cfg = self.get_config();
            let mut ids: Vec<String> = cfg.folders.keys().cloned().collect();
            if !ids.contains(&id) {
                ids.push(id.clone());
            }
            for a in &folder.apps {
                if is_deskfolder_self_target(&a.path, a.arguments.as_deref(), &ids)
                    || shortcut::is_deskfolder_shortcut_file(Path::new(a.path.trim()))
                {
                    return Err("DeskFolder groups cannot be added inside another group".to_string());
                }
            }
        }
        self.mutate_config(app, |cfg| {
            cfg.folders.insert(id.clone(), folder.clone());
            Ok(folder.clone())
        })?;
        // Shortcut COM + icon generation happen OUTSIDE any config lock.
        if let Ok(sc_path) = shortcut::create_or_update(app, &folder) {
            let path_str = sc_path.to_string_lossy().to_string();
            let _ = self.mutate_config(app, |cfg| {
                if let Some(f) = cfg.folders.get_mut(&id) {
                    f.shortcut_path = Some(path_str);
                    f.shortcut_status = Some("ok".to_string());
                }
                Ok(())
            });
        }
        let updated = self.get_config().folders.get(&id).cloned().unwrap_or(folder);
        Ok(updated)
    }

    /// Rename an existing folder; performs shortcut COM & disk work OUTSIDE the config lock.
    pub fn rename_folder(&self, app: &AppHandle, id: String, name: String) -> Result<Folder, String> {
        let renamed_snapshot = self.mutate_config(app, |cfg| {
            let folder = cfg
                .folders
                .get_mut(&id)
                .ok_or_else(|| format!("Folder '{}' not found", id))?;

            let new_name = if name.trim().is_empty() {
                folder.name.clone()
            } else {
                name.trim().to_string()
            };

            folder.name = new_name;
            Ok(folder.clone())
        })?;

        // Shortcut COM + icon + shell notify happen OUTSIDE any lock.
        if let Ok(sc_path) = shortcut::create_or_update(app, &renamed_snapshot) {
            let path_str = sc_path.to_string_lossy().to_string();
            let _ = self.mutate_config(app, |cfg| {
                if let Some(f) = cfg.folders.get_mut(&id) {
                    f.shortcut_path = Some(path_str);
                    f.shortcut_status = Some("ok".to_string());
                }
                Ok(())
            });
        }

        let updated = self
            .get_config()
            .folders
            .get(&id)
            .cloned()
            .unwrap_or(renamed_snapshot);
        Ok(updated)
    }

    /// Delete a folder, remove its desktop shortcut, hide the overlay if showing
    /// this folder, and persist.
    pub fn delete_folder(&self, app: &AppHandle, id: String) -> Result<(), String> {
        if let Some(folder) = self.get_config().folders.get(&id) {
            let _ = shortcut::remove(app, folder);
        } else {
            let _ = shortcut::remove_by_id(app, &id);
        }
        // Clear pending open if it was targeting this deleted folder.
        if let Ok(mut pending) = self.pending_opens.lock() {
            pending.retain(|_, p| p.folder_id != id);
        }
        self.mutate_config(app, |cfg| {
            cfg.folders.remove(&id);
            if let Some(order) = &mut cfg.folder_order {
                order.retain(|fid| fid != &id);
            }
            Ok(())
        })
    }

    /// Add an application entry into a folder.
    /// Self-reference guard detects DeskFolder shortcuts by exact path, target exe,
    /// and `--open-folder` arguments — NEVER by matching folder display name
    /// (so a real `Chrome.lnk` can be added to a group named `"Chrome"`).
    pub fn add_app(
        &self,
        app: &AppHandle,
        folder_id: String,
        name: String,
        path: String,
        arguments: Option<String>,
        working_dir: Option<String>,
        icon: String,
    ) -> Result<AppEntry, String> {
        let path_clean = path.trim();

        // Check self-reference OUTSIDE any write lock (COM read for .lnk target/args).
        let (is_exact_known_shortcut, ids) = {
            let cfg = self.get_config();
            let exact_match = cfg.folders.values().any(|f| {
                f.shortcut_path
                    .as_deref()
                    .map(|sc| sc.eq_ignore_ascii_case(path_clean))
                    .unwrap_or(false)
            });
            let ids: Vec<String> = cfg.folders.keys().cloned().collect();
            (exact_match, ids)
        };

        let is_deskfolder_lnk = shortcut::is_deskfolder_shortcut_file(Path::new(path_clean));
        let is_deskfolder_exe = is_deskfolder_self_target(path_clean, arguments.as_deref(), &ids);

        if is_exact_known_shortcut || is_deskfolder_lnk || is_deskfolder_exe {
            return Err("DeskFolder groups cannot be added inside another group".to_string());
        }

        let exists = launcher::validate_target(path_clean);
        self.mutate_config(app, |cfg| {
            let folder = cfg
                .folders
                .get_mut(&folder_id)
                .ok_or_else(|| format!("Folder '{}' not found", folder_id))?;

            let entry = AppEntry {
                id: Uuid::new_v4().to_string(),
                name: if name.trim().is_empty() {
                    "App".to_string()
                } else {
                    name.trim().to_string()
                },
                path: path_clean.to_string(),
                arguments: arguments.filter(|s| !s.trim().is_empty()),
                working_dir: working_dir.filter(|s| !s.trim().is_empty()),
                icon: if icon.trim().is_empty() {
                    "icon:app".to_string()
                } else {
                    icon
                },
                missing: !exists,
                last_launched: None,
            };

            folder.apps.push(entry.clone());
            Ok(entry)
        })
    }

    /// Update an existing application entry.
    pub fn update_app(
        &self,
        app: &AppHandle,
        folder_id: String,
        app_id: String,
        patch: AppEntryPatch,
    ) -> Result<AppEntry, String> {
        // Pre-validate patched path OUTSIDE any config lock (COM / filesystem check).
        let patched_path_exists = patch
            .path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(launcher::validate_target);
        if let Some(p) = patch.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if shortcut::is_deskfolder_shortcut_file(Path::new(p)) {
                return Err("DeskFolder groups cannot be added inside another group".to_string());
            }
        }

        self.mutate_config(app, |cfg| {
            let ids: Vec<String> = cfg.folders.keys().cloned().collect();
            let folder = cfg
                .folders
                .get_mut(&folder_id)
                .ok_or_else(|| format!("Folder '{}' not found", folder_id))?;

            let entry = folder
                .apps
                .iter_mut()
                .find(|a| a.id == app_id)
                .ok_or_else(|| format!("App '{}' not found in folder '{}'", app_id, folder_id))?;

            let mut candidate = entry.clone();
            if let Some(n) = patch.name {
                if !n.trim().is_empty() {
                    candidate.name = n.trim().to_string();
                }
            }
            if let Some(p) = patch.path {
                if !p.trim().is_empty() {
                    candidate.path = p.trim().to_string();
                    if let Some(ex) = patched_path_exists {
                        candidate.missing = !ex;
                    }
                }
            }
            if let Some(args) = patch.arguments {
                candidate.arguments = if args.trim().is_empty() {
                    None
                } else {
                    Some(args.trim().to_string())
                };
            }
            if let Some(dir) = patch.working_dir {
                candidate.working_dir = if dir.trim().is_empty() {
                    None
                } else {
                    Some(dir.trim().to_string())
                };
            }
            if let Some(ic) = patch.icon {
                if !ic.trim().is_empty() {
                    candidate.icon = ic;
                }
            }

            if is_deskfolder_self_target(&candidate.path, candidate.arguments.as_deref(), &ids) {
                return Err("DeskFolder groups cannot be added inside another group".to_string());
            }

            *entry = candidate.clone();
            Ok(candidate)
        })
    }

    /// Remove an application entry from a folder.
    pub fn remove_app(&self, app: &AppHandle, folder_id: String, app_id: String) -> Result<(), String> {
        self.mutate_config(app, |cfg| {
            let folder = cfg
                .folders
                .get_mut(&folder_id)
                .ok_or_else(|| format!("Folder '{}' not found", folder_id))?;

            folder.apps.retain(|a| a.id != app_id);
            Ok(())
        })
    }

    /// Reorder applications in a folder.
    pub fn reorder_apps(
        &self,
        app: &AppHandle,
        folder_id: String,
        ordered_ids: Vec<String>,
    ) -> Result<(), String> {
        self.mutate_config(app, |cfg| {
            let folder = cfg
                .folders
                .get_mut(&folder_id)
                .ok_or_else(|| format!("Folder '{}' not found", folder_id))?;

            let mut reordered = Vec::new();
            for id in &ordered_ids {
                if let Some(app_entry) = folder.apps.iter().find(|a| &a.id == id).cloned() {
                    reordered.push(app_entry);
                }
            }
            for a in &folder.apps {
                if !reordered.iter().any(|r| &r.id == &a.id) {
                    reordered.push(a.clone());
                }
            }

            folder.apps = reordered;
            Ok(())
        })
    }

    /// Reorder folders in dashboard.
    pub fn reorder_folders(
        &self,
        app: &AppHandle,
        ordered_ids: Vec<String>,
    ) -> Result<(), String> {
        self.mutate_config(app, |cfg| {
            cfg.folder_order = Some(ordered_ids);
            Ok(())
        })
    }

    /// Record app launch timestamp (MRU sorting).
    pub fn record_app_launch(&self, app: &AppHandle, folder_id: &str, app_id: &str) {
        use std::time::{SystemTime, UNIX_EPOCH};
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let _ = self.mutate_config(app, |cfg| {
            if let Some(folder) = cfg.folders.get_mut(folder_id) {
                if let Some(app_entry) = folder.apps.iter_mut().find(|a| a.id == app_id) {
                    app_entry.last_launched = Some(now_secs);
                }
            }
            Ok(())
        });
    }

    /// Recreate or repair the desktop shortcut for a folder.
    /// Runs COM / disk work OUTSIDE any config lock.
    pub fn repair_shortcut(&self, app: &AppHandle, folder_id: String) -> Result<String, String> {
        let folder = self
            .get_config()
            .folders
            .get(&folder_id)
            .cloned()
            .ok_or_else(|| format!("Folder '{}' not found", folder_id))?;

        let sc_path = shortcut::repair(app, &folder)?;
        let path_str = sc_path.to_string_lossy().to_string();

        self.mutate_config(app, |cfg| {
            if let Some(f) = cfg.folders.get_mut(&folder_id) {
                f.shortcut_path = Some(path_str.clone());
                f.shortcut_status = Some("ok".to_string());
            }
            Ok(path_str)
        })
    }

    /// Single reusable overlay window label.
    pub fn overlay_window_label(_folder_id: &str) -> String {
        OVERLAY_LABEL.to_string()
    }

    /// Fetch the single reusable overlay window, creating it lazily if missing.
    /// Setup creates it once on the main thread so the first click opens immediately
    /// without needing a second click or creating WebView2 on a worker thread.
    pub(crate) fn ensure_overlay_window(
        app: &AppHandle,
        label: &str,
    ) -> Result<tauri::WebviewWindow, String> {
        if let Some(w) = app.get_webview_window(label) {
            return Ok(w);
        }
        tauri::WebviewWindowBuilder::new(
            app,
            label,
            tauri::WebviewUrl::App("index.html?mode=overlay".into()),
        )
        .title("DeskFolder Overlay")
        .inner_size(360.0, 300.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .visible(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .build()
        .map_err(|e| format!("create overlay window failed: {}", e))
    }

    /// Deterministic atomic open folder sequence into the reusable overlay window.
    pub fn open_folder(
        &self,
        app: &AppHandle,
        folder_id: &str,
        override_cursor: Option<(i32, i32)>,
    ) -> Result<(), String> {
        let cfg = self.get_config();
        let folder = match cfg.folders.get(folder_id) {
            Some(f) => f.clone(),
            None => {
                eprintln!(
                    "[DeskFolder] Folder '{}' not found on open. Cleaning up orphaned shortcut.",
                    folder_id
                );
                let _ = shortcut::remove_by_id(app, folder_id);
                return Err(format!("Folder '{}' not found", folder_id));
            }
        };

        let (cx, cy) = match override_cursor {
            Some(pt) => pt,
            None => monitor::get_cursor_pos().unwrap_or((500, 500)),
        };
        let monitor_info = monitor::get_monitor_at_point(cx, cy)?;
        let layout = monitor::compute_layout(folder.apps.len());
        let bounds = monitor::calculate_clamped_bounds(cx, cy, layout, monitor_info);

        let label = OVERLAY_LABEL.to_string();
        let overlay = Self::ensure_overlay_window(app, &label)?;
        let _ = overlay.set_always_on_top(true);
        overlay
            .set_position(PhysicalPosition::new(bounds.x, bounds.y))
            .map_err(|e| format!("set_position failed: {}", e))?;
        overlay
            .set_size(PhysicalSize::new(bounds.width, bounds.height))
            .map_err(|e| format!("set_size failed: {}", e))?;

        let payload = OpenFolderPayload {
            folder,
            layout,
            window_label: label,
        };
        if let Ok(mut active) = self.active_overlay_view.lock() {
            *active = Some((folder_id.to_string(), false));
        }
        let _ = overlay.emit("open-overlay-folder", payload);

        overlay.show().map_err(|e| format!("show overlay failed: {}", e))?;
        overlay.set_focus().map_err(|e| format!("focus overlay failed: {}", e))?;

        Ok(())
    }

    /// Mark the reusable overlay WebView as ready and flush any pending open request.
    pub fn handle_overlay_ready(&self, app: &AppHandle, window_label: &str) {
        {
            let mut ready = self.ready_windows.lock().unwrap_or_else(|e| {
                eprintln!("[DeskFolder] ready_windows lock poisoned, recovering");
                e.into_inner()
            });
            ready.insert(window_label.to_string());
        }
        let pending = {
            let mut lock = self.pending_opens.lock().unwrap_or_else(|e| {
                eprintln!("[DeskFolder] pending_opens lock poisoned, recovering");
                e.into_inner()
            });
            lock.remove(window_label)
        };

        if let Some(p) = pending {
            let app_clone = app.clone();
            let state = app.state::<AppState>();
            if p.menu {
                let _ = state.open_desktop_context_menu(&app_clone, &p.folder_id, p.cursor);
            } else {
                let _ = state.open_folder(&app_clone, &p.folder_id, p.cursor);
            }
        }
    }

    /// Handle `--open-folder <id>` coming from a secondary CLI instance (`.lnk` execution).
    /// - Never teleports/repositions an already-visible popover for the same folder.
    /// - Ignores delayed subprocess launches within `CLI_OPEN_DEBOUNCE_WINDOW` (2.5s) of an open.
    /// - Prefers the desktop icon's cached screen anchor over the delayed mouse cursor so the
    ///   popover always opens at the shortcut icon even if the mouse moved while starting up.
    pub fn request_open_folder_from_cli(
        &self,
        app: &AppHandle,
        folder_id: String,
        fallback_cursor: Option<(i32, i32)>,
    ) {
        let now = Instant::now();
        let recently_opened = self
            .last_folder_open_times
            .lock()
            .ok()
            .and_then(|m| m.get(&folder_id).copied())
            .map(|prev| should_debounce_open(Some(prev), now, CLI_OPEN_DEBOUNCE_WINDOW))
            .unwrap_or(false);

        let already_showing_same = {
            let is_active = self
                .active_overlay_view
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .map(|(fid, menu)| fid == folder_id && !menu)
                .unwrap_or(false);
            let is_vis = app
                .get_webview_window(OVERLAY_LABEL)
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false);
            is_active && is_vis
        };

        if recently_opened || already_showing_same {
            if let Some(w) = app.get_webview_window(OVERLAY_LABEL) {
                if w.is_visible().unwrap_or(false) {
                    let _ = w.set_focus();
                }
            }
            return;
        }

        let anchor = crate::hook::get_cached_icon_anchor(&folder_id).or(fallback_cursor);
        self.request_open_folder(app, folder_id, anchor);
    }

    /// Queue or immediately execute an open folder request (debounced against
    /// duplicate hook + shortcut launches).
    pub fn request_open_folder(
        &self,
        app: &AppHandle,
        folder_id: String,
        cursor: Option<(i32, i32)>,
    ) {
        if !self.check_and_record_open(&folder_id, false) {
            return;
        }
        let initial_cursor = cursor.or_else(|| monitor::get_cursor_pos().ok());
        let label = OVERLAY_LABEL.to_string();
        let ready = self
            .ready_windows
            .lock()
            .map(|r| r.contains(&label))
            .unwrap_or(false);
        if ready {
            let _ = self.open_folder(app, &folder_id, initial_cursor);
        } else {
            let _ = Self::ensure_overlay_window(app, &label);
            let mut lock = self.pending_opens.lock().unwrap_or_else(|e| {
                eprintln!("[DeskFolder] pending_opens lock poisoned, recovering");
                e.into_inner()
            });
            lock.insert(
                label,
                PendingOpen {
                    folder_id,
                    cursor: initial_cursor,
                    menu: false,
                },
            );
        }
    }

    /// Open desktop right-click context menu into the reusable overlay window (debounced).
    pub fn request_context_menu(&self, app: &AppHandle, folder_id: &str, cursor: (i32, i32)) {
        if !self.check_and_record_open(folder_id, true) {
            return;
        }
        let label = OVERLAY_LABEL.to_string();
        let ready = self
            .ready_windows
            .lock()
            .map(|r| r.contains(&label))
            .unwrap_or(false);
        if ready {
            let _ = self.open_desktop_context_menu(app, folder_id, Some(cursor));
        } else {
            let _ = Self::ensure_overlay_window(app, &label);
            let mut lock = self.pending_opens.lock().unwrap_or_else(|e| {
                eprintln!("[DeskFolder] pending_opens lock poisoned, recovering");
                e.into_inner()
            });
            lock.insert(
                label,
                PendingOpen {
                    folder_id: folder_id.to_string(),
                    cursor: Some(cursor),
                    menu: true,
                },
            );
        }
    }

    /// Open desktop right-click context menu positioned at cursor.
    pub fn open_desktop_context_menu(
        &self,
        app: &AppHandle,
        folder_id: &str,
        cursor: Option<(i32, i32)>,
    ) -> Result<(), String> {
        let (cx, cy) = match cursor {
            Some(pt) => pt,
            None => monitor::get_cursor_pos().unwrap_or((500, 500)),
        };
        let cfg = self.get_config();
        let folder = match cfg.folders.get(folder_id) {
            Some(f) => f.clone(),
            None => return Err(format!("Folder '{}' not found", folder_id)),
        };

        let monitor_info = monitor::get_monitor_at_point(cx, cy)?;
        let scale = monitor_info.dpi_scale;
        let menu_w = (230.0 * scale) as u32;
        let menu_h = (260.0 * scale) as u32;

        let mut x = cx;
        let mut y = cy;
        let max_x = monitor_info.work_area.right - menu_w as i32;
        let max_y = monitor_info.work_area.bottom - menu_h as i32;
        if x > max_x {
            x = cx - menu_w as i32;
        }
        if y > max_y {
            y = cy - menu_h as i32;
        }
        if x < monitor_info.work_area.left {
            x = monitor_info.work_area.left;
        }
        if y < monitor_info.work_area.top {
            y = monitor_info.work_area.top;
        }

        let label = OVERLAY_LABEL.to_string();
        let overlay = Self::ensure_overlay_window(app, &label)?;
        let _ = overlay.set_always_on_top(true);
        overlay
            .set_position(PhysicalPosition::new(x, y))
            .map_err(|e| format!("set_position failed: {}", e))?;
        overlay
            .set_size(PhysicalSize::new(menu_w, menu_h))
            .map_err(|e| format!("set_size failed: {}", e))?;

        if let Ok(mut active) = self.active_overlay_view.lock() {
            *active = Some((folder_id.to_string(), true));
        }
        let _ = overlay.emit(
            "open-desktop-context-menu",
            OpenMenuPayload {
                folder,
                window_label: label,
            },
        );
        overlay.show().map_err(|e| format!("show overlay failed: {}", e))?;
        overlay.set_focus().map_err(|e| format!("focus overlay failed: {}", e))?;
        Ok(())
    }
}

pub fn chrono_timestamp() -> String {
    chrono::Utc::now().to_rfc3339()
}
