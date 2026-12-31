// ============================================================
// DeskFolder — Desktop Shell Right-Click Interceptor & Single Click
// ============================================================
// Hook-thread rules:
// - `mouse_hook_proc` does ONLY:
//     1. Fast message / injected-flag / paused / Shift checks
//     2. Pure Win32 desktop hierarchy check (`Progman`/`WorkerW` -> `SHELLDLL_DefView`)
//     3. Non-blocking `try_read()` on a small precomputed `Arc<HookCache>`
//        containing each group's actual shortcut filename stem and cached
//        desktop icon bounding rects (`RECT`).
//   It NEVER performs COM calls, NEVER acquires `AppState.config`, NEVER clones
//   `FoldersConfig`, and NEVER spawns a thread per mouse event.
// - Single-click (`WM_LBUTTONUP` without drag) opens the folder anchored to the
//   icon's cached bounding box center. If a second click (`WM_LBUTTONDOWN` +
//   `WM_LBUTTONUP`) lands on the SAME DeskFolder shortcut within Windows
//   `GetDoubleClickTime()`, it is suppressed as a matched pair so Explorer never
//   executes the `.lnk` (preventing delayed process spawns, focus theft, and
//   popover jumps when moving the mouse).
// - Right-click (`WM_RBUTTONDOWN` + `WM_RBUTTONUP`) on a DeskFolder shortcut is
//   also tracked and suppressed as a matched pair so Explorer never captures the
//   mouse, never leaks right-button state into subsequent left-clicks, and never
//   displays its own context menu alongside DeskFolder's menu.
// - Shift+Left-click AND Shift+Right-click both bypass interception.
// - An event-driven `EVENT_SYSTEM_FOREGROUND` WinEvent hook automatically
//   dismisses any visible floating folder when another window becomes foreground.

use std::sync::{
    atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering},
    mpsc, Arc, Mutex, OnceLock, RwLock,
};

use tauri::AppHandle;
#[cfg(windows)]
use tauri::Manager;
#[cfg(windows)]
use crate::state::AppState;
#[cfg(windows)]
use windows::Win32::Foundation::POINT;

/// Precomputed metadata for one folder shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookFolderEntry {
    pub id: String,
    pub name: String,
    /// Actual shortcut filename stem on disk (lowercase, without `.lnk`).
    /// Only folders with an actual shortcut path are included.
    pub shortcut_stem_lower: String,
    /// True if a same-named item exists on the Public Desktop.
    /// When true, Explorer displays identical labels so we refuse to intercept
    /// to avoid hijacking a foreign Public Desktop shortcut.
    pub ambiguous_with_public: bool,
}

/// Cached screen-space bounding box of one matched desktop icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachedIconRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl CachedIconRect {
    #[inline]
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    #[inline]
    pub fn center(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
}

/// Snapshot read by the hook thread without touching `AppState.config`.
#[derive(Debug, Default, Clone)]
pub struct HookCache {
    pub entries: Vec<HookFolderEntry>,
    /// Desktop `SysListView32` HWND that `icon_rects` were enumerated from (0 = invalid).
    pub listview_hwnd: isize,
    /// Pre-matched `(folder_id, screen_rect)` pairs for DeskFolder shortcuts.
    pub icon_rects: Vec<(String, CachedIconRect)>,
}

/// Tracks left-click state on the hook thread to distinguish single-clicks from
/// icon drags and to absorb the 2nd click of a double-click on DeskFolder icons.
#[cfg(windows)]
#[derive(Debug, Default)]
struct LeftClickTracker {
    down_pt: Option<(i32, i32)>,
    down_folder_id: Option<String>,
    last_open_folder_id: Option<String>,
    last_open_pt: (i32, i32),
    last_open_tick_ms: u32,
    suppress_next_up: bool,
}

/// Tracks right-click state independently from left-click state so every
/// suppressed `WM_RBUTTONDOWN` is strictly paired with its `WM_RBUTTONUP`
/// (preventing Explorer context-menu conflicts and stale right-button state).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RightClickTracker {
    pub suppressed_down: bool,
    pub down_folder_id: Option<String>,
    pub down_pt: (i32, i32),
    pub down_tick_ms: u32,
}

/// Result of handling `WM_RBUTTONUP` against `RightClickTracker`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RightUpDecision {
    /// Not a DeskFolder-owned gesture; pass through to Explorer untouched.
    PassThrough,
    /// Matched a suppressed `WM_RBUTTONDOWN`, but gesture was cancelled (dragged or Shift held).
    SuppressOnly,
    /// Matched a suppressed `WM_RBUTTONDOWN` click; suppress and open DeskFolder context menu.
    SuppressAndOpenMenu { folder_id: String },
}

/// Pure right-button gesture state transition helpers (unit-testable).
impl RightClickTracker {
    pub fn on_down_hit(&mut self, folder_id: String, pt: (i32, i32), tick_ms: u32) {
        self.suppressed_down = true;
        self.down_folder_id = Some(folder_id);
        self.down_pt = pt;
        self.down_tick_ms = tick_ms;
    }

    pub fn reset(&mut self) {
        self.suppressed_down = false;
        self.down_folder_id = None;
        self.down_pt = (0, 0);
        self.down_tick_ms = 0;
    }

    pub fn on_up(&mut self, pt: (i32, i32), shift_down: bool, drag_threshold_px: i32) -> RightUpDecision {
        if !self.suppressed_down {
            return RightUpDecision::PassThrough;
        }
        let down_pt = self.down_pt;
        let folder_id = self.down_folder_id.take();
        self.reset();

        if shift_down {
            return RightUpDecision::SuppressOnly;
        }
        let dragged = (pt.0 - down_pt.0).abs() > drag_threshold_px
            || (pt.1 - down_pt.1).abs() > drag_threshold_px;
        if dragged {
            return RightUpDecision::SuppressOnly;
        }
        match folder_id {
            Some(fid) => RightUpDecision::SuppressAndOpenMenu { folder_id: fid },
            None => RightUpDecision::SuppressOnly,
        }
    }
}

#[cfg(windows)]
static LEFT_TRACKER: OnceLock<Mutex<LeftClickTracker>> = OnceLock::new();

#[cfg(windows)]
static RIGHT_TRACKER: OnceLock<Mutex<RightClickTracker>> = OnceLock::new();

#[cfg(windows)]
fn left_tracker() -> &'static Mutex<LeftClickTracker> {
    LEFT_TRACKER.get_or_init(|| Mutex::new(LeftClickTracker::default()))
}

#[cfg(windows)]
fn right_tracker() -> &'static Mutex<RightClickTracker> {
    RIGHT_TRACKER.get_or_init(|| Mutex::new(RightClickTracker::default()))
}

