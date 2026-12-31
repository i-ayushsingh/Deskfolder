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

pub fn has_quit_arg(argv: &[String]) -> bool {
    argv.iter().any(|a| a == "--quit")
}

pub fn has_cleanup_uninstall_arg(argv: &[String]) -> bool {
    argv.iter().any(|a| a == "--cleanup-uninstall")
}

fn default_config_dir_for_cleanup() -> Option<std::path::PathBuf> {
    #[cfg(feature = "qa-isolation")]
    if let Ok(custom) = std::env::var("DESKFOLDER_QA_CONFIG_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(std::path::PathBuf::from(trimmed));
        }
    }
    let appdata = std::env::var("APPDATA").ok()?;
    Some(std::path::PathBuf::from(appdata).join("com.deskfolder.desktop"))
}

/// Optional explicit activation source CLI argument (`--source taskbar` / `--source=desktop`).
pub fn parse_activation_source_arg(argv: &[String]) -> Option<crate::monitor::ActivationSource> {
    let parse_val = |v: &str| match v.trim_matches('"').to_ascii_lowercase().as_str() {
        "taskbar" => Some(crate::monitor::ActivationSource::Taskbar),
        "desktop" => Some(crate::monitor::ActivationSource::Desktop),
        _ => None,
    };
    let mut iter = argv.iter();
    while let Some(a) = iter.next() {
        if a == "--source" {
            if let Some(v) = iter.next() {
                return parse_val(v);
            }
        } else if let Some(v) = a.strip_prefix("--source=") {
            return parse_val(v);
        }
    }
    None
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Capture launch arguments, cursor position, and taskbar/desktop hit-test
    // as early as possible (before Tauri/WebView2 initializes) so cold-start
    // activation always knows whether the shortcut came from the taskbar or desktop.
    let initial_argv: Vec<String> = std::env::args().collect();

    // Headless uninstall cleanup mode (runs synchronously from NSIS before app data
    // is deleted; never spawns WebView2, tray, or hooks).
    if has_cleanup_uninstall_arg(&initial_argv) {
        let remaining_tb = default_config_dir_for_cleanup()
            .map(|dir| crate::shortcut::cleanup_for_uninstall(&dir).remaining_taskbar_pinned)
            .unwrap_or(0);
        if remaining_tb > 0 {
            std::process::exit(42);
        }
        std::process::exit(0);
    }

    let early_cursor = crate::monitor::get_cursor_pos().ok();
    let early_taskbar_ctx = early_cursor
        .and_then(hook::taskbar_context_at_point)
        .or_else(hook::taskbar_context_from_foreground);
    let early_is_desktop = early_taskbar_ctx.is_none()
        && early_cursor.map(hook::is_desktop_at_point).unwrap_or(false);

    eprintln!("[DeskFolder] Starting run()...");
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let cursor = crate::monitor::get_cursor_pos().ok();
            let state = app.state::<AppState>();
            if has_quit_arg(&argv) {
                crate::state::mark_app_quitting();
                crate::hook::shutdown_hook();
                crate::tray::remove_tray(app);
                app.exit(0);
            } else if let Some(folder_id) = parse_open_folder_arg(&argv) {
                // Folder-specific activation: detect desktop vs taskbar source and
                // open ONLY the requested floating folder (never dashboard or hidden tray).
                let explicit_source = parse_activation_source_arg(&argv);
                let folder_name = state
                    .get_config()
                    .folders
                    .get(&folder_id)
                    .map(|f| f.name.clone());
                let activation = crate::state::resolve_cli_activation(
                    explicit_source,
                    cursor,
                    &folder_id,
                    folder_name.as_deref(),
                );
                state.request_open_folder_from_cli(app, folder_id, activation);
            } else if has_dashboard_arg(&argv) {
                let _ = crate::tray::ensure_tray(app);
                if let Err(e) = crate::state::ensure_and_show_dashboard(app) {
                    eprintln!("[DeskFolder] single-instance restore dashboard failed: {}", e);
                }
            } else {
                // Subsequent normal launch: restore/ensure system tray WITHOUT
                // automatically opening (or disrupting) the management window.
                if let Err(e) = crate::tray::ensure_tray(app) {
                    eprintln!("[DeskFolder] single-instance ensure tray failed: {}", e);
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
            commands::resize_overlay,
            commands::broadcast_preferences,
            commands::show_dashboard,
            commands::hide_dashboard,
            commands::minimize_dashboard,
            commands::toggle_maximize_dashboard,
            commands::is_dashboard_maximized,
            commands::get_hook_paused,
            commands::set_hook_paused,
            commands::resolve_target_name,
            commands::validate_app,
            commands::refresh_health,
            commands::repair_shortcut,
            commands::launch_app,
            commands::extract_icon,
            commands::export_config,
            commands::import_config,
            commands::edit_folder_in_dashboard,
            commands::add_app_in_dashboard,
            commands::take_pending_dashboard_nav,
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
            commands::open_config_dir,
            commands::export_raw_config,
            commands::reset_config_with_backup,
        ])
        .setup(move |app| {
            eprintln!("[DeskFolder] .setup() starting...");

            // If launched solely with `--quit` when no primary instance is running,
            // exit cleanly and immediately without spawning tray, hooks, or WebView2.
            if has_quit_arg(&initial_argv) {
                crate::state::mark_app_quitting();
                app.handle().exit(0);
                return Ok(());
            }

            #[cfg(feature = "qa-isolation")]
            {
                eprintln!("[DeskFolder QA MODE] Isolated QA build active!");
                if let Ok(d) = std::env::var("DESKFOLDER_QA_CONFIG_DIR") {
                    eprintln!("[DeskFolder QA MODE] DESKFOLDER_QA_CONFIG_DIR={}", d);
                }
                if let Ok(d) = std::env::var("DESKFOLDER_QA_DESKTOP_DIR") {
                    eprintln!("[DeskFolder QA MODE] DESKFOLDER_QA_DESKTOP_DIR={}", d);
                }
            }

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
            let (loaded_config, recovery_warning, config_existed) =
                match config::load_with_notice_and_existence(app.handle()) {
                    Ok(triple) => triple,
                    Err(e) => {
                        eprintln!("[DeskFolder] config load failed: {}", e);
                        (
                            crate::models::FoldersConfig::default(),
                            Some(format!("Configuration could not be loaded: {}", e)),
                            true,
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
            // Populate precomputed hook cache before priming icon rects / installing hook.
            hook::update_hook_cache(&loaded_config);

            let target_folder = parse_open_folder_arg(&initial_argv);
            let show_dash_flag = has_dashboard_arg(&initial_argv);
            let is_background = has_background_arg(&initial_argv);
            let is_folder_cold_start = target_folder.is_some();

            eprintln!(
                "[DeskFolder] argv: {:?}, target_folder: {:?}, background: {}, config_existed: {}",
                initial_argv, target_folder, is_background, config_existed
            );

            // Resolve cold-start activation source BEFORE launching desktop icon lookup
            // so taskbar cold starts skip desktop enumeration and anchor strictly to the taskbar.
            let cold_activation = target_folder.as_ref().map(|fid| {
                let explicit_source = parse_activation_source_arg(&initial_argv);
                let folder_name = loaded_config.folders.get(fid).map(|f| f.name.as_str());

                if explicit_source == Some(monitor::ActivationSource::Taskbar)
                    || (explicit_source.is_none() && early_taskbar_ctx.is_some())
                {
                    let mut tb = early_taskbar_ctx.or_else(hook::taskbar_context_from_foreground);
                    if let (Some(ref mut tb_ctx), Some(name)) = (&mut tb, folder_name) {
                        tb_ctx.button_rect =
                            hook::try_find_taskbar_button_rect(name, early_cursor);
                    }
                    let pt = tb
                        .and_then(|t| t.button_rect.map(|r| r.center()))
                        .or(early_cursor)
                        .or_else(|| tb.map(|t| t.taskbar_rect.center()))
                        .unwrap_or((500, 500));
                    crate::state::ActivationContext {
                        source: monitor::ActivationSource::Taskbar,
                        anchor_pt: pt,
                        anchor_rect: tb.and_then(|t| t.button_rect),
                        taskbar: tb,
                    }
                } else if explicit_source == Some(monitor::ActivationSource::Desktop)
                    || early_is_desktop
                {
                    crate::state::ActivationContext {
                        source: monitor::ActivationSource::Desktop,
                        anchor_pt: early_cursor.unwrap_or((500, 500)),
                        anchor_rect: None,
                        taskbar: None,
                    }
                } else {
                    crate::state::ActivationContext {
                        source: monitor::ActivationSource::Unknown,
                        anchor_pt: early_cursor.unwrap_or((500, 500)),
                        anchor_rect: None,
                        taskbar: None,
                    }
                }
            });

            // On cold-start folder activation, resolve the exact desktop shortcut icon
            // bounding rect in parallel ONLY for desktop-originated activations.
            if is_folder_cold_start {
                if cold_activation
                    .as_ref()
                    .map(|c| c.source == monitor::ActivationSource::Desktop)
                    .unwrap_or(false)
                {
                    hook::prime_desktop_icon_rects_async();
                }
                if app.get_webview_window(state::OVERLAY_LABEL).is_none() {
                    if let Err(e) =
                        AppState::ensure_overlay_window(app.handle(), state::OVERLAY_LABEL)
                    {
                        eprintln!(
                            "[DeskFolder] Create overlay window '{}' failed: {}",
                            state::OVERLAY_LABEL,
                            e
                        );
                    }
                }
            }

            // Initialize desktop right-click interceptor, single-click hook, and
            // event-driven foreground-window dismissal hook.
            {
                let hook_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    hook::init_hook(app.handle());
                }));
                if hook_res.is_err() {
                    eprintln!("[DeskFolder] Hook init panicked, continuing without hook");
                }
            }

            // Determine launch mode:
            // - Folder cold start (`--open-folder`): open ONLY the requested folder;
            //   no management window, no tray icon forced, no installed-apps scan.
            // - Background autostart (`--background`): show tray icon, zero WebView2 windows.
            // - First-ever normal launch: enable Start with Windows by default, persist
            //   onboarding/autostart markers, show tray icon, and open management window.
            // - Subsequent normal launch / upgrade: show tray icon, no management window.
            // - Explicit `--dashboard` or recovery warning: show tray icon + management window.
            if let (Some(folder_id), Some(activation)) = (target_folder, cold_activation) {
                state.request_open_folder_with_context(app.handle(), folder_id, activation);
            } else {
                // Start system tray (isolated: log and continue, never abort setup)
                eprintln!("[DeskFolder] Calling tray::setup...");
                if let Err(e) = tray::setup(app.handle()) {
                    eprintln!("[DeskFolder] Tray setup error: {}", e);
                } else {
                    eprintln!("[DeskFolder] Tray setup SUCCESSFUL");
                }

                let is_first_normal_launch = !is_background
                    && crate::state::should_show_dashboard_on_normal_launch(
                        &loaded_config,
                        config_existed,
                    );

                if is_first_normal_launch {
                    // Fresh installation: register Start with Windows by default (no-op in QA mode)
                    // and persist both onboarding completion and autostart policy.
                    let autostart_ok = crate::system::set_autostart_enabled(true).is_ok();
                    let _ = state.mutate_config(app.handle(), |cfg| {
                        cfg.onboarding_completed = Some(true);
                        cfg.autostart_configured = Some(true);
                        cfg.autostart_enabled = Some(autostart_ok);
                        Ok(())
                    });
                } else if config_existed
                    && (loaded_config.onboarding_completed.is_none()
                        || loaded_config.autostart_configured.is_none())
                {
                    // Existing installation upgrade: never restart onboarding or override
                    // an existing user's Windows startup preference.
                    let current_reg = crate::system::get_autostart_enabled();
                    let _ = state.mutate_config(app.handle(), |cfg| {
                        if cfg.onboarding_completed.is_none() {
                            cfg.onboarding_completed = Some(true);
                        }
                        if cfg.autostart_configured.is_none() {
                            cfg.autostart_configured = Some(true);
                            cfg.autostart_enabled = Some(current_reg);
                        }
                        Ok(())
                    });
                }

                let should_show_main = has_recovery_warning || show_dash_flag || is_first_normal_launch;
                if should_show_main {
                    eprintln!("[DeskFolder] Showing and focusing main window...");
                    if let Err(e) = crate::state::ensure_and_show_dashboard(app.handle()) {
                        eprintln!("[DeskFolder] ERROR: failed to show main window: {}", e);
                    }
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == state::MAIN_WINDOW_LABEL {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    if !state::is_app_quitting() {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building DeskFolder");

    app.run(|_app_handle, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = event {
            if !state::is_app_quitting() {
                api.prevent_exit();
            }
        }
    });
}
