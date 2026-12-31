# DeskFolder — Floating Folder & Windows Integration Architecture

> Reference document produced for Master Prompt 2 (Phases 4–11). Covers the end-to-end flow from a desktop shortcut click to a rendered Quiet Fluent floating folder, multi-resolution desktop icon generation, coordinate/DPI contracts, and deferred UWP/`shell:AppsFolder` investigation.

## 1. Click-to-Launch Flow

```text
Desktop SysListView32 (Progman / WorkerW -> SHELLDLL_DefView -> SysListView32)
  └─ WH_MOUSE_LL callback (hook.rs::mouse_hook_proc)
       • Pure Win32 checks only (zero COM, zero config lock, zero thread spawns)
       • Checks pause flag, injected flag, Shift bypass, real desktop hierarchy
       • Non-blocking try_read() hit-test against precomputed Arc<HookCache>
       • Detects Explorer restart via IsWindow(cached_hwnd) and triggers async refresh
       • Absorbs 2nd click of a double-click within GetDoubleClickTime()
       └─ Sends HookAction::OpenFolder { folder_id, cursor, icon_rect } via sync_channel
            └─ Plain worker thread (no COM) -> AppState::request_open_folder_with_rect
                 • Debounces hook + .lnk double-fires (450ms / 2500ms CLI)
                 • Single reusable hidden WebView window ("overlay")
                 • Queries active monitor work area & DPI (monitor.rs::get_monitor_at_point)
                 • Computes content-driven LayoutDimensions (shared with popoverPreview.ts)
                 • Computes shortcut-relative bounds (Below -> Above -> Right -> Left)
                 • Positions & resizes while hidden, emits open-overlay-folder + open_seq
                 • Shows & focuses window
```

## 2. Coordinate & DPI Contract

- All `LayoutDimensions` fields (`card_width`, `card_height`, `width`, `height`, `shadow_pad`, `max_grid_height`) are in **logical pixels** (CSS px).
- All Win32 `Rect`, `MonitorInfo`, cursor, `CachedIconRect`, and `OverlayBounds` values are in **physical screen pixels** (virtual desktop coordinates, which may be negative on secondary monitors left/above primary).
- Conversion happens exactly once: `physical = (logical * dpi_scale).round()`.
- Work-area clamping applies to the visible card rectangle (excluding the `12px` transparent outer shadow padding).

## 3. Dismissal, Pinning & Keyboard Contracts

- **Default mode:** Launcher mode (no permanent Add tile or drag listeners interfering with single-click launches).
- **Edit mode:** Contextual toggle (`Folder options → Edit grid`) enables drag-and-drop and `Alt+Arrow` keyboard reordering, per-tile remove buttons (folder entry only — never uninstalls), and prevents accidental launching.
- **Search:** Auto-visible for `>= 9` apps; accessible anytime via header icon, `Ctrl+F`, folder menu, or typing a printable character while focused. Scoped strictly to the focused window.
- **Pinning:** Session-only. Pinned folders stay open after app launches and outside clicks; unpinning or hiding always resets `setAlwaysOnTop(false)`.
- **Escape priority:** Close delete confirmation → close app menu → close folder menu → clear search → close search → exit edit mode → dismiss (and unpin).
- **Launch failure:** Never dismisses on error; displays actionable inline error with link to repair/edit in DeskFolder.

## 4. Multi-Resolution Composite ICO Pipeline

- `src-tauri/src/icons.rs::render_folder_composite_frame` renders a recognizable folder-tab silhouette (`FOLDER_ICON_STYLE_VERSION = 2`) at all 7 Windows sizes: **16, 24, 32, 48, 64, 128, 256 px**.
- Encoded as lossless PNG-compressed entries inside a standard Microsoft `ICONDIR` / `ICONDIRENTRY` container via `encode_multi_res_ico` (zero external dependencies).
- Uses `fit_icon_preserve_aspect` so non-square logos are never stretched.
- Written atomically (`.tmp` → rename); old `.ico` files are never deleted while still referenced by active shortcuts (`protected_icon_filenames`).

## 5. Desktop Path Resolution

- Both `shortcut.rs::desktop_dir` and `system.rs::scan_installed_apps` resolve the user's Desktop through Tauri's `desktop_dir()` known-folder lookup first, supporting OneDrive-redirected Desktop directories (e.g., `C:\Users\<user>\OneDrive\Desktop`) instead of assuming `%USERPROFILE%\Desktop`.

## 6. Microsoft Store / UWP (`shell:AppsFolder`) Investigation (Deferred)

- Verified on Windows 11 test machine: `shell:AppsFolder` exposes 158 items including packaged Store/UWP applications identified by `AppUserModelID` (`PackageFamilyName!AppId`, e.g., `OpenAI.Codex_2p2nqsd0c76g0!Skydive`, `windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel`).
- Safe native support requires:
  1. Adding Windows COM features (`Win32_UI_Shell_PropertiesSystem` for `IPropertyStore`/`PKEY_AppUserModel_ID`, `IApplicationActivationManager` for activation, `IShellItemImageFactory` for icon extraction).
  2. A backward-compatible optional field on `AppEntry` (e.g. `targetKind: "path" | "aumid"` / `aumid?: string`) so launch/health/repair routines do not assume a filesystem path.
  3. Deduplication against existing Start Menu `.lnk` entries that already launch the same package.
- **Status:** Intentionally **deferred** from v0.2.1 to avoid adding extra COM features and schema changes during this cycle.
