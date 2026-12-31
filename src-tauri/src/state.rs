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
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Condvar, Mutex, RwLock,
};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize};
use uuid::Uuid;

/// Main management window label.
pub const MAIN_WINDOW_LABEL: &str = "main";

/// Single reusable overlay window label (replaces one WebView2 window per folder).
pub const OVERLAY_LABEL: &str = "overlay";

/// Set to `true` only when the user explicitly chooses Quit so the main window
/// close-request interceptor allows the process to exit instead of hiding to tray.
static APP_QUITTING: AtomicBool = AtomicBool::new(false);

pub fn mark_app_quitting() {
    APP_QUITTING.store(true, Ordering::SeqCst);
}

pub fn is_app_quitting() -> bool {
    APP_QUITTING.load(Ordering::SeqCst)
}

/// Pending navigation request delivered reliably to the management window even
/// if it was hidden, minimized, destroyed/recreated, or still initializing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingDashboardNav {
    /// `"edit"` or `"add_app"`
    pub kind: String,
    pub folder_id: String,
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn AttachThreadInput(id_attach: u32, id_attach_to: u32, f_attach: i32) -> i32;
    fn BringWindowToTop(hwnd: isize) -> i32;
    fn SetForegroundWindow(hwnd: isize) -> i32;
    fn IsHungAppWindow(hwnd: isize) -> i32;
}

/// Restore and bring a Win32 window to the foreground reliably from any entry point
/// (tray icon, tray menu, single-instance activation, or floating folder menu).
/// Never leaves `WS_EX_TOPMOST` set and never attaches to a hung window's input queue.
#[cfg(windows)]
pub fn force_window_foreground(hwnd_raw: isize, restore_if_minimized: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic,
        SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        SetWindowPos, ShowWindow,
    };

    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    unsafe {
        if restore_if_minimized && IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }

        // Briefly raise to TOPMOST so Windows brings the surface in front cleanly.
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );

        // Fast path: try direct SetForegroundWindow first (avoids AttachThreadInput entirely).
        if SetForegroundWindow(hwnd_raw) == 0 {
            let fg = GetForegroundWindow();
            let fg_raw = fg.0 as isize;
            if fg_raw != 0 && IsHungAppWindow(fg_raw) == 0 {
                let fg_tid = GetWindowThreadProcessId(fg, None);
                let cur_tid = GetCurrentThreadId();
                let attached = fg_tid != 0
                    && fg_tid != cur_tid
                    && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
                let _ = BringWindowToTop(hwnd_raw);
                let _ = SetForegroundWindow(hwnd_raw);
                if attached {
                    let _ = AttachThreadInput(cur_tid, fg_tid, 0);
                }
            }
        }

        // Always demote back to NOTOPMOST so the window never gets stuck above unrelated apps.
        let _ = SetWindowPos(
            hwnd,
            HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Pure helper: decide whether a normal launch (no `--open-folder`, no `--background`,
/// no `--dashboard`, no recovery warning) should open the management window.
/// Only the genuine first-ever normal launch opens it; upgrades from existing
/// configs and users who deleted all their folders do NOT re-enter onboarding.
pub fn should_show_dashboard_on_normal_launch(
    cfg: &FoldersConfig,
    config_existed_on_disk: bool,
) -> bool {
    if cfg.onboarding_completed == Some(true) {
        return false;
    }
    !config_existed_on_disk
}

/// Shared management-window restoration helper used by the system tray, single-instance
/// activation, `show_dashboard`, `edit_folder_in_dashboard`, and `add_app_in_dashboard`.
/// Recreates the `"main"` window safely if it was genuinely destroyed.
pub fn ensure_and_show_dashboard(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    let win = if let Some(existing) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        existing
    } else {
        #[cfg(feature = "qa-isolation")]
        let title = "DeskFolder [QA]";
        #[cfg(not(feature = "qa-isolation"))]
        let title = "DeskFolder";

        tauri::WebviewWindowBuilder::new(
            app,
            MAIN_WINDOW_LABEL,
            tauri::WebviewUrl::App("index.html?mode=dashboard".into()),
        )
        .title(title)
        .inner_size(540.0, 530.0)
        .min_inner_size(420.0, 460.0)
        .resizable(true)
        .decorations(false)
        .transparent(false)
        .shadow(true)
        .visible(false)
        .center()
        .build()
        .map_err(|e| format!("recreate dashboard window failed: {}", e))?
    };

    let _ = win.unminimize();
    let _ = win.show();
    #[cfg(windows)]
    if let Ok(hwnd) = win.hwnd() {
        force_window_foreground(hwnd.0 as isize, true);
    }
    let _ = win.set_always_on_top(false);
    let _ = win.set_focus();
    app.state::<AppState>().ensure_dashboard_warmup(app);
    Ok(win)
}

/// Raise, show, and focus the temporary overlay window without leaving `WS_EX_TOPMOST` set.
fn raise_and_focus_overlay(overlay: &tauri::WebviewWindow) -> Result<(), String> {
    #[cfg(windows)]
    if let Ok(hwnd) = overlay.hwnd() {
        force_window_foreground(hwnd.0 as isize, false);
        let _ = overlay.set_always_on_top(false);
        let _ = overlay.set_focus();
        return Ok(());
    }
    overlay
        .show()
        .map_err(|e| format!("show overlay failed: {}", e))?;
    let _ = overlay.set_always_on_top(false);
    overlay
        .set_focus()
        .map_err(|e| format!("focus overlay failed: {}", e))?;
    Ok(())
}

/// Explicitly strip `WS_EX_TOPMOST` and hide the overlay window on Windows.
fn hide_overlay_window_native(overlay: &tauri::WebviewWindow) -> Result<(), String> {
    let _ = overlay.set_always_on_top(false);
    #[cfg(windows)]
    if let Ok(hwnd) = overlay.hwnd() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };
        unsafe {
            let _ = SetWindowPos(
                HWND(hwnd.0),
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
    overlay
        .hide()
        .map_err(|e| format!("hide overlay failed: {}", e))
}

/// Window within which duplicate hook + shortcut launch events for the same
/// folder/action are ignored.
pub const OPEN_DEBOUNCE_WINDOW: Duration = Duration::from_millis(450);

/// Longer window within which a delayed `--open-folder` subprocess launch is
/// ignored while the folder is STILL visible OR immediately after close (swallows
/// slow duplicate Explorer `.lnk` subprocesses without blocking deliberate reopen).
pub const CLI_OPEN_DEBOUNCE_WINDOW: Duration = Duration::from_millis(2500);
pub const CLI_REOPEN_AFTER_CLOSE_WINDOW: Duration = Duration::from_millis(220);

/// Pure debounce helper (unit-testable).
pub(crate) fn should_debounce_open(last: Option<Instant>, now: Instant, window: Duration) -> bool {
    match last {
        Some(prev) => now.saturating_duration_since(prev) < window,
        None => false,
    }
}

/// Bounded idle reuse window for the hidden floating-folder WebView2 window.
/// Keeps rapid consecutive folder opens instant while releasing WebView2 memory
/// back to ~0 child processes during extended idle periods.
pub const OVERLAY_IDLE_RELEASE_DURATION: Duration = Duration::from_secs(45);

/// Single dormant condvar-parked reaper state (zero CPU while idle, no polling).
struct OverlayReaperState {
    target: Option<(u64, Instant)>,
    app: Option<AppHandle>,
}

static OVERLAY_REAPER: std::sync::OnceLock<(Mutex<OverlayReaperState>, Condvar)> =
    std::sync::OnceLock::new();

fn overlay_reaper() -> &'static (Mutex<OverlayReaperState>, Condvar) {
    OVERLAY_REAPER.get_or_init(|| {
        (
            Mutex::new(OverlayReaperState {
                target: None,
                app: None,
            }),
            Condvar::new(),
        )
    })
}

static OVERLAY_REAPER_STARTED: AtomicBool = AtomicBool::new(false);

fn ensure_overlay_reaper_started() {
    if OVERLAY_REAPER_STARTED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("deskfolder-overlay-reaper".into())
        .spawn(|| {
            let (lock, cv) = overlay_reaper();
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                let Some((seq, deadline)) = guard.target else {
                    guard = cv.wait(guard).unwrap_or_else(|e| e.into_inner());
                    continue;
                };
                let now = Instant::now();
                if now < deadline {
                    let wait_for = deadline.saturating_duration_since(now);
                    let (g, _) = cv
                        .wait_timeout(guard, wait_for)
                        .unwrap_or_else(|e| e.into_inner());
                    guard = g;
                    continue;
                }
                guard.target = None;
                let maybe_app = guard.app.clone();
                drop(guard);
                if let Some(app) = maybe_app {
                    let app_clone = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        let state = app_clone.state::<AppState>();
                        state.release_overlay_if_idle(&app_clone, seq);
                    });
                }
                guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            }
        });
}

