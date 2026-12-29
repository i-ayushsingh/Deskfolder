// ============================================================
// DeskFolder — Desktop Shell Right-Click Interceptor & Single Click
// ============================================================
// Hook-thread rules (WP2 reliability audit):
// - `mouse_hook_proc` does ONLY fast filtering + a folder match, then spawns
//   a worker thread. It NEVER calls `open_desktop_context_menu` /
//   `request_open_folder` synchronously: those touch windows/emit and can
//   block past the low-level-hook timeout, after which Windows silently
//   removes the hook.
// - Suppression (`LRESULT(1)`) happens ONLY on WM_RBUTTONUP with a real
//   folder match. LIMITATION: suppression is decided synchronously while the
//   worker runs async — if the worker later fails, it cannot unsuppress and
//   the native menu is already gone. A missed menu is accepted over a stuck
//   suppressed menu; Shift+Right-click always falls through as escape hatch.
// - `CallNextHookEx` first param is NULL per low-level-hook docs (ignored).
// - Teardown: app exit should call `shutdown_hook()`/`unhook()` (see docs on
//   `shutdown_hook`). No Drop wiring here on purpose: that needs a lib.rs
//   change owned by another agent.

use std::sync::{
    OnceLock,
    atomic::{AtomicBool, AtomicIsize, Ordering},
};

use tauri::AppHandle;
#[cfg(windows)]
use tauri::Manager;
#[cfg(windows)]
use crate::state::AppState;
#[cfg(windows)]
use windows::Win32::Foundation::POINT;

/// Cloned `AppHandle` for hook/worker threads. `OnceLock` replaces the old
/// `AtomicPtr` + `Box::into_raw` leak (no raw deref, no leak, first init wins).
static APP: OnceLock<AppHandle> = OnceLock::new();

/// Panic-button kill-switch (feature-strategist #2). When set, the hook proc
/// passes every message through untouched.
static PAUSED: AtomicBool = AtomicBool::new(false);

/// Installed `HHOOK` stored as `isize` (null handle <-> 0). Replaces the old
/// `static mut HOOK` (no mutable static, no data race).
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

/// Keep `init_hook(app: &AppHandle)` signature: other code calls it (lib.rs setup).
pub fn init_hook(app: &AppHandle) {
    let _ = APP.set(app.clone());

    std::thread::spawn(|| {
        #[cfg(windows)]
        unsafe {
            // Skip a second install if a hook is already live.
            if hook_status() {
                return;
            }
            run_hook_loop();
        }
    });
}

/// Kill-switch: pause (`true`) or resume (`false`) interception. A paused hook
/// passes everything to `CallNextHookEx` immediately.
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
///
/// NOTE (no lib.rs edits allowed here): app teardown should call
/// `hook::shutdown_hook()` on exit. Without that call the hook thread simply
/// ends with the process; calling this is the clean path.
pub fn shutdown_hook() {
    set_hook_paused(true);
    unhook();
}

// user32!GetAsyncKeyState is declared locally (instead of
// windows::Win32::UI::Input::KeyboardAndMouse) so Cargo.toml needs no new
// feature gate — hook.rs must stay single-file for parallel agents.
#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vKey: i32) -> i16;
}

/// Virtual-key code for Shift (matches Win32 VK_SHIFT = 0x10).
#[cfg(windows)]
const VK_SHIFT: i32 = 0x10;

/// True while Shift is physically held (async state, correct on the hook thread).
#[cfg(windows)]
unsafe fn shift_held() -> bool {
    GetAsyncKeyState(VK_SHIFT) < 0
}

/// Fast pre-filter: `WindowFromPoint` + desktop class allowlist. No COM here,
/// so the hook proc can skip expensive work for off-desktop clicks.
#[cfg(windows)]
unsafe fn is_desktop_point(pt: POINT) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, WindowFromPoint};

    let hwnd = WindowFromPoint(pt);
    if hwnd.0.is_null() {
        return false;
    }

    let mut class_name = [0u16; 256];
    let len = GetClassNameW(hwnd, &mut class_name);
    if len == 0 {
        return false;
    }
    let class_str = String::from_utf16_lossy(&class_name[..len as usize]);
    class_str.eq_ignore_ascii_case("SysListView32")
        || class_str.eq_ignore_ascii_case("DirectUIHWND")
        || class_str.eq_ignore_ascii_case("SHELLDLL_DefView")
        || class_str.eq_ignore_ascii_case("WorkerW")
        || class_str.eq_ignore_ascii_case("Progman")
}