/// Reset both left- and right-button gesture trackers independently.
/// Safe to call on pause, unhook, shutdown, and error recovery.
pub fn reset_gesture_trackers() {
    #[cfg(windows)]
    {
        if let Ok(mut lt) = left_tracker().lock() {
            *lt = LeftClickTracker::default();
        }
        if let Ok(mut rt) = right_tracker().lock() {
            rt.reset();
        }
    }
}

/// Cloned `AppHandle` for hook/worker threads.
static APP: OnceLock<AppHandle> = OnceLock::new();

/// Panic-button kill-switch. When set, the hook proc passes every message through untouched.
static PAUSED: AtomicBool = AtomicBool::new(false);

/// Installed `WH_MOUSE_LL` `HHOOK` stored as `isize` (null handle <-> 0).
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

/// Installed `EVENT_SYSTEM_FOREGROUND` `HWINEVENTHOOK` stored as `isize`.
static FOREGROUND_HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

/// Thread ID of the Win32 hook message pump so `shutdown_hook` posts `WM_QUIT`.
static HOOK_THREAD_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Last opportunistic desktop-rect refresh tick (coalesces rapid empty-desktop clicks).
static LAST_MISS_REFRESH_TICK_MS: AtomicU64 = AtomicU64::new(0);
const MISS_REFRESH_COOLDOWN_MS: u64 = 1500;

/// Lightweight overlay tracking atomics updated by `AppState` under `overlay_op_mutex`.
static OVERLAY_VISIBLE: AtomicBool = AtomicBool::new(false);
static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);
static OVERLAY_OPEN_SEQ: AtomicU64 = AtomicU64::new(0);
static OVERLAY_OPENED_TICK_MS: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
#[inline]
fn now_tick_ms() -> u64 {
    unsafe { GetTickCount64() }
}

/// Record that the overlay window was just shown for `open_seq`.
pub fn notify_overlay_shown(hwnd: isize, open_seq: u64) {
    OVERLAY_HWND.store(hwnd, Ordering::SeqCst);
    OVERLAY_OPEN_SEQ.store(open_seq, Ordering::SeqCst);
    #[cfg(windows)]
    OVERLAY_OPENED_TICK_MS.store(now_tick_ms(), Ordering::SeqCst);
    OVERLAY_VISIBLE.store(true, Ordering::SeqCst);
}

/// Record that the overlay window was hidden for `open_seq` (ignored if stale).
pub fn notify_overlay_hidden(open_seq: u64) {
    if OVERLAY_OPEN_SEQ.load(Ordering::SeqCst) == open_seq {
        OVERLAY_VISIBLE.store(false, Ordering::SeqCst);
    }
}

/// Precomputed hook cache (`try_read` on hook thread so it never blocks).
static HOOK_CACHE: OnceLock<RwLock<Arc<HookCache>>> = OnceLock::new();

#[derive(Debug, Clone, Copy)]
enum RefreshReq {
    Immediate,
    AfterDrop,
}

/// Non-blocking signal sender to wake the STA desktop-rect refresher thread.
static REFRESH_TX: OnceLock<mpsc::SyncSender<RefreshReq>> = OnceLock::new();

/// Lightweight snapshot of the most recent left-click release on a Windows
/// taskbar (`Shell_TrayWnd` / `Shell_SecondaryTrayWnd`). Captured directly in
/// `WH_MOUSE_LL` (zero COM, zero polling) so even if the user nudges their mouse
/// off the taskbar while Explorer spawns the `.lnk` subprocess, DeskFolder still
/// knows the activation came from the taskbar and has its exact physical anchor.
#[derive(Debug, Clone, Copy)]
pub struct TaskbarClickSnapshot {
    pub pt: (i32, i32),
    pub context: crate::monitor::TaskbarContext,
    pub tick_ms: u64,
}

static LAST_TASKBAR_CLICK: OnceLock<Mutex<Option<TaskbarClickSnapshot>>> = OnceLock::new();

fn last_taskbar_click_slot() -> &'static Mutex<Option<TaskbarClickSnapshot>> {
    LAST_TASKBAR_CLICK.get_or_init(|| Mutex::new(None))
}

/// Consume the most recent taskbar click snapshot if it is no older than `max_age_ms`.
pub fn take_recent_taskbar_click(max_age_ms: u64) -> Option<TaskbarClickSnapshot> {
    let mut slot = last_taskbar_click_slot().lock().ok()?;
    let snap = (*slot)?;
    #[cfg(windows)]
    {
        let age = now_tick_ms().saturating_sub(snap.tick_ms);
        if age <= max_age_ms {
            *slot = None;
            return Some(snap);
        }
        *slot = None;
        None
    }
    #[cfg(not(windows))]
    {
        let _ = max_age_ms;
        *slot = None;
        Some(snap)
    }
}

/// Clear any cached taskbar click snapshot (called on non-taskbar clicks).
pub fn clear_recent_taskbar_click() {
    if let Ok(mut slot) = last_taskbar_click_slot().lock() {
        *slot = None;
    }
}

/// Non-blocking action sender to the plain (non-COM) dispatch worker thread.
enum HookAction {
    OpenFolder {
        folder_id: String,
        cursor: (i32, i32),
        icon_rect: CachedIconRect,
    },
    ContextMenu {
        folder_id: String,
        cursor: (i32, i32),
    },
    DismissOverlay {
        open_seq: u64,
        check_foreground: bool,
        clicked_taskbar: bool,
    },
}
static ACTION_TX: OnceLock<mpsc::SyncSender<HookAction>> = OnceLock::new();

fn hook_cache() -> &'static RwLock<Arc<HookCache>> {
    HOOK_CACHE.get_or_init(|| RwLock::new(Arc::new(HookCache::default())))
}

/// Return the cached screen-space bounding rect of a folder's desktop icon, if known.
pub fn get_cached_icon_rect(folder_id: &str) -> Option<crate::monitor::Rect> {
    let guard = hook_cache().read().ok()?;
    guard
        .icon_rects
        .iter()
        .find(|(id, _)| id == folder_id)
        .map(|(_, rect)| crate::monitor::Rect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        })
}

/// Return the cached screen-space center `(cx, cy)` of a folder's desktop icon, if known.
pub fn get_cached_icon_anchor(folder_id: &str) -> Option<(i32, i32)> {
    get_cached_icon_rect(folder_id).map(|r| r.center())
}

/// Pure helper: extract the lowercase filename stem (without `.lnk`) from a shortcut path.
pub fn shortcut_stem_from_path(shortcut_path: &str) -> Option<String> {
    let trimmed = shortcut_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = std::path::Path::new(trimmed);
    let stem = p.file_stem().and_then(|s| s.to_str())?.trim();
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_ascii_lowercase())
    }
}

