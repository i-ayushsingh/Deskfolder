// ============================================================
// DeskFolder — System Tray Setup
// ============================================================

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, OnceLock,
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

const TRAY_ID: &str = "main-tray";
const TOOLTIP_ACTIVE: &str = "DeskFolder — click to open dashboard";
const TOOLTIP_PAUSED: &str = "DeskFolder — desktop hook paused";

static TRAY_ACTIVE: AtomicBool = AtomicBool::new(false);
static PAUSE_ITEM: OnceLock<Mutex<Option<CheckMenuItem<tauri::Wry>>>> = OnceLock::new();

fn pause_item_slot() -> &'static Mutex<Option<CheckMenuItem<tauri::Wry>>> {
    PAUSE_ITEM.get_or_init(|| Mutex::new(None))
}

/// Whether the system tray icon is currently visible.
pub fn is_tray_active() -> bool {
    TRAY_ACTIVE.load(Ordering::SeqCst)
}

/// Remove the system tray icon cleanly without stopping the background runtime.
pub fn remove_tray(app: &AppHandle) {
    TRAY_ACTIVE.store(false, Ordering::SeqCst);
    if let Ok(mut slot) = pause_item_slot().lock() {
        *slot = None;
    }
    let _ = app.remove_tray_by_id(TRAY_ID);
}

/// Synchronize the desktop hook paused flag, tray check item, and tray tooltip.
pub fn set_hook_paused_synced(app: &AppHandle, paused: bool) {
    crate::hook::set_hook_paused(paused);
    if let Ok(slot) = pause_item_slot().lock() {
        if let Some(item) = slot.as_ref() {
            let _ = item.set_checked(paused);
        }
    }
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(if paused {
            TOOLTIP_PAUSED
        } else {
            TOOLTIP_ACTIVE
        }));
    }
}

/// Idempotently create or keep the single DeskFolder system tray icon.
/// Never creates duplicate tray icons.
pub fn ensure_tray(app: &AppHandle) -> tauri::Result<()> {
    if app.tray_by_id(TRAY_ID).is_some() {
        TRAY_ACTIVE.store(true, Ordering::SeqCst);
        set_hook_paused_synced(app, crate::hook::is_hook_paused());
        return Ok(());
    }
    setup(app)
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    if app.tray_by_id(TRAY_ID).is_some() {
        TRAY_ACTIVE.store(true, Ordering::SeqCst);
        return Ok(());
    }

    let paused = crate::hook::is_hook_paused();
    let item_open = MenuItem::with_id(app, "open", "Open DeskFolder", true, None::<&str>)?;
    let item_pause = CheckMenuItem::with_id(
        app,
        "toggle-pause",
        "Pause desktop hook",
        true,
        paused,
        None::<&str>,
    )?;
    if let Ok(mut slot) = pause_item_slot().lock() {
        *slot = Some(item_pause.clone());
    }
    let sep = PredefinedMenuItem::separator(app)?;
    let item_close_tray = MenuItem::with_id(
        app,
        "close-tray",
        "Close tray (keep folders active)",
        true,
        None::<&str>,
    )?;
    let item_quit =
        MenuItem::with_id(app, "quit", "Quit DeskFolder completely", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[&item_open, &item_pause, &sep, &item_close_tray, &item_quit],
    )?;

    let icon = if let Some(i) = app.default_window_icon() {
        i.clone()
    } else {
        let png_bytes = include_bytes!("../icons/32x32.png");
        tauri::image::Image::from_bytes(png_bytes)
            .map_err(|e| tauri::Error::AssetNotFound(format!("Failed to load tray icon: {}", e)))?
    };

    let _tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(if paused { TOOLTIP_PAUSED } else { TOOLTIP_ACTIVE })
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => {
                if let Err(e) = crate::state::ensure_and_show_dashboard(app) {
                    eprintln!("[DeskFolder] tray open dashboard failed: {}", e);
                }
            }
            "toggle-pause" => {
                let next_paused = !crate::hook::is_hook_paused();
                set_hook_paused_synced(app, next_paused);
            }
            "close-tray" => {
                let state = app.state::<crate::state::AppState>();
                state.close_tray_keep_background(app);
            }
            "quit" => {
                crate::state::mark_app_quitting();
                crate::hook::shutdown_hook();
                remove_tray(app);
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
                if let Err(e) = crate::state::ensure_and_show_dashboard(app) {
                    eprintln!("[DeskFolder] tray click open dashboard failed: {}", e);
                }
            }
            _ => {}
        })
        .build(app)?;

    TRAY_ACTIVE.store(true, Ordering::SeqCst);
    Ok(())
}