/// Accessible name at `pt` via COM. Runs synchronously on the hook thread:
/// the suppress decision needs the result before returning.
#[cfg(windows)]
unsafe fn accessible_name_at(pt: POINT) -> Option<String> {
    use windows::Win32::System::Variant::{VariantClear, VariantInit};
    use windows::Win32::UI::Accessibility::{AccessibleObjectFromPoint, IAccessible};
    use windows::core::VARIANT;

    // VariantInit returns an initialized VARIANT (never `mem::zeroed`).
    let mut var_child: VARIANT = VariantInit();

    // VariantClear guard: always clears, even on early returns.
    struct VariantClearGuard(*mut VARIANT);
    impl Drop for VariantClearGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = VariantClear(self.0);
            }
        }
    }
    let _clear = VariantClearGuard(&mut var_child as *mut VARIANT);

    let mut acc: Option<IAccessible> = None;
    if AccessibleObjectFromPoint(pt, &mut acc, &mut var_child).is_ok() {
        if let Some(acc_obj) = acc {
            if let Ok(bstr) = acc_obj.get_accName(&var_child) {
                let name = bstr.to_string().trim().to_string();
                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
    }
    None
}

/// Name-match an accessible name against managed desktop folders.
#[cfg(windows)]
fn match_folder_by_name(app: &AppHandle, name: &str) -> Option<(String, String)> {
    let state = app.state::<AppState>();
    let cfg = state.get_config();
    for (id, folder) in &cfg.folders {
        let clean = crate::shortcut::sanitize_name(&folder.name);
        if folder.name.eq_ignore_ascii_case(name)
            || clean.eq_ignore_ascii_case(name)
            || name.eq_ignore_ascii_case(&format!("{}.lnk", folder.name))
            || name.eq_ignore_ascii_case(&format!("{}.lnk", clean))
        {
            return Some((id.clone(), folder.name.clone()));
        }
    }
    None
}

/// COM + name match at `pt`. Synchronous on the hook thread: the suppress
/// decision needs the result before returning.
#[cfg(windows)]
unsafe fn find_folder_at_point(pt: POINT) -> Option<(String, String)> {
    // Cheap pre-filter first so off-desktop clicks skip COM entirely.
    if !is_desktop_point(pt) {
        return None;
    }
    let app = APP.get()?;
    let name = accessible_name_at(pt)?;
    match_folder_by_name(app, &name)
}

#[cfg(windows)]
unsafe extern "system" fn mouse_hook_proc(
    n_code: i32,
    w_param: windows::Win32::Foundation::WPARAM,
    l_param: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::{LRESULT, WPARAM, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, HHOOK, LLMHF_INJECTED, MSLLHOOKSTRUCT, WM_LBUTTONUP, WM_RBUTTONDOWN,
        WM_RBUTTONUP,
    };

    // Low-level hooks ignore the first param: always pass NULL, never the stored handle.
    let call_next = |w: WPARAM, l: LPARAM| {
        CallNextHookEx(HHOOK(std::ptr::null_mut()), n_code, w, l)
    };

    // 1. n_code < 0: pass through untouched.
    if n_code < 0 {
        return call_next(w_param, l_param);
    }
    // 2. Kill-switch: paused means zero interception.
    if PAUSED.load(Ordering::SeqCst) {
        return call_next(w_param, l_param);
    }

    // 3. Message filter: only the buttons we care about.
    let msg = w_param.0 as u32;
    if msg != WM_RBUTTONDOWN && msg != WM_RBUTTONUP && msg != WM_LBUTTONUP {
        return call_next(w_param, l_param);
    }

    // Copy the struct off lParam once; no further raw-pointer reads.
    let ms = *(l_param.0 as *const MSLLHOOKSTRUCT);

    // 4. Skip injected/programmatic input (automation, RDP replay, etc.).
    if (ms.flags & LLMHF_INJECTED) == LLMHF_INJECTED {
        return call_next(w_param, l_param);
    }

    let pt = POINT {
        x: ms.pt.x,
        y: ms.pt.y,
    };

    // 5. Fast desktop pre-filter (WindowFromPoint + class allowlist) so
    //    off-desktop clicks skip COM entirely.
    if !is_desktop_point(pt) {
        return call_next(w_param, l_param);
    }

    // 6a. Button-down: NEVER suppress; Explorer still needs it.
    if msg == WM_RBUTTONDOWN {
        return call_next(w_param, l_param);
    }

    // 6b. Button-up: suppress ONLY on a real folder match (worker does the rest).
    if msg == WM_RBUTTONUP {
        // Escape hatch: Shift+Right-click always reaches Explorer.
        if shift_held() {
            return call_next(w_param, l_param);
        }
        if let Some((folder_id, _folder_name)) = find_folder_at_point(pt) {
            // Suppress only when the heavy work is actually dispatched.
            if let Some(app) = APP.get().cloned() {
                let cursor = (pt.x, pt.y);
                // DEFER heavy work off the hook thread (show/position/emit).
                // NOTE: no COM init here on purpose. Overlay window creation
                // (WebView2) must never run on an STA thread that doesn't
                // pump messages — it hangs. Plain worker thread is safe.
                std::thread::spawn(move || {
                    let state = app.state::<AppState>();
                    state.request_context_menu(&app, &folder_id, cursor);
                });
                return LRESULT(1);
            }
        }
        return call_next(w_param, l_param);
    }

    // 6c. Left-button-up: single-click open; NEVER suppress.
    // NOTE: no COM init on this worker (see above) — window creation must
    // never run on an STA thread.
    if let Some((folder_id, _folder_name)) = find_folder_at_point(pt) {
        if let Some(app) = APP.get().cloned() {
            let cursor = (pt.x, pt.y);
            std::thread::spawn(move || {
                let state = app.state::<AppState>();
                state.request_open_folder(&app, folder_id, Some(cursor));
            });
        }
    }
    call_next(w_param, l_param)
}

#[cfg(windows)]
unsafe fn run_hook_loop() {
    use windows::Win32::Foundation::{HINSTANCE, HWND};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage, HHOOK, MSG,
        WH_MOUSE_LL,
    };

    // COM for this thread: AccessibleObjectFromPoint runs synchronously in the hook proc.
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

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
    CoUninitialize();
}