/// Pure helper: normalize a desktop icon's accessible label (handles both hidden
/// and visible `.lnk` extensions) and match against precomputed folder entries.
///
/// Only matches each group's actual shortcut filename stem (`shortcut_stem_lower`),
/// NEVER falls back to `folder.name`, and skips entries flagged `ambiguous_with_public`.
pub fn match_accessible_label<'a>(
    entries: &'a [HookFolderEntry],
    raw_label: &str,
) -> Option<&'a HookFolderEntry> {
    let trimmed = raw_label.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let stem_lower = lower.strip_suffix(".lnk").unwrap_or(&lower);
    if stem_lower.is_empty() {
        return None;
    }
    let mut matched: Option<&HookFolderEntry> = None;
    for entry in entries {
        if entry.ambiguous_with_public {
            continue;
        }
        if entry.shortcut_stem_lower == stem_lower {
            if matched.is_some() {
                return None;
            }
            matched = Some(entry);
        }
    }
    matched
}

/// Pure helper: build `HookFolderEntry` list from `FoldersConfig` with an injectable
/// Public Desktop collision predicate (unit-testable without touching real Desktop).
pub fn build_hook_entries<F>(
    cfg: &crate::models::FoldersConfig,
    has_public_collision: F,
) -> Vec<HookFolderEntry>
where
    F: Fn(&str) -> bool,
{
    let mut entries = Vec::new();
    for (id, folder) in &cfg.folders {
        let Some(sc_path) = folder.shortcut_path.as_deref() else {
            continue;
        };
        let Some(stem_lower) = shortcut_stem_from_path(sc_path) else {
            continue;
        };
        let ambiguous = has_public_collision(&stem_lower);
        entries.push(HookFolderEntry {
            id: id.clone(),
            name: folder.name.clone(),
            shortcut_stem_lower: stem_lower,
            ambiguous_with_public: ambiguous,
        });
    }
    entries
}

/// Rebuild the precomputed shortcut-stem cache from `cfg` and trigger an async
/// refresh of desktop icon bounding rects.
pub fn update_hook_cache(cfg: &crate::models::FoldersConfig) {
    let entries = build_hook_entries(cfg, crate::shortcut::has_public_desktop_collision);
    if let Ok(mut guard) = hook_cache().write() {
        let next = HookCache {
            entries,
            listview_hwnd: guard.listview_hwnd,
            icon_rects: Vec::new(),
        };
        *guard = Arc::new(next);
    }
    request_rect_refresh();
}

/// Non-blocking signal to wake the STA desktop-rect refresher thread.
pub fn request_rect_refresh() {
    if let Some(tx) = REFRESH_TX.get() {
        let _ = tx.try_send(RefreshReq::Immediate);
    }
}

/// Coalesced opportunistic refresh triggered by empty-desktop mouse misses so
/// rapid clicking never spams Explorer with repeated `IAccessible` enumerations.
#[cfg(windows)]
#[inline]
fn request_rect_refresh_throttled() {
    let now = now_tick_ms();
    let prev = LAST_MISS_REFRESH_TICK_MS.load(Ordering::Relaxed);
    if now.saturating_sub(prev) < MISS_REFRESH_COOLDOWN_MS {
        return;
    }
    LAST_MISS_REFRESH_TICK_MS.store(now, Ordering::Relaxed);
    request_rect_refresh();
}

/// Immediately enumerate desktop icon bounding rects on a one-shot STA thread
/// so a cold-start `--open-folder` launch has exact shortcut coordinates before
/// (or as soon as) WebView2 finishes booting, without blocking the main thread.
pub fn prime_desktop_icon_rects_async() {
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("deskfolder-cold-rect-prime".into())
            .spawn(|| unsafe {
                use windows::Win32::System::Com::{
                    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
                };
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                refresh_desktop_icon_rects();
                CoUninitialize();
            });
    }
}

#[cfg(windows)]
fn request_rect_refresh_after_drop() {
    if let Some(tx) = REFRESH_TX.get() {
        let _ = tx.try_send(RefreshReq::AfterDrop);
    }
}

/// Initialize the hook, precomputed cache refresh worker, and plain dispatch worker.
pub fn init_hook(app: &AppHandle) {
    let _ = APP.set(app.clone());

    // Plain dispatch worker thread (NO CoInitialize — safe for WebView2 calls).
    let _action_tx = ACTION_TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<HookAction>(16);
        if let Err(e) = std::thread::Builder::new()
            .name("deskfolder-hook-worker".into())
            .spawn(move || {
                while let Ok(action) = rx.recv() {
                    if let Some(app) = APP.get() {
                        #[cfg(windows)]
                        {
                            // Always run WebView2 window creation/show/focus/dismiss on the
                            // main event-loop thread to avoid STA/UI deadlocks.
                            let app_handle = app.clone();
                            let _ = app.run_on_main_thread(move || {
                                let state = app_handle.state::<AppState>();
                                match action {
                                    HookAction::OpenFolder {
                                        folder_id,
                                        cursor,
                                        icon_rect,
                                    } => {
                                        let rect = crate::monitor::Rect {
                                            left: icon_rect.left,
                                            top: icon_rect.top,
                                            right: icon_rect.right,
                                            bottom: icon_rect.bottom,
                                        };
                                        state.request_open_folder_with_rect(
                                            &app_handle,
                                            folder_id,
                                            Some(cursor),
                                            Some(rect),
                                        );
                                    }
                                    HookAction::ContextMenu { folder_id, cursor } => {
                                        state.request_context_menu(&app_handle, &folder_id, cursor);
                                    }
                                    HookAction::DismissOverlay {
                                        open_seq,
                                        check_foreground,
                                        clicked_taskbar,
                                    } => {
                                        state.dismiss_overlay_if_active(
                                            &app_handle,
                                            open_seq,
                                            check_foreground,
                                            clicked_taskbar,
                                        );
                                    }
                                }
                            });
                        }
                        #[cfg(not(windows))]
                        {
                            let _ = (app, action);
                        }
                    }
                }
            })
        {
            eprintln!("[DeskFolder] Failed to spawn hook dispatch worker: {}", e);
            crate::config::log_diag(app, "hook_worker_spawn_failed", &e.to_string());
        }
        tx
    });

    // Dedicated STA thread that enumerates desktop icon bounding rects off the hook thread.
    let _refresh_tx = REFRESH_TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<RefreshReq>(2);
        if let Err(e) = std::thread::Builder::new()
            .name("deskfolder-hook-rect-refresher".into())
            .spawn(move || {
                #[cfg(windows)]
                unsafe {
                    use windows::Win32::System::Com::{
                        COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
                    };
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    refresh_desktop_icon_rects();
                    while let Ok(mut req) = rx.recv() {
                        while let Ok(next) = rx.try_recv() {
                            if matches!(next, RefreshReq::AfterDrop) {
                                req = RefreshReq::AfterDrop;
                            }
                        }
                        if matches!(req, RefreshReq::AfterDrop) {
                            // Wait briefly for Explorer to finish updating ListView icon positions after drag-drop.
                            std::thread::sleep(std::time::Duration::from_millis(90));
                        }
                        refresh_desktop_icon_rects();
                    }
                    CoUninitialize();
                }
                #[cfg(not(windows))]
                {
                    let _ = rx;
                }
            })
        {
            eprintln!("[DeskFolder] Failed to spawn hook rect refresher: {}", e);
            crate::config::log_diag(app, "hook_refresher_spawn_failed", &e.to_string());
        }
        tx
    });

    // Install WH_MOUSE_LL on its own message-pumping thread.
    if let Err(e) = std::thread::Builder::new()
        .name("deskfolder-mouse-hook".into())
        .spawn(|| {
            #[cfg(windows)]
            unsafe {
                if hook_status() {
                    return;
                }
                run_hook_loop();
            }
        })
    {
        eprintln!("[DeskFolder] Failed to spawn mouse hook thread: {}", e);
        crate::config::log_diag(app, "mouse_hook_spawn_failed", &e.to_string());
    }
}

