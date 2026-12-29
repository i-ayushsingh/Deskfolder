// ============================================================
// DeskFolder — Core Application Runtime
// ============================================================

pub mod commands;
pub mod config;
pub mod hook;
pub mod icons;
pub mod launcher;
pub mod models;
pub mod monitor;
pub mod shortcut;
pub mod state;
pub mod system;
pub mod tray;

#[cfg(test)]
mod tests;

use state::AppState;
use tauri::Manager;

pub fn parse_open_folder_arg(argv: &[String]) -> Option<String> {
    let mut iter = argv.iter();
    while let Some(a) = iter.next() {
        if a == "--open-folder" {
            if let Some(v) = iter.next() {
                return Some(v.trim_matches('"').to_string());
            }
        } else if let Some(v) = a.strip_prefix("--open-folder=") {
            return Some(v.trim_matches('"').to_string());
        }
    }
    None
}

pub fn has_dashboard_arg(argv: &[String]) -> bool {
    argv.iter().any(|a| a == "--dashboard" || a == "-d")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    eprintln!("[DeskFolder] Starting run()...");
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let cursor = crate::monitor::get_cursor_pos().ok();
            let state = app.state::<AppState>();
            if let Some(folder_id) = parse_open_folder_arg(&argv) {
                state.request_open_folder(app, folder_id, cursor);
            } else {
                // Default action for secondary instance without args: show dashboard
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_always_on_top(true);
                    let _ = win.set_focus();
                    let _ = win.set_always_on_top(false);
                }
            }
        }))
        .manage(AppState::new(crate::models::FoldersConfig::default()))
        .invoke_handler(tauri::generate_handler![
            commands::load_state,
            commands::create_folder,
            commands::rename_folder,
            commands::delete_folder,
            commands::save_folder,
            commands::add_app,
            commands::update_app,
            commands::remove_app,
            commands::reorder_apps,
            commands::open_folder,
            commands::close_overlay,
            commands::show_dashboard,
            commands::hide_dashboard,
            commands::minimize_dashboard,
            commands::toggle_maximize_dashboard,
            commands::validate_app,
            commands::refresh_health,
            commands::repair_shortcut,
            commands::launch_app,
            commands::extract_icon,
            commands::export_config,
            commands::import_config,
            commands::edit_folder_in_dashboard,
            commands::add_app_in_dashboard,
            commands::get_system_accent,
            commands::get_installed_apps,
            commands::reorder_folders,
            commands::reveal_in_explorer,
            commands::open_url,
            commands::overlay_ready,
            commands::quit_app,
        ])
        .setup(|app| {
            eprintln!("[DeskFolder] .setup() starting...");

            #[cfg(windows)]
            {
                use windows::core::HSTRING;
                use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
                unsafe {
                    let id = HSTRING::from("com.deskfolder.desktop");
                    let _ = SetCurrentProcessExplicitAppUserModelID(&id);
                }
            }

            // Hydrate state from disk with recovery.
            // No startup sweep here: self-reference protection lives at add-time
            // (see state.rs add_app guard). Deleting at startup risks clobbering
            // user data on transient exe-path resolution failures.
            let loaded_config = config::load(app.handle()).unwrap_or_default();

            let state = app.state::<AppState>();
            {
                let mut lock = state.config.write().unwrap_or_else(|e| {
                    eprintln!("[DeskFolder] config lock poisoned, recovering");
                    e.into_inner()
                });
                *lock = loaded_config.clone();
            }
            // No unconditional save: only persist when a mutation actually occurs.

            // Pre-create one overlay window per folder on the MAIN thread.
            // WebView2 creation must never run on an STA worker thread (it
            // hangs), so steady-state clicks reuse these instead of building
            // windows on the hook path. Failures are isolated per folder.
            {
                let folder_ids: Vec<String> =
                    loaded_config.folders.keys().cloned().collect();
                for fid in folder_ids {
                    let label = AppState::overlay_window_label(&fid);
                    if app.get_webview_window(&label).is_none() {
                        if let Err(e) = AppState::ensure_overlay_window(app.handle(), &label) {
                            eprintln!(
                                "[DeskFolder] Pre-create overlay window '{}' failed: {}",
                                label, e
                            );
                        }
                    }
                }
            }

            // Show main window FIRST (before tray/hook/scan) so UI always appears
            // even if later steps fail. Isolated: never abort setup.
            {
                let argv: Vec<String> = std::env::args().collect();
                let target_folder = parse_open_folder_arg(&argv);
                let startup_cursor = crate::monitor::get_cursor_pos().ok();
                eprintln!("[DeskFolder] argv: {:?}, target_folder: {:?}", argv, target_folder);

                if let Some(folder_id) = target_folder {
                    state.request_open_folder(app.handle(), folder_id, startup_cursor);
                } else if let Some(main_win) = app.get_webview_window("main") {
                    eprintln!("[DeskFolder] Showing and focusing main window...");
                    let _ = main_win.show();
                    let _ = main_win.unminimize();
                    let _ = main_win.set_always_on_top(true);
                    let _ = main_win.set_focus();
                    let _ = main_win.set_always_on_top(false);
                } else {
                    eprintln!("[DeskFolder] ERROR: 'main' webview window not found!");
                }
            }

            // Refresh icon cache directory for full 256x256 high-resolution rendering
            if let Ok(cache_dir) = icons::icon_cache_dir(app.handle()) {
                let _ = std::fs::remove_dir_all(&cache_dir);
                let _ = std::fs::create_dir_all(&cache_dir);
            }

            // Setup system tray (isolated: log and continue, never abort setup)
            eprintln!("[DeskFolder] Calling tray::setup...");
            if let Err(e) = tray::setup(app.handle()) {
                eprintln!("[DeskFolder] Tray setup error: {}", e);
            } else {
                eprintln!("[DeskFolder] Tray setup SUCCESSFUL");
            }

            // Initialize desktop right-click interceptor and single-click hook
            // (isolated: catch panics, log and continue, never abort setup)
            {
                let hook_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    hook::init_hook(app.handle());
                }));
                if let Err(_) = hook_res {
                    eprintln!("[DeskFolder] Hook init panicked, continuing without hook");
                }
            }

            // Background validation of apps and shortcuts + warm up installed apps cache
            // (isolated: thread failure must not affect setup)
            {
                let handle = app.handle().clone();
                let spawn_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    std::thread::spawn(move || {
                        let state = handle.state::<AppState>();
                        if let Err(e) = state.validate_all_apps(&handle) {
                            eprintln!("[DeskFolder] Background validate failed: {}", e);
                        }
                        // Pre-scan and cache installed apps with real icons in background
                        let _ = state.get_or_scan_installed_apps(&handle, false);
                    });
                }));
                if let Err(_) = spawn_res {
                    eprintln!("[DeskFolder] Failed to spawn background scan thread, continuing");
                }
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running DeskFolder");
}
