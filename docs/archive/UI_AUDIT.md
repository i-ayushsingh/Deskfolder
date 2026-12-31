# DeskFolder v0.2.1 — Phase 0 UI, Architecture & Discovery Audit

## 1. Baseline Build & Test Status

| Check | Command | Baseline Result | Notes |
| --- | --- | --- | --- |
| Frontend type-check & production bundle | `npm run build` (`tsc && vite build`) | **PASS** (1.68s) | Emits 3 Rollup `[INEFFECTIVE_DYNAMIC_IMPORT]` warnings from mixed static/dynamic imports of `@tauri-apps/api/event`, `@tauri-apps/api/webviewWindow`, and `src/lib/tauri.ts`. |
| Backend unit & integration suite (MSVC target, matching CI) | `cargo +stable-x86_64-pc-windows-msvc test` | **PASS** (28/28 passed in 0.08s) | Covers CLI arg parsing, shortcut sanitization, collision handling (user & Public Desktop), hook stem matching, safe shortcut deletion, icon cache pruning, self-target guards, corrupt config preservation, atomic replace, and open debounce. |
| Backend test under GNU host toolchain | `cargo test` (when `stable-x86_64-pc-windows-gnu` is active default) | **PRE-EXISTING ENV FAILURE** | MinGW `ld.exe` fails linking `cdylib` (`deskfolder_lib.dll`) with `export ordinal too large: 132625`. Building/testing with `+stable-x86_64-pc-windows-msvc` (same target as `.github/workflows/ci.yml`) succeeds cleanly. |
| Frontend unit/component tests | *(none configured)* | **N/A** | No `test` script in `package.json` at baseline. |

---

## 2. Repository & Runtime Architecture Map

### 2.1 Window Lifecycle & Entry Points
- **Management Window (`main`)**: Defined in `src-tauri/tauri.conf.json` (`520×600` default, `420×460` minimum, `resizable: true`, `decorations: false`, `transparent: false`, `shadow: true`, `visible: false`, URL `index.html?mode=dashboard`). Shown on normal startup, `--dashboard`, tray click, or startup recovery warning; kept hidden on `--open-folder` and `--background` launches.
- **Floating Overlay Window (`overlay`)**: Single reusable WebView2 window pre-created on the main thread during `.setup()` (`src-tauri/src/lib.rs`, `src-tauri/src/state.rs`) with URL `index.html?mode=overlay` (`decorations: false`, `transparent: true`, `always_on_top: true`, `skip_taskbar: true`). Renders either the floating folder launcher popover or the desktop right-click context menu. **Out of redesign scope for Phase 0–3 (reserved for Master Prompt 2); must remain unbroken.**
- **System Tray (`main-tray`)**: Initialized in `src-tauri/src/tray.rs` with left-click dashboard activation and menu items: *Manage folders (Dashboard)*, *Pause desktop hook* (checkable), and *Quit DeskFolder*.
- **Desktop Mouse Hook (`src-tauri/src/hook.rs`)**: Low-level `WH_MOUSE_LL` hook scoped strictly to `Progman`/`WorkerW` → `SHELLDLL_DefView` → `SysListView32`, using precomputed `HookCache` shortcut stems and cached icon bounding rects from a dedicated STA refresher thread. Supports Shift+click bypass and tray pause toggle.

### 2.2 Configuration & Persistence (`folders.json`)
- Stored at `%APPDATA%\com.deskfolder.desktop\folders.json` with `.bak` backup and timestamped `.corrupt.*` preservation (`src-tauri/src/config.rs`).
- Schema (`version: 2`):
  - `folders: Record<string, Folder>` (`id`, `name`, `apps`, `createdAt`, `shortcutPath`, `shortcutStatus`, `iconType`, `customIconPath`, `gridPreview`, `columns`, `layout`, `showHeader`, `showLabels`, `showOnTray`, `sortBy`).
  - `folderOrder?: string[]`.
  - `AppEntry`: `id`, `name`, `path`, `arguments?`, `workingDir?`, `icon`, `missing`, `lastLaunched?`.

### 2.3 Tauri Commands Inventory (`src-tauri/src/commands.rs`)
All 35 registered commands:
- **State & Folder CRUD**: `load_state`, `create_folder`, `rename_folder`, `delete_folder`, `save_folder`, `reorder_folders`.
- **App CRUD**: `add_app`, `update_app`, `remove_app`, `reorder_apps`, `validate_app`, `launch_app`, `extract_icon`.
- **Shortcuts & Health**: `refresh_health`, `repair_shortcut`.
- **Discovery & System**: `get_installed_apps`, `get_system_accent`, `get_autostart`, `set_autostart`, `reveal_in_explorer`, `open_url`.
- **Backup & Recovery**: `export_config`, `import_config`, `get_recovery_warning`, `dismiss_recovery_warning`.
- **Window & Lifecycle**: `open_folder`, `close_overlay`, `overlay_ready`, `show_dashboard`, `hide_dashboard`, `minimize_dashboard`, `toggle_maximize_dashboard`, `edit_folder_in_dashboard`, `add_app_in_dashboard`, `quit_app`.