/// Kill-switch: pause (`true`) or resume (`false`) interception.
/// Always resets gesture trackers when pausing so no stale button state can survive.
pub fn set_hook_paused(paused: bool) {
    PAUSED.store(paused, Ordering::SeqCst);
    if paused {
        reset_gesture_trackers();
    }
}

/// Current kill-switch state.
pub fn is_hook_paused() -> bool {
    PAUSED.load(Ordering::SeqCst)
}

/// `true` while a hook handle is installed (handle non-null).
pub fn hook_status() -> bool {
    HOOK_HANDLE.load(Ordering::SeqCst) != 0
}

/// Remove the installed mouse hook, if any. Safe to call repeatedly.
pub fn unhook() {
    reset_gesture_trackers();
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{HHOOK, UnhookWindowsHookEx};

        let raw = HOOK_HANDLE.swap(0, Ordering::SeqCst);
        if raw != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(raw as *mut std::ffi::c_void));
        }
    }
}

/// Remove the installed foreground WinEvent hook, if any. Safe to call repeatedly.
pub fn unhook_foreground() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, UnhookWinEvent};

        let raw = FOREGROUND_HOOK_HANDLE.swap(0, Ordering::SeqCst);
        if raw != 0 {
            let _ = UnhookWinEvent(HWINEVENTHOOK(raw as *mut std::ffi::c_void));
        }
    }
}

/// Pause interception, reset gesture trackers, uninstall hooks, and post
/// `WM_QUIT` to the hook message-pump thread so it exits cleanly.
pub fn shutdown_hook() {
    set_hook_paused(true);
    OVERLAY_VISIBLE.store(false, Ordering::SeqCst);
    unhook();
    unhook_foreground();
    reset_gesture_trackers();
    #[cfg(windows)]
    {
        let tid = HOOK_THREAD_ID.swap(0, Ordering::SeqCst);
        if tid != 0 {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vKey: i32) -> i16;
    fn GetDoubleClickTime() -> u32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetTickCount64() -> u64;
    fn GetCurrentThreadId() -> u32;
}

#[cfg(windows)]
const VK_SHIFT: i32 = 0x10;

/// Max cursor movement (physical px) between LBUTTONDOWN and LBUTTONUP to count as a click rather than a drag.
#[cfg(windows)]
const CLICK_DRAG_THRESHOLD_PX: i32 = 10;

/// Max cursor drift between Click 1 and Click 2 to absorb as a double-click on the same DeskFolder shortcut.
#[cfg(windows)]
const DOUBLE_CLICK_DIST_PX: i32 = 24;

#[cfg(windows)]
#[inline]
unsafe fn shift_held() -> bool {
    GetAsyncKeyState(VK_SHIFT) < 0
}

/// Zero-allocation stack-buffer Win32 class name check (hot path inside `WH_MOUSE_LL`).
#[cfg(windows)]
#[inline]
unsafe fn is_window_class_ascii_eq(hwnd: windows::Win32::Foundation::HWND, expected: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;
    let mut buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut buf) as usize;
    let exp_bytes = expected.as_bytes();
    if len != exp_bytes.len() {
        return false;
    }
    for i in 0..len {
        let ch = buf[i];
        if ch > 0x7f || !(ch as u8).eq_ignore_ascii_case(&exp_bytes[i]) {
            return false;
        }
    }
    true
}

/// Pure Win32 desktop hierarchy check (NO COM, ZERO heap allocations).
///
/// Returns `Some(listview_hwnd)` ONLY when `pt` is inside the REAL Windows desktop
/// icon list (`SysListView32` under `SHELLDLL_DefView` under a top-level `Progman`
/// or `WorkerW`). File Explorer, Save dialogs, and other apps always return `None`.
#[cfg(windows)]
unsafe fn desktop_listview_at_point(pt: POINT) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, GetParent, WindowFromPoint,
    };

    let hwnd = WindowFromPoint(pt);
    if hwnd.0.is_null() {
        return None;
    }

    let is_lv = is_window_class_ascii_eq(hwnd, "SysListView32");
    let is_dv = !is_lv && is_window_class_ascii_eq(hwnd, "SHELLDLL_DefView");
    if !is_lv && !is_dv {
        return None;
    }

    let root = GetAncestor(hwnd, GA_ROOT);
    if root.0.is_null() {
        return None;
    }
    if !is_window_class_ascii_eq(root, "Progman") && !is_window_class_ascii_eq(root, "WorkerW") {
        return None;
    }

    let mut found_defview = is_dv;
    let mut cur = hwnd;
    for _ in 0..8 {
        if cur == root {
            break;
        }
        let parent = GetParent(cur).ok()?;
        if parent.0.is_null() {
            return None;
        }
        if is_window_class_ascii_eq(parent, "SHELLDLL_DefView") {
            found_defview = true;
        }
        cur = parent;
    }

    if found_defview && cur == root && is_lv {
        Some(hwnd)
    } else {
        None
    }
}

