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

pub fn has_background_arg(argv: &[String]) -> bool {
    argv.iter().any(|a| a == "--background")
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
                state.request_open_folder_from_cli(app, folder_id, cursor);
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
            commands::get_autostart,
            commands::set_autostart,
            commands::get_recovery_warning,
            commands::dismiss_recovery_warning,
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

            // Hydrate state from disk with recovery & corrupt-file preservation.
            let (loaded_config, recovery_warning) = match config::load_with_notice(app.handle()) {
                Ok(pair) => pair,
                Err(e) => {
                    eprintln!("[DeskFolder] config load failed: {}", e);
                    (
                        crate::models::FoldersConfig::default(),
                        Some(format!("Configuration could not be loaded: {}", e)),
                    )
                }
            };

            let has_recovery_warning = recovery_warning.is_some();
            let state = app.state::<AppState>();
            {
                let mut lock = state.config.write().unwrap_or_else(|e| {
                    eprintln!("[DeskFolder] config lock poisoned, recovering");
                    e.into_inner()
                });
                *lock = loaded_config.clone();
            }
            state.set_recovery_warning(recovery_warning);
            // Populate precomputed hook cache before installing hook.
            hook::update_hook_cache(&loaded_config);

            // Pre-create ONE reusable overlay window on the MAIN thread so the
            // very first click opens immediately without spawning WebView2 per group.
            if app.get_webview_window(state::OVERLAY_LABEL).is_none() {
                if let Err(e) =
                    AppState::ensure_overlay_window(app.handle(), state::OVERLAY_LABEL)
                {
                    eprintln!(
                        "[DeskFolder] Pre-create reusable overlay window '{}' failed: {}",
                        state::OVERLAY_LABEL,
                        e
                    );
                }
            }

            // Decide whether to show the dashboard window:
            // - Normal launch (no --open-folder and no --background): show dashboard immediately.
            // - --open-folder cold start (without --dashboard): keep dashboard hidden, open overlay.
            // - --background (autostart, without --dashboard): keep dashboard hidden in tray.
            // - Recovery warning present: always show dashboard so the user sees it.
            {
                let argv: Vec<String> = std::env::args().collect();
                let target_folder = parse_open_folder_arg(&argv);
                let show_dash_flag = has_dashboard_arg(&argv);
                let is_background = has_background_arg(&argv);
                let startup_cursor = crate::monitor::get_cursor_pos().ok();
                eprintln!(
                    "[DeskFolder] argv: {:?}, target_folder: {:?}, background: {}",
                    argv, target_folder, is_background
                );

                let should_show_main =
                    has_recovery_warning || show_dash_flag || (target_folder.is_none() && !is_background);

                if should_show_main {
                    if let Some(main_win) = app.get_webview_window("main") {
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

                if let Some(folder_id) = target_folder {
                    state.request_open_folder(app.handle(), folder_id, startup_cursor);
                }
            }

            // Do NOT wipe the icon cache at startup: desktop shortcuts point to
            // cached folder_*.ico files. Missing group icons are regenerated in
            // the background thread below.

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

            // Background: regenerate missing group icons, validate apps/shortcuts,
            // and warm up installed apps cache.
            {
                let handle = app.handle().clone();
                let spawn_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    std::thread::spawn(move || {
                        let state = handle.state::<AppState>();
                        let cfg = state.get_config();
                        icons::regenerate_missing_folder_icons(&handle, &cfg);
                        if let Err(e) = state.validate_all_apps(&handle) {
                            eprintln!("[DeskFolder] Background validate failed: {}", e);
                        }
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