fn schedule_overlay_idle_release(app: &AppHandle, closed_seq: u64) {
    ensure_overlay_reaper_started();
    let (lock, cv) = overlay_reaper();
    if let Ok(mut guard) = lock.lock() {
        guard.app = Some(app.clone());
        guard.target = Some((closed_seq, Instant::now() + OVERLAY_IDLE_RELEASE_DURATION));
        cv.notify_one();
    }
}

fn cancel_overlay_idle_release() {
    if let Some((lock, cv)) = OVERLAY_REAPER.get() {
        if let Ok(mut guard) = lock.lock() {
            guard.target = None;
            cv.notify_one();
        }
    }
}

/// Pure helper determining whether a close request for `request_seq` should
/// execute given the authoritative `current_seq` (prevents stale exit-animation
/// callbacks from hiding or stripping topmost from a newly opened session).
pub(crate) fn should_apply_close_for_seq(current_seq: u64, request_seq: Option<u64>) -> bool {
    match request_seq {
        Some(seq) => seq == current_seq,
        None => true,
    }
}

/// Pure helper determining whether a resize request should apply to the active session.
pub(crate) fn should_apply_resize_for_session(
    current_seq: u64,
    active_folder_id: Option<&str>,
    request_seq: Option<u64>,
    request_folder_id: &str,
) -> bool {
    if let Some(seq) = request_seq {
        if seq != current_seq {
            return false;
        }
    }
    active_folder_id == Some(request_folder_id)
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

/// Full activation context preserved across WebView2 boot and dynamic resizes.
#[derive(Debug, Clone)]
pub struct ActivationContext {
    pub source: monitor::ActivationSource,
    pub anchor_pt: (i32, i32),
    pub anchor_rect: Option<monitor::Rect>,
    pub taskbar: Option<monitor::TaskbarContext>,
}

/// Resolve activation source & anchor for a CLI `--open-folder` invocation
/// (single-instance forwarding). Never assumes every invocation is from the desktop.
pub fn resolve_cli_activation(
    explicit_source: Option<monitor::ActivationSource>,
    fallback_cursor: Option<(i32, i32)>,
    folder_id: &str,
    folder_name: Option<&str>,
) -> ActivationContext {
    // 1. Explicit `--source taskbar` or recent real taskbar click snapshot.
    let recent_tb = crate::hook::take_recent_taskbar_click(2500);
    if explicit_source == Some(monitor::ActivationSource::Taskbar) {
        if let Some(snap) = recent_tb {
            let mut tb = snap.context;
            if let Some(name) = folder_name {
                tb.button_rect = crate::hook::try_find_taskbar_button_rect(name, Some(snap.pt));
            }
            return ActivationContext {
                source: monitor::ActivationSource::Taskbar,
                anchor_pt: snap.pt,
                anchor_rect: tb.button_rect,
                taskbar: Some(tb),
            };
        }
        if let Some(pt) = fallback_cursor {
            if let Some(mut tb) = crate::hook::taskbar_context_at_point(pt) {
                if let Some(name) = folder_name {
                    tb.button_rect = crate::hook::try_find_taskbar_button_rect(name, Some(pt));
                }
                return ActivationContext {
                    source: monitor::ActivationSource::Taskbar,
                    anchor_pt: pt,
                    anchor_rect: tb.button_rect,
                    taskbar: Some(tb),
                };
            }
        }
        if let Some(mut tb) = crate::hook::taskbar_context_from_foreground() {
            if let Some(name) = folder_name {
                tb.button_rect = crate::hook::try_find_taskbar_button_rect(name, fallback_cursor);
            }
            let pt = tb
                .button_rect
                .map(|r| r.center())
                .or(fallback_cursor)
                .unwrap_or_else(|| tb.taskbar_rect.center());
            return ActivationContext {
                source: monitor::ActivationSource::Taskbar,
                anchor_pt: pt,
                anchor_rect: tb.button_rect,
                taskbar: Some(tb),
            };
        }
    }

    // 2. Implicit taskbar detection via hook snapshot (handles existing pinned
    //    shortcuts that carry no `--source` flag, even if mouse moved slightly).
    if explicit_source.is_none() {
        if let Some(snap) = recent_tb {
            let mut tb = snap.context;
            if let Some(name) = folder_name {
                tb.button_rect = crate::hook::try_find_taskbar_button_rect(name, Some(snap.pt));
            }
            return ActivationContext {
                source: monitor::ActivationSource::Taskbar,
                anchor_pt: snap.pt,
                anchor_rect: tb.button_rect,
                taskbar: Some(tb),
            };
        }
        if let Some(pt) = fallback_cursor {
            if let Some(mut tb) = crate::hook::taskbar_context_at_point(pt) {
                if let Some(name) = folder_name {
                    tb.button_rect = crate::hook::try_find_taskbar_button_rect(name, Some(pt));
                }
                return ActivationContext {
                    source: monitor::ActivationSource::Taskbar,
                    anchor_pt: pt,
                    anchor_rect: tb.button_rect,
                    taskbar: Some(tb),
                };
            }
        }
        if let Some(mut tb) = crate::hook::taskbar_context_from_foreground() {
            if let Some(name) = folder_name {
                tb.button_rect = crate::hook::try_find_taskbar_button_rect(name, fallback_cursor);
            }
            let pt = tb
                .button_rect
                .map(|r| r.center())
                .unwrap_or_else(|| tb.taskbar_rect.center());
            return ActivationContext {
                source: monitor::ActivationSource::Taskbar,
                anchor_pt: pt,
                anchor_rect: tb.button_rect,
                taskbar: Some(tb),
            };
        }
    }

    // 3. Confirmed desktop activation (explicit `--source desktop` or cursor over desktop icon list).
    if explicit_source == Some(monitor::ActivationSource::Desktop)
        || fallback_cursor
            .map(crate::hook::is_desktop_at_point)
            .unwrap_or(false)
    {
        let rect = crate::hook::get_cached_icon_rect(folder_id);
        let anchor_pt = rect
            .map(|r| r.center())
            .or(fallback_cursor)
            .unwrap_or((500, 500));
        return ActivationContext {
            source: monitor::ActivationSource::Desktop,
            anchor_pt,
            anchor_rect: rect,
            taskbar: None,
        };
    }

    // 4. Unknown origin: clamp safely around captured point — NEVER jump to a desktop icon rect.
    ActivationContext {
        source: monitor::ActivationSource::Unknown,
        anchor_pt: fallback_cursor.unwrap_or((500, 500)),
        anchor_rect: None,
        taskbar: None,
    }
}

/// A folder-open request waiting for the reusable overlay WebView to boot
/// and call `overlay_ready`.
#[derive(Debug, Clone)]
pub(crate) struct PendingOpen {
    folder_id: String,
    cursor: Option<(i32, i32)>,
    anchor_rect: Option<monitor::Rect>,
    source: monitor::ActivationSource,
    taskbar: Option<monitor::TaskbarContext>,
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
    /// Tracks when the overlay was last deliberately closed so rapid CLI reopen-after-close
    /// works cleanly instead of hitting the full 2.5s duplicate-subprocess window.
    last_close_time: Arc<Mutex<Option<(String, Instant)>>>,
    /// Tracks when a taskbar click dismissed an open taskbar folder so the
    /// subsequent `.lnk` subprocess launch from that same click toggles closed
    /// cleanly instead of immediately reopening.
    last_taskbar_dismiss: Arc<Mutex<Option<(String, Instant)>>>,
    /// Currently displayed `(folder_id, is_menu)` while the overlay window is open.
    active_overlay_view: Arc<Mutex<Option<(String, bool)>>>,
    /// Full anchor context for the currently open folder so dynamic Search/Edit
    /// resizes stay anchored cleanly (desktop icon vs taskbar flyout).
    active_anchor: Arc<Mutex<Option<(String, ActivationContext)>>>,
    /// Serializes overlay open/resize/close validation + native Win32 window ops
    /// so stale close callbacks can never interleave with a new show/set_always_on_top.
    pub overlay_op_mutex: Mutex<()>,
    /// Monotonic counter incremented on every deliberate open request.
    open_seq: AtomicU64,
    /// Optional recovery warning shown in the Dashboard if config/backup was corrupt.
    recovery_warning: Arc<Mutex<Option<String>>>,
    /// Atomic pending navigation request for the management window (edit / add_app).
    pending_dashboard_nav: Arc<Mutex<Option<PendingDashboardNav>>>,
    /// Ensures expensive management warmup (icon regen, validation, app scan)
    /// runs lazily only once when the management window is opened — never during
    /// cold-start folder activation or background sign-in startup.
    dashboard_warmup_started: AtomicBool,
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
            last_close_time: Arc::new(Mutex::new(None)),
            last_taskbar_dismiss: Arc::new(Mutex::new(None)),
            active_overlay_view: Arc::new(Mutex::new(None)),
            active_anchor: Arc::new(Mutex::new(None)),
            overlay_op_mutex: Mutex::new(()),
            open_seq: AtomicU64::new(0),
            recovery_warning: Arc::new(Mutex::new(None)),
            pending_dashboard_nav: Arc::new(Mutex::new(None)),
            dashboard_warmup_started: AtomicBool::new(false),
        }
    }

    /// Lazily trigger background icon regeneration, health validation, and
    /// installed-apps discovery the first time the management window opens.
    pub fn ensure_dashboard_warmup(&self, app: &AppHandle) {
        if self
            .dashboard_warmup_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let handle = app.clone();
        let _ = std::thread::Builder::new()
            .name("deskfolder-dashboard-warmup".into())
            .spawn(move || {
                let state = handle.state::<AppState>();
                let cfg = state.get_config();
                crate::icons::regenerate_missing_folder_icons(&handle, &cfg);
                if let Err(e) = state.validate_all_apps(&handle) {
                    eprintln!("[DeskFolder] Background validate failed: {}", e);
                }
                let _ = state.get_or_scan_installed_apps(&handle, false);
            });
    }

    /// Close tray mode: dismiss any open floating folder, destroy both WebView2
    /// windows to release idle frontend memory, and remove the system tray icon
    /// while keeping the lightweight Rust background runtime & hooks alive.
    pub fn close_tray_keep_background(&self, app: &AppHandle) {
        cancel_overlay_idle_release();
        self.dismiss_overlay_for_navigation(app);

        if let Some(main_win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
            let _ = main_win.destroy();
        }
        if let Some(overlay_win) = app.get_webview_window(OVERLAY_LABEL) {
            let _ = overlay_win.destroy();
        }
        if let Ok(mut ready) = self.ready_windows.lock() {
            ready.clear();
        }
        if let Ok(mut pending) = self.pending_opens.lock() {
            pending.clear();
        }
        self.clear_open_debounce();
        crate::tray::remove_tray(app);
    }

    pub fn set_pending_dashboard_nav(&self, kind: &str, folder_id: String) {
        if let Ok(mut guard) = self.pending_dashboard_nav.lock() {
            *guard = Some(PendingDashboardNav {
                kind: kind.to_string(),
                folder_id,
            });
        }
    }

    pub fn take_pending_dashboard_nav(&self) -> Option<PendingDashboardNav> {
        self.pending_dashboard_nav
            .lock()
            .ok()
            .and_then(|mut guard| guard.take())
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

    /// Current monotonic overlay session sequence number.
    pub fn current_open_seq(&self) -> u64 {
        self.open_seq.load(Ordering::SeqCst)
    }

    /// Generation-aware close check: returns true if this close belongs to the
    /// active session (or has no seq). When accepted, clears active view & debounce.
    pub fn try_close_session(&self, request_seq: Option<u64>) -> bool {
        let cur = self.current_open_seq();
        if !should_apply_close_for_seq(cur, request_seq) {
            return false;
        }
        let closed_fid = self
            .active_overlay_view
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|(fid, _)| fid.clone()));
        if let Some(fid) = closed_fid {
            if let Ok(mut lc) = self.last_close_time.lock() {
                *lc = Some((fid, Instant::now()));
            }
        }
        self.clear_open_debounce();
        true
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
        if let Ok(mut anchor) = self.active_anchor.lock() {
            *anchor = None;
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
    pub fn save_folder(&self, app: &AppHandle, mut folder: Folder) -> Result<Folder, String> {
        if folder.id.trim().is_empty() || folder.id.contains('\0') || folder.id.len() > 128 {
            return Err("Invalid folder ID.".to_string());
        }
        if folder.apps.len() > config::MAX_APPS {
            return Err(format!("Folder exceeds maximum of {} applications.", config::MAX_APPS));
        }
        folder.name = folder.name.replace('\0', "").trim().chars().take(120).collect();
        if folder.name.is_empty() {
            return Err("Folder name cannot be empty.".to_string());
        }
        if let Some(cols) = folder.columns {
            folder.columns = Some(cols.clamp(3, 6));
        }
        if let Some(ref layout) = folder.layout {
            folder.layout = Some(
                match layout.trim().to_ascii_lowercase().as_str() {
                    "acrylic" => "Acrylic",
                    "solid" => "Solid",
                    "minimal" => "Minimal",
                    _ => "Default",
                }
                .to_string(),
            );
        }
        if let Some(ref sort_by) = folder.sort_by {
            folder.sort_by = Some(
                match sort_by.trim().to_ascii_lowercase().as_str() {
                    "mru" => "mru",
                    "alphabetical" => "alphabetical",
                    _ => "custom",
                }
                .to_string(),
            );
        }
        for a in folder.apps.iter_mut() {
            if a.icon.len() > config::MAX_ICON_DATA_URL_BYTES || a.icon.contains('\0') {
                return Err("Application icon payload is invalid or too large.".to_string());
            }
            if a.path.contains('\0') || a.name.contains('\0') {
                return Err("Application entry contains invalid NUL characters.".to_string());
            }
        }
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
            let is_new = !cfg.folders.contains_key(&id);
            cfg.folders.insert(id.clone(), folder.clone());
            if is_new {
                if let Some(order) = &mut cfg.folder_order {
                    if !order.contains(&id) {
                        order.push(id.clone());
                    }
                }
            }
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
                if !reordered.iter().any(|r| r.id == a.id) {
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
        .always_on_top(false)
        .skip_taskbar(true)
        .build()
        .map_err(|e| format!("create overlay window failed: {}", e))
    }

    /// Hide the overlay window, notify the foreground/outside-click tracker, and
    /// schedule bounded idle WebView2 release (45s).
    pub fn hide_overlay_native(&self, app: &AppHandle, overlay: &tauri::WebviewWindow, closed_seq: u64) -> Result<(), String> {
        crate::hook::notify_overlay_hidden(closed_seq);
        let res = hide_overlay_window_native(overlay);
        schedule_overlay_idle_release(app, closed_seq);
        res
    }

    /// Destroy the hidden overlay WebView2 window when its bounded idle reuse
    /// window expires with no newer open request.
    pub fn release_overlay_if_idle(&self, app: &AppHandle, expected_seq: u64) {
        let _op_guard = self
            .overlay_op_mutex
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.current_open_seq() != expected_seq {
            return;
        }
        let is_active = self
            .active_overlay_view
            .lock()
            .ok()
            .map(|g| g.is_some())
            .unwrap_or(false);
        if is_active {
            return;
        }
        if let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) {
            if overlay.is_visible().unwrap_or(false) {
                return;
            }
            let _ = overlay.destroy();
        }
        if let Ok(mut ready) = self.ready_windows.lock() {
            ready.remove(OVERLAY_LABEL);
        }
        if let Ok(mut pending) = self.pending_opens.lock() {
            pending.remove(OVERLAY_LABEL);
        }
    }

    /// Dismiss the currently active overlay if `request_seq` still matches the
    /// live session. Used by the native `EVENT_SYSTEM_FOREGROUND` hook and
    /// outside-click detector so floating folders never linger above other apps.
    pub fn dismiss_overlay_if_active(
        &self,
        app: &AppHandle,
        request_seq: u64,
        check_foreground: bool,
        clicked_taskbar: bool,
    ) {
        let _op_guard = self
            .overlay_op_mutex
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let cur_seq = self.current_open_seq();
        if request_seq != cur_seq {
            return;
        }
        let active_info = self
            .active_overlay_view
            .lock()
            .ok()
            .and_then(|g| g.clone());
        let Some((active_fid, is_menu)) = active_info else {
            crate::hook::notify_overlay_hidden(cur_seq);
            return;
        };
        let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) else {
            self.try_close_session(Some(cur_seq));
            crate::hook::notify_overlay_hidden(cur_seq);
            return;
        };

        #[cfg(windows)]
        if check_foreground {
            use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetForegroundWindow};
            if let Ok(ov_hwnd) = overlay.hwnd() {
                let fg = unsafe { GetForegroundWindow() };
                if !fg.0.is_null() {
                    let fg_root = unsafe { GetAncestor(fg, GA_ROOT) };
                    let root_hwnd = if fg_root.0.is_null() { fg } else { fg_root };
                    if root_hwnd.0 == ov_hwnd.0 {
                        return;
                    }
                }
            }
        }
        #[cfg(not(windows))]
        let _ = check_foreground;

        if clicked_taskbar && !is_menu {
            let was_taskbar = self
                .active_anchor
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|(_, ctx)| ctx.source == monitor::ActivationSource::Taskbar))
                .unwrap_or(false);
            if was_taskbar {
                if let Ok(mut td) = self.last_taskbar_dismiss.lock() {
                    *td = Some((active_fid, Instant::now()));
                }
            }
        }

        if self.try_close_session(Some(cur_seq)) {
            let _ = self.hide_overlay_native(app, &overlay, cur_seq);
            let _ = overlay.emit("overlay-force-dismiss", cur_seq);
        }
    }

    /// Immediately dismiss any visible overlay before restoring the management window.
    pub fn dismiss_overlay_for_navigation(&self, app: &AppHandle) {
        let cur_seq = self.current_open_seq();
        self.dismiss_overlay_if_active(app, cur_seq, false, false);
    }

    /// Deterministic atomic open folder sequence into the reusable overlay window.
    pub fn open_folder(
        &self,
        app: &AppHandle,
        folder_id: &str,
        override_cursor: Option<(i32, i32)>,
    ) -> Result<(), String> {
        let cached_rect = crate::hook::get_cached_icon_rect(folder_id);
        self.open_folder_with_rect(app, folder_id, override_cursor, cached_rect)
    }

    /// Deterministic atomic open folder sequence anchored to an optional desktop icon rect.
    pub fn open_folder_with_rect(
        &self,
        app: &AppHandle,
        folder_id: &str,
        override_cursor: Option<(i32, i32)>,
        anchor_rect: Option<monitor::Rect>,
    ) -> Result<(), String> {
        let anchor_pt = match override_cursor {
            Some(pt) => pt,
            None => anchor_rect
                .map(|r| r.center())
                .or_else(|| monitor::get_cursor_pos().ok())
                .unwrap_or((500, 500)),
        };
        let ctx = ActivationContext {
            source: monitor::ActivationSource::Desktop,
            anchor_pt,
            anchor_rect,
            taskbar: None,
        };
        self.open_folder_with_context(app, folder_id, ctx)
    }

    /// Deterministic atomic open folder sequence respecting activation origin
    /// (`Desktop`, `Taskbar`, or `Unknown`). Taskbar activations NEVER use
    /// cached desktop icon bounds.
    pub fn open_folder_with_context(
        &self,
        app: &AppHandle,
        folder_id: &str,
        ctx: ActivationContext,
    ) -> Result<(), String> {
        let cfg = self.get_config();
        let folder = match cfg.folders.get(folder_id) {
            Some(f) => f.clone(),
            None => {
                // SAFETY: never auto-delete shortcuts if config failed to load cleanly
                // and started empty with a recovery warning!
                if self.get_recovery_warning().is_none() {
                    eprintln!(
                        "[DeskFolder] Folder '{}' not found on open. Cleaning up orphaned shortcut.",
                        folder_id
                    );
                    let _ = shortcut::remove_by_id(app, folder_id);
                } else {
                    eprintln!(
                        "[DeskFolder] Folder '{}' not found during recovery mode; preserving shortcut.",
                        folder_id
                    );
                }
                return Err(format!("Folder '{}' not found", folder_id));
            }
        };

        let density = if ctx.source == monitor::ActivationSource::Taskbar {
            monitor::LayoutDensity::Compact
        } else {
            monitor::LayoutDensity::Default
        };

        let (layout, bounds) = match ctx.source {
            monitor::ActivationSource::Taskbar => {
                if let Some(tb) = ctx.taskbar {
                    monitor::compute_bounds_for_taskbar(ctx.anchor_pt, tb, &folder, false, false)?
                } else {
                    monitor::compute_bounds_for_point_only(ctx.anchor_pt, &folder, false, false)?
                }
            }
            monitor::ActivationSource::Desktop => {
                monitor::compute_bounds_for_anchor(
                    ctx.anchor_pt,
                    ctx.anchor_rect,
                    &folder,
                    false,
                    false,
                )?
            }
            monitor::ActivationSource::Unknown => {
                monitor::compute_bounds_for_point_only(ctx.anchor_pt, &folder, false, false)?
            }
        };

        let _op_guard = self
            .overlay_op_mutex
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cancel_overlay_idle_release();
        let label = OVERLAY_LABEL.to_string();
        let overlay = Self::ensure_overlay_window(app, &label)?;
        // Position and resize while hidden so the first visible frame lands at exact final geometry.
        overlay
            .set_position(PhysicalPosition::new(bounds.x, bounds.y))
            .map_err(|e| format!("set_position failed: {}", e))?;
        overlay
            .set_size(PhysicalSize::new(bounds.width, bounds.height))
            .map_err(|e| format!("set_size failed: {}", e))?;

        let open_seq = self.open_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let payload = OpenFolderPayload {
            folder,
            layout,
            window_label: label,
            open_seq,
            density: Some(density.as_str().to_string()),
        };
        if let Ok(mut active) = self.active_overlay_view.lock() {
            *active = Some((folder_id.to_string(), false));
        }
        if let Ok(mut anchor) = self.active_anchor.lock() {
            *anchor = Some((folder_id.to_string(), ctx));
        }
        let _ = overlay.emit("open-overlay-folder", payload);

        #[cfg(windows)]
        let ov_hwnd = overlay.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        #[cfg(not(windows))]
        let ov_hwnd: isize = 0;
        crate::hook::notify_overlay_shown(ov_hwnd, open_seq);

        raise_and_focus_overlay(&overlay)?;

        Ok(())
    }

    /// Re-compute and apply overlay window bounds when search or edit mode toggles
    /// while a folder is already open, staying strictly within the monitor work area
    /// and anchored to the original activation surface (desktop icon vs taskbar icon).
    /// Rejects stale requests belonging to a previous `open_seq` or different folder.
    pub fn resize_active_overlay(
        &self,
        app: &AppHandle,
        folder_id: &str,
        search_visible: bool,
        edit_mode: bool,
        request_seq: Option<u64>,
    ) -> Result<Option<monitor::LayoutDimensions>, String> {
        let _op_guard = self
            .overlay_op_mutex
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let cur_seq = self.current_open_seq();
        let active_fid = self
            .active_overlay_view
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|(fid, _)| fid.clone()));
        if !should_apply_resize_for_session(cur_seq, active_fid.as_deref(), request_seq, folder_id) {
            return Ok(None);
        }

        let cfg = self.get_config();
        let folder = cfg
            .folders
            .get(folder_id)
            .cloned()
            .ok_or_else(|| format!("Folder '{}' not found", folder_id))?;

        let ctx = self
            .active_anchor
            .lock()
            .ok()
            .and_then(|g| {
                g.as_ref()
                    .filter(|(fid, _)| fid == folder_id)
                    .map(|(_, c)| c.clone())
            })
            .unwrap_or_else(|| {
                let rect = crate::hook::get_cached_icon_rect(folder_id);
                let pt = rect
                    .map(|r| r.center())
                    .or_else(|| monitor::get_cursor_pos().ok())
                    .unwrap_or((500, 500));
                ActivationContext {
                    source: monitor::ActivationSource::Desktop,
                    anchor_pt: pt,
                    anchor_rect: rect,
                    taskbar: None,
                }
            });

        let (layout, bounds) = match ctx.source {
            monitor::ActivationSource::Taskbar => {
                if let Some(tb) = ctx.taskbar {
                    monitor::compute_bounds_for_taskbar(
                        ctx.anchor_pt,
                        tb,
                        &folder,
                        search_visible,
                        edit_mode,
                    )?
                } else {
                    monitor::compute_bounds_for_point_only(
                        ctx.anchor_pt,
                        &folder,
                        search_visible,
                        edit_mode,
                    )?
                }
            }
            monitor::ActivationSource::Desktop => monitor::compute_bounds_for_anchor(
                ctx.anchor_pt,
                ctx.anchor_rect,
                &folder,
                search_visible,
                edit_mode,
            )?,
            monitor::ActivationSource::Unknown => monitor::compute_bounds_for_point_only(
                ctx.anchor_pt,
                &folder,
                search_visible,
                edit_mode,
            )?,
        };

        if let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) {
            let _ = overlay.set_size(PhysicalSize::new(bounds.width, bounds.height));
            let _ = overlay.set_position(PhysicalPosition::new(bounds.x, bounds.y));
        }

        Ok(Some(layout))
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
            } else if p.source == monitor::ActivationSource::Desktop {
                // Re-check desktop hook cache ONLY for desktop-originated activations.
                let resolved_rect = p
                    .anchor_rect
                    .or_else(|| crate::hook::get_cached_icon_rect(&p.folder_id));
                let resolved_cursor = resolved_rect.map(|r| r.center()).or(p.cursor);
                let _ = state.open_folder_with_context(
                    &app_clone,
                    &p.folder_id,
                    ActivationContext {
                        source: monitor::ActivationSource::Desktop,
                        anchor_pt: resolved_cursor.unwrap_or((500, 500)),
                        anchor_rect: resolved_rect,
                        taskbar: None,
                    },
                );
            } else {
                // Taskbar / Unknown: NEVER read desktop icon rects!
                let ctx = ActivationContext {
                    source: p.source,
                    anchor_pt: p.cursor.unwrap_or((500, 500)),
                    anchor_rect: p.anchor_rect,
                    taskbar: p.taskbar,
                };
                let _ = state.open_folder_with_context(&app_clone, &p.folder_id, ctx);
            }
        }
    }

    /// Handle `--open-folder <id>` coming from a secondary CLI instance or cold start.
    /// - Taskbar activations toggle closed if the same pinned folder is already open
    ///   (or was just dismissed by the same taskbar click), never jump to desktop icons,
    ///   and replace the current folder cleanly when another pinned folder is clicked.
    /// - Desktop activations preserve the existing duplicate-subprocess debounce and
    ///   desktop icon anchoring.
    pub fn request_open_folder_from_cli(
        &self,
        app: &AppHandle,
        folder_id: String,
        activation: ActivationContext,
    ) {
        let now = Instant::now();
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

        if activation.source == monitor::ActivationSource::Taskbar {
            // 1. Same pinned folder clicked while open -> toggle closed!
            if already_showing_same {
                self.dismiss_overlay_for_navigation(app);
                return;
            }
            // 2. If the same click's WM_LBUTTONDOWN already dismissed this taskbar folder,
            //    swallow the delayed `.lnk` subprocess launch so it stays closed.
            let just_toggled_closed = self
                .last_taskbar_dismiss
                .lock()
                .ok()
                .map(|mut g| {
                    let matched = g
                        .as_ref()
                        .filter(|(fid, t)| {
                            fid == &folder_id
                                && now.saturating_duration_since(*t) < Duration::from_millis(1500)
                        })
                        .is_some();
                    if matched {
                        *g = None;
                    }
                    matched
                })
                .unwrap_or(false);
            if just_toggled_closed {
                return;
            }
            // Always allow opening a different pinned folder or reopening cleanly.
            self.request_open_folder_with_context(app, folder_id, activation);
            return;
        }

        // Desktop / Unknown CLI activation: preserve existing duplicate-subprocess protections.
        let recently_opened = self
            .last_folder_open_times
            .lock()
            .ok()
            .and_then(|m| m.get(&folder_id).copied())
            .map(|prev| should_debounce_open(Some(prev), now, CLI_OPEN_DEBOUNCE_WINDOW))
            .unwrap_or(false);
        let closed_very_recently = self
            .last_close_time
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .filter(|(fid, _)| fid == &folder_id)
            .map(|(_, t)| should_debounce_open(Some(t), now, CLI_REOPEN_AFTER_CLOSE_WINDOW))
            .unwrap_or(false);

        if already_showing_same || (recently_opened && closed_very_recently) {
            if already_showing_same {
                if let Some(w) = app.get_webview_window(OVERLAY_LABEL) {
                    let _ = w.set_focus();
                }
            }
            return;
        }

        self.request_open_folder_with_context(app, folder_id, activation);
    }

    /// Queue or immediately execute an open folder request (debounced against
    /// duplicate hook + shortcut launches).
    pub fn request_open_folder(
        &self,
        app: &AppHandle,
        folder_id: String,
        cursor: Option<(i32, i32)>,
    ) {
        let rect = crate::hook::get_cached_icon_rect(&folder_id);
        self.request_open_folder_with_rect(app, folder_id, cursor, rect);
    }

    /// Queue or immediately execute an open folder request with an explicit desktop icon rect.
    pub fn request_open_folder_with_rect(
        &self,
        app: &AppHandle,
        folder_id: String,
        cursor: Option<(i32, i32)>,
        anchor_rect: Option<monitor::Rect>,
    ) {
        let initial_cursor = cursor
            .or_else(|| anchor_rect.map(|r| r.center()))
            .or_else(|| monitor::get_cursor_pos().ok())
            .unwrap_or((500, 500));
        self.request_open_folder_with_context(
            app,
            folder_id,
            ActivationContext {
                source: monitor::ActivationSource::Desktop,
                anchor_pt: initial_cursor,
                anchor_rect,
                taskbar: None,
            },
        );
    }

    /// Queue or immediately execute an open folder request carrying full activation origin.
    pub fn request_open_folder_with_context(
        &self,
        app: &AppHandle,
        folder_id: String,
        ctx: ActivationContext,
    ) {
        if !self.check_and_record_open(&folder_id, false) {
            return;
        }
        let label = OVERLAY_LABEL.to_string();
        let ready = self
            .ready_windows
            .lock()
            .map(|r| r.contains(&label))
            .unwrap_or(false);
        if ready {
            let _ = self.open_folder_with_context(app, &folder_id, ctx);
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
                    cursor: Some(ctx.anchor_pt),
                    anchor_rect: ctx.anchor_rect,
                    source: ctx.source,
                    taskbar: ctx.taskbar,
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
                    anchor_rect: None,
                    source: monitor::ActivationSource::Desktop,
                    taskbar: None,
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
        let menu_w = (206.0 * scale).round() as u32;
        let menu_h = (176.0 * scale).round() as u32;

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

        let _op_guard = self
            .overlay_op_mutex
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cancel_overlay_idle_release();
        let label = OVERLAY_LABEL.to_string();
        let overlay = Self::ensure_overlay_window(app, &label)?;
        overlay
            .set_position(PhysicalPosition::new(x, y))
            .map_err(|e| format!("set_position failed: {}", e))?;
        overlay
            .set_size(PhysicalSize::new(menu_w, menu_h))
            .map_err(|e| format!("set_size failed: {}", e))?;

        if let Ok(mut active) = self.active_overlay_view.lock() {
            *active = Some((folder_id.to_string(), true));
        }
        let open_seq = self.open_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = overlay.emit(
            "open-desktop-context-menu",
            OpenMenuPayload {
                folder,
                window_label: label,
            },
        );
        #[cfg(windows)]
        let ov_hwnd = overlay.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        #[cfg(not(windows))]
        let ov_hwnd: isize = 0;
        crate::hook::notify_overlay_shown(ov_hwnd, open_seq);

        raise_and_focus_overlay(&overlay)?;
        Ok(())
    }
}

pub fn chrono_timestamp() -> String {
    chrono::Utc::now().to_rfc3339()
}