/// Locate the real desktop `SysListView32` (`FolderView`) HWND on Windows 10/11.
#[cfg(windows)]
unsafe fn find_desktop_listview() -> Option<windows::Win32::Foundation::HWND> {
    use windows::core::w;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, FindWindowExW, FindWindowW};

    // Case 1: SHELLDLL_DefView directly under Progman (Win10 / Win11 24H2+)
    //         or inside a child WorkerW under Progman (Win11 24H2+).
    if let Ok(progman) = FindWindowW(w!("Progman"), None) {
        if !progman.0.is_null() {
            if let Ok(defview) = FindWindowExW(progman, HWND::default(), w!("SHELLDLL_DefView"), None)
            {
                if !defview.0.is_null() {
                    if let Ok(lv) =
                        FindWindowExW(defview, HWND::default(), w!("SysListView32"), None)
                    {
                        if !lv.0.is_null() {
                            return Some(lv);
                        }
                    }
                }
            }
            let mut child_worker = HWND::default();
            while let Ok(w_hwnd) =
                FindWindowExW(progman, child_worker, w!("WorkerW"), None)
            {
                if w_hwnd.0.is_null() {
                    break;
                }
                if let Ok(defview) =
                    FindWindowExW(w_hwnd, HWND::default(), w!("SHELLDLL_DefView"), None)
                {
                    if !defview.0.is_null() {
                        if let Ok(lv) =
                            FindWindowExW(defview, HWND::default(), w!("SysListView32"), None)
                        {
                            if !lv.0.is_null() {
                                return Some(lv);
                            }
                        }
                    }
                }
                child_worker = w_hwnd;
            }
        }
    }

    // Case 2: SHELLDLL_DefView under a top-level WorkerW (Win10 / Win11 21H2–23H2)
    unsafe extern "system" fn enum_worker(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if let Ok(defview) = FindWindowExW(hwnd, HWND::default(), w!("SHELLDLL_DefView"), None) {
            if !defview.0.is_null() {
                if let Ok(lv) = FindWindowExW(defview, HWND::default(), w!("SysListView32"), None) {
                    if !lv.0.is_null() {
                        *(lparam.0 as *mut isize) = lv.0 as isize;
                        return BOOL(0);
                    }
                }
            }
        }
        BOOL(1)
    }

    let mut found: isize = 0;
    let _ = EnumWindows(Some(enum_worker), LPARAM(&mut found as *mut isize as isize));
    if found != 0 {
        Some(HWND(found as *mut std::ffi::c_void))
    } else {
        None
    }
}

/// Runs ONLY on the dedicated STA refresher thread — NEVER on the hook thread.
#[cfg(windows)]
unsafe fn refresh_desktop_icon_rects() {
    use windows::Win32::System::Variant::VariantClear;
    use windows::Win32::UI::Accessibility::{
        AccessibleChildren, AccessibleObjectFromWindow, IAccessible,
    };
    use windows::Win32::UI::WindowsAndMessaging::OBJID_CLIENT;
    use windows::core::{Interface, VARIANT};

    let entries = hook_cache()
        .read()
        .map(|arc| arc.entries.clone())
        .unwrap_or_default();

    if entries.is_empty() {
        if let Ok(mut guard) = hook_cache().write() {
            *guard = Arc::new(HookCache {
                entries,
                listview_hwnd: 0,
                icon_rects: Vec::new(),
            });
        }
        return;
    }

    let Some(lv_hwnd) = find_desktop_listview() else {
        return;
    };

    let mut acc_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let hr = AccessibleObjectFromWindow(
        lv_hwnd,
        OBJID_CLIENT.0 as u32,
        &IAccessible::IID,
        &mut acc_ptr,
    );
    if hr.is_err() || acc_ptr.is_null() {
        return;
    }
    let acc: IAccessible = IAccessible::from_raw(acc_ptr);

    let child_count = match acc.accChildCount() {
        Ok(c) if c > 0 => (c as usize).min(2048),
        _ => 0,
    };

    let mut rects: Vec<(String, CachedIconRect)> = Vec::new();
    if child_count > 0 {
        let mut children: Vec<VARIANT> = vec![VARIANT::default(); child_count];
        let mut obtained: i32 = 0;
        if AccessibleChildren(&acc, 0, &mut children, &mut obtained).is_ok() {
            let count = (obtained.max(0) as usize).min(children.len());
            for child in &mut children[..count] {
                if let Ok(bstr) = acc.get_accName(&*child) {
                    let label = bstr.to_string();
                    if let Some(matched) = match_accessible_label(&entries, &label) {
                        let (mut left, mut top, mut width, mut height) = (0i32, 0i32, 0i32, 0i32);
                        if acc
                            .accLocation(&mut left, &mut top, &mut width, &mut height, &*child)
                            .is_ok()
                            && width > 0
                            && height > 0
                        {
                            rects.push((
                                matched.id.clone(),
                                CachedIconRect {
                                    left,
                                    top,
                                    right: left + width,
                                    bottom: top + height,
                                },
                            ));
                        }
                    }
                }
                let _ = VariantClear(child as *mut VARIANT);
            }
        }
    }

    if let Ok(mut guard) = hook_cache().write() {
        if guard.entries == entries {
            *guard = Arc::new(HookCache {
                entries,
                listview_hwnd: lv_hwnd.0 as isize,
                icon_rects: rects,
            });
        } else {
            request_rect_refresh();
        }
    }
}

/// Non-blocking hit-test against the precomputed `HookCache`.
/// ZERO COM calls, ZERO config lock, ZERO cloning.
/// Detects Explorer restarts when the cached desktop `SysListView32` HWND changes
/// or becomes invalid and kicks an async rect refresh.
#[cfg(windows)]
#[inline]
fn hit_test_cached(lv_hwnd: isize, x: i32, y: i32) -> Option<(String, CachedIconRect)> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;

    let guard = hook_cache().try_read().ok()?;
    let cached_hwnd = guard.listview_hwnd;
    if cached_hwnd == 0
        || cached_hwnd != lv_hwnd
        || !unsafe { IsWindow(HWND(cached_hwnd as *mut std::ffi::c_void)).as_bool() }
    {
        drop(guard);
        request_rect_refresh();
        return None;
    }
    for (folder_id, rect) in &guard.icon_rects {
        if rect.contains(x, y) {
            return Some((folder_id.clone(), *rect));
        }
    }
    None
}

/// Returns `true` when `pt` falls outside the currently tracked overlay HWND.
#[cfg(windows)]
#[inline]
unsafe fn is_point_outside_overlay(pt: POINT) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    let ov_raw = OVERLAY_HWND.load(Ordering::SeqCst);
    if ov_raw == 0 {
        return true;
    }
    let mut rc = RECT::default();
    if GetWindowRect(HWND(ov_raw as *mut std::ffi::c_void), &mut rc).is_err() {
        return true;
    }
    pt.x < rc.left || pt.x >= rc.right || pt.y < rc.top || pt.y >= rc.bottom
}

