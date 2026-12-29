// ============================================================
// DeskFolder — System Tray Setup
// ============================================================

use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

const TOOLTIP_ACTIVE: &str = "DeskFolder — click to open dashboard";
const TOOLTIP_PAUSED: &str = "DeskFolder — desktop hook paused";

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let paused = crate::hook::is_hook_paused();
    let item_open = MenuItem::with_id(app, "open", "Manage folders (Dashboard)", true, None::<&str>)?;
    let item_pause = CheckMenuItem::with_id(
        app,
        "toggle-pause",
        "Pause desktop hook",
        true,
        paused,
        None::<&str>,
    )?;
    let sep = PredefinedMenuItem::separator(app)?;
    let item_quit = MenuItem::with_id(app, "quit", "Quit DeskFolder", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&item_open, &item_pause, &sep, &item_quit])?;

    let icon = if let Some(i) = app.default_window_icon() {
        i.clone()
    } else {
        let png_bytes = include_bytes!("../icons/32x32.png");
        tauri::image::Image::from_bytes(png_bytes)
            .map_err(|e| tauri::Error::AssetNotFound(format!("Failed to load tray icon: {}", e)))?
    };

    let pause_item_clone = item_pause.clone();
    let _tray = TrayIconBuilder::with_id("main-tray")
        .tooltip(if paused { TOOLTIP_PAUSED } else { TOOLTIP_ACTIVE })
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
            "toggle-pause" => {
                let next_paused = !crate::hook::is_hook_paused();
                crate::hook::set_hook_paused(next_paused);
                let _ = pause_item_clone.set_checked(next_paused);
                if let Some(tray) = app.tray_by_id("main-tray") {
                    let _ = tray.set_tooltip(Some(if next_paused {
                        TOOLTIP_PAUSED
                    } else {
                        TOOLTIP_ACTIVE
                    }));
                }
            }
            "quit" => {
                crate::hook::shutdown_hook();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
            _ => {}
        })
        .build(app)?;

    Ok(())
}
