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
// - Shift+Left-click AND Shift+Right-click both bypass interception.

use std::sync::{
    atomic::{AtomicBool, AtomicIsize, Ordering},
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

#[cfg(windows)]
static LEFT_TRACKER: OnceLock<Mutex<LeftClickTracker>> = OnceLock::new();

#[cfg(windows)]
fn left_tracker() -> &'static Mutex<LeftClickTracker> {
    LEFT_TRACKER.get_or_init(|| Mutex::new(LeftClickTracker::default()))
}

/// Cloned `AppHandle` for hook/worker threads.
static APP: OnceLock<AppHandle> = OnceLock::new();

/// Panic-button kill-switch. When set, the hook proc passes every message through untouched.
static PAUSED: AtomicBool = AtomicBool::new(false);

/// Installed `HHOOK` stored as `isize` (null handle <-> 0).
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

/// Precomputed hook cache (`try_read` on hook thread so it never blocks).
static HOOK_CACHE: OnceLock<RwLock<Arc<HookCache>>> = OnceLock::new();

#[derive(Debug, Clone, Copy)]
enum RefreshReq {
    Immediate,
    AfterDrop,
}

/// Non-blocking signal sender to wake the STA desktop-rect refresher thread.
static REFRESH_TX: OnceLock<mpsc::SyncSender<RefreshReq>> = OnceLock::new();

/// Non-blocking action sender to the plain (non-COM) dispatch worker thread.
enum HookAction {
    OpenFolder { folder_id: String, cursor: (i32, i32) },
    ContextMenu { folder_id: String, cursor: (i32, i32) },
}
static ACTION_TX: OnceLock<mpsc::SyncSender<HookAction>> = OnceLock::new();

fn hook_cache() -> &'static RwLock<Arc<HookCache>> {
    HOOK_CACHE.get_or_init(|| RwLock::new(Arc::new(HookCache::default())))
}

/// Return the cached screen-space center `(cx, cy)` of a folder's desktop icon, if known.
pub fn get_cached_icon_anchor(folder_id: &str) -> Option<(i32, i32)> {
    let guard = hook_cache().read().ok()?;
    guard
        .icon_rects
        .iter()
        .find(|(id, _)| id == folder_id)
        .map(|(_, rect)| rect.center())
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
        std::thread::Builder::new()
            .name("deskfolder-hook-worker".into())
            .spawn(move || {
                while let Ok(action) = rx.recv() {
                    if let Some(app) = APP.get() {
                        #[cfg(windows)]
                        {
                            let state = app.state::<AppState>();
                            match action {
                                HookAction::OpenFolder { folder_id, cursor } => {
                                    state.request_open_folder(app, folder_id, Some(cursor));
                                }
                                HookAction::ContextMenu { folder_id, cursor } => {
                                    state.request_context_menu(app, &folder_id, cursor);
                                }
                            }
                        }
                        #[cfg(not(windows))]
                        {
                            let _ = (app, action);
                        }
                    }
                }
            })
            .expect("failed to spawn hook dispatch worker");
        tx
    });

    // Dedicated STA thread that enumerates desktop icon bounding rects off the hook thread.
    let _refresh_tx = REFRESH_TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<RefreshReq>(2);
        std::thread::Builder::new()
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
            .expect("failed to spawn hook rect refresher");
        tx
    });

    // Install WH_MOUSE_LL on its own message-pumping thread.
    std::thread::Builder::new()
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
        .expect("failed to spawn mouse hook thread");
}

/// Kill-switch: pause (`true`) or resume (`false`) interception.
pub fn set_hook_paused(paused: bool) {
    PAUSED.store(paused, Ordering::SeqCst);
}

/// Current kill-switch state.
pub fn is_hook_paused() -> bool {
    PAUSED.load(Ordering::SeqCst)
}

/// `true` while a hook handle is installed (handle non-null).
pub fn hook_status() -> bool {
    HOOK_HANDLE.load(Ordering::SeqCst) != 0
}

/// Remove the installed hook, if any. Safe to call repeatedly.
pub fn unhook() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{HHOOK, UnhookWindowsHookEx};

        let raw = HOOK_HANDLE.swap(0, Ordering::SeqCst);
        if raw != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(raw as *mut std::ffi::c_void));
        }
    }
}

/// Pause interception and uninstall the hook.
pub fn shutdown_hook() {
    set_hook_paused(true);
    unhook();
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vKey: i32) -> i16;
    fn GetDoubleClickTime() -> u32;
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