/// Return `Some(TaskbarContext)` if `hwnd` belongs to a Windows primary or
/// secondary taskbar (`Shell_TrayWnd` / `Shell_SecondaryTrayWnd`). Zero COM calls.
#[cfg(windows)]
unsafe fn taskbar_context_for_hwnd(
    hwnd: windows::Win32::Foundation::HWND,
) -> Option<crate::monitor::TaskbarContext> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetWindowRect};

    if hwnd.0.is_null() {
        return None;
    }
    let root = GetAncestor(hwnd, GA_ROOT);
    let root_hwnd = if root.0.is_null() { hwnd } else { root };
    if !is_window_class_ascii_eq(root_hwnd, "Shell_TrayWnd")
        && !is_window_class_ascii_eq(root_hwnd, "Shell_SecondaryTrayWnd")
    {
        return None;
    }
    let mut rc = RECT::default();
    if GetWindowRect(root_hwnd, &mut rc).is_err() {
        return None;
    }
    let tb_rect = crate::monitor::Rect {
        left: rc.left,
        top: rc.top,
        right: rc.right,
        bottom: rc.bottom,
    };
    let (cx, cy) = tb_rect.center();
    let monitor = crate::monitor::get_monitor_at_point(cx, cy).ok()?;
    let edge = crate::monitor::infer_taskbar_edge(tb_rect, monitor.monitor_rect);
    Some(crate::monitor::TaskbarContext {
        taskbar_rect: tb_rect,
        edge,
        button_rect: None,
    })
}

/// Detect whether screen coordinate `pt` lies inside a Windows taskbar window.
pub fn taskbar_context_at_point(pt: (i32, i32)) -> Option<crate::monitor::TaskbarContext> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::WindowFromPoint;
        let hwnd = WindowFromPoint(POINT { x: pt.0, y: pt.1 });
        taskbar_context_for_hwnd(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = pt;
        None
    }
}

/// Detect whether the current foreground window is a Windows taskbar
/// (supports keyboard-initiated taskbar activation such as `Win+T` / `Win+<n>`).
pub fn taskbar_context_from_foreground() -> Option<crate::monitor::TaskbarContext> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        let fg = GetForegroundWindow();
        taskbar_context_for_hwnd(fg)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Public wrapper checking whether `pt` lies inside the real Windows desktop icon list.
pub fn is_desktop_at_point(pt: (i32, i32)) -> bool {
    #[cfg(windows)]
    unsafe {
        desktop_listview_at_point(POINT { x: pt.0, y: pt.1 }).is_some()
    }
    #[cfg(not(windows))]
    {
        let _ = pt;
        false
    }
}

/// Best-effort lookup of a pinned taskbar button's bounding rect via `IAccessible`
/// on `MSTaskListWClass` (available on Windows 10; gracefully returns `None` on
/// Windows 11 XAML taskbars where callers anchor to the captured click point +
/// validated taskbar edge rect). Never called on the hook thread.
pub fn try_find_taskbar_button_rect(
    folder_name: &str,
    hint_pt: Option<(i32, i32)>,
) -> Option<crate::monitor::Rect> {
    #[cfg(windows)]
    unsafe {
        use windows::core::{Interface, VARIANT, w};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
        };
        use windows::Win32::System::Variant::VariantClear;
        use windows::Win32::UI::Accessibility::{
            AccessibleChildren, AccessibleObjectFromWindow, IAccessible,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowExW, FindWindowW, GA_ROOT, GetAncestor, OBJID_CLIENT, WindowFromPoint,
        };

        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| {
            let root = if let Some(pt) = hint_pt {
                let h = WindowFromPoint(POINT { x: pt.0, y: pt.1 });
                if h.0.is_null() {
                    HWND::default()
                } else {
                    GetAncestor(h, GA_ROOT)
                }
            } else {
                FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default()
            };
            if root.0.is_null() {
                return None;
            }
            if !is_window_class_ascii_eq(root, "Shell_TrayWnd")
                && !is_window_class_ascii_eq(root, "Shell_SecondaryTrayWnd")
            {
                return None;
            }

            // Locate MSTaskListWClass (primary: ReBarWindow32 -> MSTaskSwWClass -> MSTaskListWClass;
            // secondary: WorkerW -> MSTaskListWClass).
            let mut task_list = HWND::default();
            if let Ok(rebar) = FindWindowExW(root, HWND::default(), w!("ReBarWindow32"), None) {
                if let Ok(sw) = FindWindowExW(rebar, HWND::default(), w!("MSTaskSwWClass"), None) {
                    if let Ok(tl) = FindWindowExW(sw, HWND::default(), w!("MSTaskListWClass"), None) {
                        task_list = tl;
                    }
                }
            }
            if task_list.0.is_null() {
                if let Ok(worker) = FindWindowExW(root, HWND::default(), w!("WorkerW"), None) {
                    if let Ok(tl) =
                        FindWindowExW(worker, HWND::default(), w!("MSTaskListWClass"), None)
                    {
                        task_list = tl;
                    }
                }
            }
            if task_list.0.is_null() {
                return None;
            }

            let mut acc_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let hr = AccessibleObjectFromWindow(
                task_list,
                OBJID_CLIENT.0 as u32,
                &IAccessible::IID,
                &mut acc_ptr,
            );
            if hr.is_err() || acc_ptr.is_null() {
                return None;
            }
            let acc: IAccessible = IAccessible::from_raw(acc_ptr);
            let count = acc.accChildCount().ok().filter(|&c| c > 0)? as usize;
            let count = count.min(128);
            let mut children: Vec<VARIANT> = vec![VARIANT::default(); count];
            let mut obtained: i32 = 0;
            if AccessibleChildren(&acc, 0, &mut children, &mut obtained).is_err() {
                return None;
            }
            let n = (obtained.max(0) as usize).min(children.len());
            let name_lower = folder_name.trim().to_ascii_lowercase();
            let mut found_by_name: Option<crate::monitor::Rect> = None;
            let mut found_by_pt: Option<crate::monitor::Rect> = None;

            for child in &mut children[..n] {
                let (mut l, mut t, mut w, mut h) = (0i32, 0i32, 0i32, 0i32);
                if acc.accLocation(&mut l, &mut t, &mut w, &mut h, &*child).is_ok()
                    && w > 0
                    && h > 0
                {
                    let rc = crate::monitor::Rect {
                        left: l,
                        top: t,
                        right: l + w,
                        bottom: t + h,
                    };
                    if let Some((px, py)) = hint_pt {
                        if px >= rc.left && px < rc.right && py >= rc.top && py < rc.bottom {
                            found_by_pt = Some(rc);
                        }
                    }
                    if let Ok(bstr) = acc.get_accName(&*child) {
                        let label = bstr.to_string().trim().to_ascii_lowercase();
                        if !name_lower.is_empty()
                            && (label == name_lower
                                || label.starts_with(&format!("{} -", name_lower)))
                        {
                            found_by_name = Some(rc);
                        }
                    }
                }
                let _ = VariantClear(child as *mut VARIANT);
            }
            found_by_pt.or(found_by_name)
        })();
        if init {
            CoUninitialize();
        }
        result
    }
    #[cfg(not(windows))]
    {
        let _ = (folder_name, hint_pt);
        None
    }
}