---

## 3. Complete Existing User-Facing Feature Map

1. **Folder Management**: Create folder, edit folder name, delete folder (removes desktop `.lnk`), drag-to-reorder folders, search folders by folder/app name, open floating popover from dashboard, repair missing desktop shortcut, inline missing-shortcut warning banner (`Re-add` / `Remove`).
2. **Application Management**: Add from installed apps, add custom target (`.exe`, `.lnk`, `.bat`, `.cmd`, `.url`) via file dialog / paste path / file drag-and-drop, copy app from existing folders, edit app display name / path / launch arguments / working directory, remove app, reveal target in File Explorer, drop files directly onto a dashboard folder row.
3. **Folder Appearance & Behavior**: Desktop shortcut composite icon grid (`2x2` 4-app or `3x3` 9-app), popover column count (`3`, `4`, `5`, `6`), popover surface layout (`Default`, `Acrylic`, `Solid`, `Minimal`), header visibility toggle, app label visibility toggle, app sorting (`custom` manual, `mru` recently launched, `alphabetical` A–Z).
4. **System, Backup & Settings**: Start with Windows (`--background`), JSON configuration export/import, startup corruption recovery banner, system tray pause/resume desktop hook, quit application, version display & release check link, GitHub repo & developer links.
5. **Desktop & Popover Surfaces (Preserved)**: Desktop `.lnk` creation with generated `.ico`, single-click desktop shortcut launch, desktop shortcut right-click context menu (*Open Folder*, *Add Application*, *Edit Group*, *Delete Group*), in-popover launch, search ($\ge 5$ apps), pin on top, drag-reorder tiles, drag-drop files onto popover.

---

## 4. UI/UX, Styling, Accessibility & Reliability Audit

### 4.1 Information Architecture & Modal Stacking
- **3-level modal nesting**: `Dashboard` opens `GroupEditorModal`, which opens `CustomizeModal`, `GridIconModal`, or `AddAppDialog` as stacked modal overlays inside a compact `520×600` utility window.
- **Simulated window chrome inside a modal**: `GroupEditorModal.tsx` (lines 176–196) renders fake minimize, maximize, and close buttons inside a modal card — and all three simply call `onClose()`.
- **Fragmented folder editing**: Applications, desktop icon grid (`GridIconModal`), and popover customization (`CustomizeModal`) are split across three separate modals with no live preview of the resulting folder layout.
- **Two-step non-atomic creation**: `Dashboard.handleSaveGroup` calls `createFolder(name)` (creating an empty `.lnk` on Desktop) and then `saveFolder(updated)` (regenerating the `.ico` and overwriting `.lnk`). If `saveFolder` fails, an empty orphan folder remains.

### 4.2 Visual Design & Component Duplication
- **Hardcoded dark-only palette**: Hex colors (`#18191c`, `#1e1f23`, `#202126`, `#232428`, `#24252a`, `#25262c`, `#28292e`, `#2b2c32`, `#373840`) are hardcoded across every component. Light mode and Windows system theme (`prefers-color-scheme`) are unsupported.
- **Unused Windows accent**: `getSystemAccent()` is implemented in Rust and `src/lib/tauri.ts` but unused in CSS/components.
- **Cards inside cards**: `GroupEditorModal` wraps rounded app cards (`rounded-xl bg-[#1d1e22]`) inside an inner rounded panel (`rounded-xl bg-[#25262c]`) inside a modal card (`rounded-2xl bg-[#1e1f23]`) over the blurred dashboard.
- **Dashboard control clutter & weak hierarchy**:
  - Settings appears twice (gear button in header + item in 3-dot menu).
  - Primary creation action in toolbar is an unlabeled `17px` `+` icon next to an ambiguous `RotateCw` refresh icon.
  - Each `GroupCard` displays the composite 2x2/3x3 icon AND immediately repeats up to 6 of the same app icons horizontally beside it, omitting clean app-count/status hierarchy.
  - Search bar and toolbar actions remain visible even when 0 folders exist.
- **Dead shipped files**: `src/components/FolderCard.tsx`, `src/components/CreateFolderDialog.tsx`, and `src/lib/layout.ts` are unused and reference undefined `.btn-accent` styles.

### 4.3 Window Chrome Defect
- **Broken header drag region**: `Dashboard.tsx` applies `.drag-region` (`user-select: none`) to `<header>`, which does **not** trigger Tauri v2 window dragging (`data-tauri-drag-region` or `getCurrentWebviewWindow().startDragging()`). Only double-click maximize was wired.