#[cfg(windows)]
#[inline]
unsafe fn get_window_class(hwnd: windows::Win32::Foundation::HWND) -> String {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;
    let mut buf = [0u16; 128];
    let len = GetClassNameW(hwnd, &mut buf);
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

/// Pure Win32 desktop hierarchy check (NO COM).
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

    let self_class = get_window_class(hwnd);
    if !self_class.eq_ignore_ascii_case("SysListView32")
        && !self_class.eq_ignore_ascii_case("SHELLDLL_DefView")
    {
        return None;
    }

    let root = GetAncestor(hwnd, GA_ROOT);
    if root.0.is_null() {
        return None;
    }
    let root_class = get_window_class(root);
    if !root_class.eq_ignore_ascii_case("Progman")
        && !root_class.eq_ignore_ascii_case("WorkerW")
    {
        return None;
    }

    let mut found_defview = self_class.eq_ignore_ascii_case("SHELLDLL_DefView");
    let mut cur = hwnd;
    for _ in 0..8 {
        if cur == root {
            break;
        }
        let parent = GetParent(cur).ok()?;
        if parent.0.is_null() {
            return None;
        }
        let pclass = get_window_class(parent);
        if pclass.eq_ignore_ascii_case("SHELLDLL_DefView") {
            found_defview = true;
        }
        cur = parent;
    }

    if found_defview && cur == root && self_class.eq_ignore_ascii_case("SysListView32") {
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
#[cfg(windows)]
#[inline]
fn hit_test_cached(lv_hwnd: isize, x: i32, y: i32) -> Option<(String, CachedIconRect)> {
    let guard = hook_cache().try_read().ok()?;
    if guard.listview_hwnd == 0 || guard.listview_hwnd != lv_hwnd {
        return None;
    }
    for (folder_id, rect) in &guard.icon_rects {
        if rect.contains(x, y) {
            return Some((folder_id.clone(), *rect));
        }
    }
    None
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

    if n_code < 0 || PAUSED.load(Ordering::SeqCst) {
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

    // Always pair a suppressed WM_LBUTTONDOWN (#2 of double-click) with its WM_LBUTTONUP,
    // even if the cursor moved onto our overlay before button release.
    if msg == WM_LBUTTONUP {
        if let Ok(mut tr) = left_tracker().try_lock() {
            if tr.suppress_next_up {
                tr.suppress_next_up = false;
                return LRESULT(1);
            }
        }
    }

    let pt = POINT {
        x: ms.pt.x,
        y: ms.pt.y,
    };

    // Strict real-desktop hierarchy check (Progman/WorkerW -> SHELLDLL_DefView -> SysListView32).
    let Some(lv_hwnd) = desktop_listview_at_point(pt) else {
        if msg == WM_LBUTTONDOWN {
            if let Ok(mut tr) = left_tracker().try_lock() {
                tr.down_pt = None;
                tr.down_folder_id = None;
            }
        }
        return call_next(w_param, l_param);
    };

    // Shift bypasses interception for BOTH left-click and right-click.
    if shift_held() {
        if let Ok(mut tr) = left_tracker().try_lock() {
            tr.down_pt = None;
            tr.down_folder_id = None;
            tr.last_open_folder_id = None;
        }
        return call_next(w_param, l_param);
    }

    // WM_RBUTTONDOWN: never suppress; kick async rect refresh so cache is fresh for WM_RBUTTONUP.
    if msg == WM_RBUTTONDOWN {
        request_rect_refresh();
        return call_next(w_param, l_param);
    }

    let hit = hit_test_cached(lv_hwnd.0 as isize, pt.x, pt.y);

    // WM_RBUTTONUP: suppress synchronously ONLY on a cached real-folder match.
    if msg == WM_RBUTTONUP {
        if let Some((folder_id, _rect)) = hit {
            if let Some(tx) = ACTION_TX.get() {
                if tx
                    .try_send(HookAction::ContextMenu {
                        folder_id,
                        cursor: (pt.x, pt.y),
                    })
                    .is_ok()
                {
                    return LRESULT(1);
                }
            }
        }
        return call_next(w_param, l_param);
    }

    // WM_LBUTTONDOWN: record drag origin, or absorb Click #2 of a double-click on a DeskFolder icon
    // so Explorer never executes `<group>.lnk` and never steals focus from the newly opened popover.
    if msg == WM_LBUTTONDOWN {
        if let Ok(mut tr) = left_tracker().try_lock() {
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
            request_rect_refresh();
        }
        return call_next(w_param, l_param);
    }

    // WM_LBUTTONUP: open folder ONLY if not dragged; anchor to the desktop icon's center!
    let mut dragged = false;
    let mut same_target = true;
    if let Ok(mut tr) = left_tracker().try_lock() {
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
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, HHOOK, MSG, SetWindowsHookExW, TranslateMessage,
        WH_MOUSE_LL,
    };

    let installed = SetWindowsHookExW(
        WH_MOUSE_LL,
        Some(mouse_hook_proc),
        HINSTANCE(std::ptr::null_mut()),
        0,
    )
    .unwrap_or(HHOOK(std::ptr::null_mut()));

    HOOK_HANDLE.store(installed.0 as isize, Ordering::SeqCst);

    if !installed.0.is_null() {
        eprintln!("[DeskFolder] Desktop mouse interceptor installed successfully.");
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    } else {
        eprintln!("[DeskFolder] Warning: Failed to install WH_MOUSE_LL hook.");
    }
}