/// Queue a non-blocking outside-click dismissal when the overlay is visible and
/// the user clicked outside its window bounds. Never swallows the click.
#[cfg(windows)]
#[inline]
unsafe fn maybe_dismiss_overlay_for_outside_click(pt: POINT) {
    if !OVERLAY_VISIBLE.load(Ordering::SeqCst) {
        return;
    }
    let opened = OVERLAY_OPENED_TICK_MS.load(Ordering::SeqCst);
    if now_tick_ms().saturating_sub(opened) < 100 {
        return;
    }
    if is_point_outside_overlay(pt) {
        let clicked_taskbar = taskbar_context_at_point((pt.x, pt.y)).is_some();
        if let Some(tx) = ACTION_TX.get() {
            let _ = tx.try_send(HookAction::DismissOverlay {
                open_seq: OVERLAY_OPEN_SEQ.load(Ordering::SeqCst),
                check_foreground: false,
                clicked_taskbar,
            });
        }
    }
}

/// Event-driven Windows foreground-window callback (`EVENT_SYSTEM_FOREGROUND`).
/// Immediately dismisses any visible floating folder when an unrelated window
/// (or another DeskFolder window such as `main`) becomes the foreground window.
/// Internal transitions inside the overlay HWND itself are ignored.
#[cfg(windows)]
unsafe extern "system" fn foreground_event_proc(
    _hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    event: u32,
    hwnd: windows::Win32::Foundation::HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    use windows::Win32::UI::WindowsAndMessaging::{EVENT_SYSTEM_FOREGROUND, GA_ROOT, GetAncestor};

    if event != EVENT_SYSTEM_FOREGROUND || !OVERLAY_VISIBLE.load(Ordering::SeqCst) {
        return;
    }
    let ov_raw = OVERLAY_HWND.load(Ordering::SeqCst);
    if ov_raw == 0 || hwnd.0.is_null() {
        return;
    }
    let root = GetAncestor(hwnd, GA_ROOT);
    let fg_root = if root.0.is_null() {
        hwnd.0 as isize
    } else {
        root.0 as isize
    };
    if fg_root == ov_raw {
        return;
    }
    // Ignore stale pre-focus foreground events generated during the instant of opening.
    let opened = OVERLAY_OPENED_TICK_MS.load(Ordering::SeqCst);
    if now_tick_ms().saturating_sub(opened) < 100 {
        return;
    }
    if let Some(tx) = ACTION_TX.get() {
        let _ = tx.try_send(HookAction::DismissOverlay {
            open_seq: OVERLAY_OPEN_SEQ.load(Ordering::SeqCst),
            check_foreground: true,
            clicked_taskbar: false,
        });
    }
}