### 4.4 Editor & Picker Friction
- **Undiscoverable folder name input**: `GroupEditorModal` renders a borderless `22px` bold input above a tiny `"Group Name"` caption, looking like a static heading rather than an editable field, with no `maxLength`.
- **No app reordering in editor**: Users cannot reorder apps inside `GroupEditorModal` (neither via drag-and-drop nor keyboard).
- **Permanent 3-icon action cluster & raw paths**: Every app row permanently exposes `Reveal`, `Edit`, and `Delete` icons alongside full raw file paths.
- **Single-add Installed Apps picker**: Clicking an app in `AddAppDialog` immediately submits one app and closes the dialog, forcing repeated dialog reopenings to populate a folder. Does not mark already-added apps, prevent duplicates, or hide verbose Start Menu/executable paths by default.
- **Weak "From Groups" tab**: Flat ungrouped list with no search, no multi-select, no duplicate indicator, and no direct CTA in the empty state to switch to Installed Apps.
- **Blocking browser `confirm()`**: Used for folder deletion (`Dashboard.tsx:543`), blocking the WebView thread with an unstyled browser prompt.
- **Filtered drag-reorder hazard**: `DndContext` remains enabled on the dashboard while `searchQuery` filters the visible subset.

### 4.5 Accessibility & Keyboard Gaps
- `GroupEditorModal`, `CustomizeModal`, `GridIconModal`, and `SettingsModal` lack `Escape` key dismissal, dialog `role="dialog"` / `aria-modal="true"`, focus containment, and focus restoration.
- Icon-only buttons rely on `title` attributes without `aria-label`.
- `CustomizeModal` toggle switches lack `role="switch"` and `aria-checked`.
- Dropdown menus lack `role="menu"` / `role="menuitem"` and keyboard navigation.
- Low-contrast muted text (`text-white/30`, `text-neutral-500` on `#1e1f23`–`#25262c`).

### 4.6 Application Discovery Quality Audit (`src-tauri/src/system.rs`)
Live inspection of Start Menu roots (`%ProgramData%`, `%APPDATA%`), Desktop roots, and `HKLM`/`HKCU` `App Paths` on Windows 11 revealed 7 concrete issues:
1. **Case-sensitive path deduplication**: `seen_paths` stores unnormalized path strings, allowing `EXCEL.EXE` (from `App Paths`) and `excel.exe` (from Start Menu) to collide if casing or slashes differ.
2. **Broken `.lnk` fallthrough**: When `icons::resolve_shortcut_target` returns `None` because a shortcut's target was uninstalled or moved, `collect_lnk_files` falls through and still adds the broken `.lnk` entry.
3. **OEM promotional shortcuts**: Entries such as `Adobe offers.lnk` (targeting `Program Files (x86)\Online Services\...`) surface at the top of the alphabetical picker.
4. **Non-launchable & background helper binaries in `App Paths`**: Registry `App Paths` includes background hosts/updaters (`ms-teamsupdate.exe`, `PAD.BrowserNativeMessageHost.exe`, `PAD.ChildSession.Service.Host.exe`, `WindowsPackageManagerServer.exe`, `XboxPcAppAdminServer.exe`, `licensemanagershellext.exe`, `SDXHelper.exe`, `IEDIAGCMD.EXE`, `msoadfsb.exe`, `SKYPESERVER.EXE`).
5. **Unfriendly raw executable stems from `App Paths`**: Apps discovered via `App Paths` use raw filename stems (`copilotapp`, `olk`, `wt`, `mspaint`, `ms-teams`, `store`, `Winword`, `powerpnt`) instead of reading PE `FileDescription` version metadata.
6. **System & SDK utilities mixed into primary list**: `Administrative Tools`, `Windows Kits` (`Application Verifier`), `System Tools`, `Visual Studio Tools\VC` command prompts, and `System32`/`SysWOW64` utilities appear unsorted alongside everyday user applications.
7. **Architecture-specific duplicates**: 32-bit/WOW64 variants (`Application Verifier (WOW)` alongside `(X64)`, `Windows PowerShell 5.1 (x86)` alongside 64-bit, `ODBC Data Sources (32-bit)` alongside `(64-bit)`) duplicate tools in the primary list.
8. **Microsoft Store / UWP gap**: Packaged Store apps without Start Menu `.lnk` or `App Paths` entries (e.g., pure `shell:AppsFolder` UWP apps) are not enumerated in v0.2.1; documented for future backend expansion per scope rules.

---

## 5. Visual & Native Testing Capabilities Available

1. **WebView / Browser E2E Visual QA**: Vite dev server (`http://127.0.0.1:1420`) rendered inside Chromium/WebView at exact window dimensions (`520×600` default and `420×460` min-size) with deterministic state seeding (`localStorage`), full Light/Dark theme switching, keyboard navigation checks, and automated screenshot capture across all 18 required UI states without mutating the user's live `%APPDATA%\com.deskfolder.desktop\folders.json` or desktop shortcuts.
2. **Native Rust & Tauri Compilation Verification**: Full `cargo +stable-x86_64-pc-windows-msvc test` unit/integration verification and `cargo +stable-x86_64-pc-windows-msvc check` / binary build verification on Windows 11.