#[cfg(windows)]
unsafe extern "system" fn mouse_hook_proc(
    n_code: i32,
    w_param: windows::Win32::Foundation::WPARAM,
    l_param: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, HHOOK, LLMHF_INJECTED, MSLLHOOKSTRUCT, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WM_RBUTTONDOWN, WM_RBUTTONUP,
    };

    let call_next = |w: WPARAM, l: LPARAM| {
        CallNextHookEx(HHOOK(std::ptr::null_mut()), n_code, w, l)
    };

    if n_code < 0 {
        return call_next(w_param, l_param);
    }

    let msg = w_param.0 as u32;
    if msg != WM_LBUTTONDOWN
        && msg != WM_LBUTTONUP
        && msg != WM_RBUTTONDOWN
        && msg != WM_RBUTTONUP
    {
        return call_next(w_param, l_param);
    }

    let ms = *(l_param.0 as *const MSLLHOOKSTRUCT);
    if (ms.flags & LLMHF_INJECTED) == LLMHF_INJECTED {
        return call_next(w_param, l_param);
    }

    let pt = POINT {
        x: ms.pt.x,
        y: ms.pt.y,
    };

    // Track every real left-click release on the Windows taskbar (even when the
    // desktop single-click hook is paused) so pinned taskbar folders always anchor
    // to the exact clicked taskbar icon and never jump to their desktop shortcut.
    if msg == WM_LBUTTONUP {
        if let Some(tb_ctx) = taskbar_context_at_point((pt.x, pt.y)) {
            if let Ok(mut slot) = last_taskbar_click_slot().lock() {
                *slot = Some(TaskbarClickSnapshot {
                    pt: (pt.x, pt.y),
                    context: tb_ctx,
                    tick_ms: now_tick_ms(),
                });
            }
        } else {
            clear_recent_taskbar_click();
        }
    }

    // Even when the desktop single-click hook is paused, still dismiss a visible
    // floating folder when the user clicks outside its bounds.
    if PAUSED.load(Ordering::SeqCst) {
        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN {
            maybe_dismiss_overlay_for_outside_click(pt);
        }
        return call_next(w_param, l_param);
    }

    // 1. ALWAYS pair a suppressed WM_RBUTTONDOWN with its matching WM_RBUTTONUP
    //    before any hit-test, desktop hierarchy, or Shift checks so Explorer can
    //    never receive an orphaned right-button release or lose sync.
    if msg == WM_RBUTTONUP {
        let decision = match right_tracker().lock() {
            Ok(mut rt) => rt.on_up((pt.x, pt.y), shift_held(), CLICK_DRAG_THRESHOLD_PX),
            Err(poisoned) => poisoned
                .into_inner()
                .on_up((pt.x, pt.y), shift_held(), CLICK_DRAG_THRESHOLD_PX),
        };
        match decision {
            RightUpDecision::PassThrough => return call_next(w_param, l_param),
            RightUpDecision::SuppressOnly => return LRESULT(1),
            RightUpDecision::SuppressAndOpenMenu { folder_id } => {
                if let Some(tx) = ACTION_TX.get() {
                    let _ = tx.try_send(HookAction::ContextMenu {
                        folder_id,
                        cursor: (pt.x, pt.y),
                    });
                }
                return LRESULT(1);
            }
        }
    }

    // 2. ALWAYS pair a suppressed WM_LBUTTONDOWN (#2 of double-click) with its
    //    WM_LBUTTONUP, even if the cursor moved onto the overlay before release.
    if msg == WM_LBUTTONUP {
        let suppress = match left_tracker().lock() {
            Ok(mut tr) => {
                if tr.suppress_next_up {
                    tr.suppress_next_up = false;
                    true
                } else {
                    false
                }
            }
            Err(poisoned) => {
                let mut tr = poisoned.into_inner();
                if tr.suppress_next_up {
                    tr.suppress_next_up = false;
                    true
                } else {
                    false
                }
            }
        };
        if suppress {
            return LRESULT(1);
        }
    }

    // Strict real-desktop hierarchy check (Progman/WorkerW -> SHELLDLL_DefView -> SysListView32).
    let Some(lv_hwnd) = desktop_listview_at_point(pt) else {
        if msg == WM_LBUTTONDOWN {
            if let Ok(mut tr) = left_tracker().lock() {
                tr.down_pt = None;
                tr.down_folder_id = None;
            }
            maybe_dismiss_overlay_for_outside_click(pt);
        } else if msg == WM_LBUTTONUP {
            // Clear stale drag origin if button was released off the desktop.
            if let Ok(mut tr) = left_tracker().lock() {
                tr.down_pt = None;
                tr.down_folder_id = None;
            }
        } else if msg == WM_RBUTTONDOWN {
            if let Ok(mut rt) = right_tracker().lock() {
                rt.reset();
            }
            maybe_dismiss_overlay_for_outside_click(pt);
        }
        return call_next(w_param, l_param);
    };

    // Shift bypasses interception for the current button gesture independently.
    if shift_held() {
        if msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP {
            if let Ok(mut tr) = left_tracker().lock() {
                tr.down_pt = None;
                tr.down_folder_id = None;
                tr.last_open_folder_id = None;
            }
        } else if msg == WM_RBUTTONDOWN {
            if let Ok(mut rt) = right_tracker().lock() {
                rt.reset();
            }
        }
        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN {
            maybe_dismiss_overlay_for_outside_click(pt);
        }
        return call_next(w_param, l_param);
    }

    let hit = hit_test_cached(lv_hwnd.0 as isize, pt.x, pt.y);

    // WM_RBUTTONDOWN: suppress synchronously ONLY on a cached DeskFolder shortcut hit.
    // Explorer never sees WM_RBUTTONDOWN, never enters right-button capture, and never
    // opens a competing context menu or leaks right-button state into left-clicks.
    if msg == WM_RBUTTONDOWN {
        if let Some((folder_id, _rect)) = hit {
            match right_tracker().lock() {
                Ok(mut rt) => rt.on_down_hit(folder_id, (pt.x, pt.y), ms.time),
                Err(poisoned) => poisoned
                    .into_inner()
                    .on_down_hit(folder_id, (pt.x, pt.y), ms.time),
            }
            return LRESULT(1);
        }
        if let Ok(mut rt) = right_tracker().lock() {
            rt.reset();
        }
        request_rect_refresh_throttled();
        maybe_dismiss_overlay_for_outside_click(pt);
        return call_next(w_param, l_param);
    }

    // WM_LBUTTONDOWN: record drag origin, or absorb Click #2 of a double-click on a DeskFolder icon
    // so Explorer never executes `<group>.lnk` and never steals focus from the newly opened popover.
    if msg == WM_LBUTTONDOWN {
        if hit.is_none() {
            maybe_dismiss_overlay_for_outside_click(pt);
        }
        if let Ok(mut tr) = left_tracker().lock() {
            if let Some((ref fid, _rect)) = hit {
                let dbl_ms = GetDoubleClickTime().clamp(200, 900);
                let elapsed = ms.time.wrapping_sub(tr.last_open_tick_ms);
                let near = (pt.x - tr.last_open_pt.0).abs() <= DOUBLE_CLICK_DIST_PX
                    && (pt.y - tr.last_open_pt.1).abs() <= DOUBLE_CLICK_DIST_PX;
                if tr.last_open_folder_id.as_deref() == Some(fid.as_str())
                    && elapsed <= dbl_ms
                    && near
                {
                    tr.last_open_tick_ms = ms.time;
                    tr.suppress_next_up = true;
                    tr.down_pt = None;
                    tr.down_folder_id = None;
                    return LRESULT(1);
                }
            }
            tr.down_pt = Some((pt.x, pt.y));
            tr.down_folder_id = hit.as_ref().map(|(id, _)| id.clone());
        }
        if hit.is_none() {
            request_rect_refresh_throttled();
        }
        return call_next(w_param, l_param);
    }

    // WM_LBUTTONUP: open folder ONLY if not dragged; anchor to the desktop icon's center!
    let mut dragged = false;
    let mut same_target = true;
    if let Ok(mut tr) = left_tracker().lock() {
        let down_pt = tr.down_pt.take();
        let down_fid = tr.down_folder_id.take();
        if let Some((dx, dy)) = down_pt {
            dragged = (pt.x - dx).abs() > CLICK_DRAG_THRESHOLD_PX
                || (pt.y - dy).abs() > CLICK_DRAG_THRESHOLD_PX;
        }
        if let (Some(ref dfid), Some((ref ufid, _))) = (&down_fid, &hit) {
            same_target = dfid == ufid;
        }
        if !dragged && same_target {
            if let Some((ref folder_id, rect)) = hit {
                tr.last_open_folder_id = Some(folder_id.clone());
                tr.last_open_pt = (pt.x, pt.y);
                tr.last_open_tick_ms = ms.time;
                if let Some(tx) = ACTION_TX.get() {
                    let _ = tx.try_send(HookAction::OpenFolder {
                        folder_id: folder_id.clone(),
                        cursor: rect.center(),
                        icon_rect: rect,
                    });
                }
            }
        }
    }

    if dragged {
        request_rect_refresh_after_drop();
    }
    call_next(w_param, l_param)
}

#[cfg(windows)]
unsafe fn run_hook_loop() {
    use windows::Win32::Foundation::{HINSTANCE, HWND};
    use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetMessageW, HHOOK, MSG, SetWindowsHookExW,
        TranslateMessage, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT,
    };

    HOOK_THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);

    let installed = SetWindowsHookExW(
        WH_MOUSE_LL,
        Some(mouse_hook_proc),
        HINSTANCE(std::ptr::null_mut()),
        0,
    )
    .unwrap_or(HHOOK(std::ptr::null_mut()));

    HOOK_HANDLE.store(installed.0 as isize, Ordering::SeqCst);

    let fg_hook = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_FOREGROUND,
        None,
        Some(foreground_event_proc),
        0,
        0,
        WINEVENT_OUTOFCONTEXT,
    );
    FOREGROUND_HOOK_HANDLE.store(fg_hook.0 as isize, Ordering::SeqCst);
    if !fg_hook.0.is_null() {
        eprintln!("[DeskFolder] Foreground change WinEvent hook installed successfully.");
    } else {
        eprintln!("[DeskFolder] Warning: Failed to install foreground WinEvent hook.");
    }

    if !installed.0.is_null() || !fg_hook.0.is_null() {
        if !installed.0.is_null() {
            eprintln!("[DeskFolder] Desktop mouse interceptor installed successfully.");
        } else {
            eprintln!("[DeskFolder] Warning: Failed to install WH_MOUSE_LL hook.");
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Cleanup on loop exit.
    reset_gesture_trackers();
    let fg_raw = FOREGROUND_HOOK_HANDLE.swap(0, Ordering::SeqCst);
    if fg_raw != 0 {
        let _ = UnhookWinEvent(windows::Win32::UI::Accessibility::HWINEVENTHOOK(
            fg_raw as *mut std::ffi::c_void,
        ));
    }
    unhook();
}
