# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [0.3.0] - 2027-01-01

### ✨ Added
- **Native taskbar folder integration**: Pinned DeskFolder shortcuts open directly above their taskbar button (supporting bottom and other taskbar edges, multi-monitor, mixed-DPI, and auto-hide taskbars) with per-folder `AppUserModelID` (`com.deskfolder.desktop.folder.<folder_id>`), toggle dismissal, and instant switching between pinned folders.
- **Compact taskbar floating folder layout**: Taskbar-launched folders automatically use a compact layout density (`32 px` icons, tighter tiles, spacing, and chrome) while keeping desktop folders unchanged and sharing the same folder configuration.
- **Clear background, tray, and quit lifecycle**: Separate **Close tray (keep folders active)** and **Quit DeskFolder completely** tray actions, plus `--quit` CLI support. Fresh installations default to **Start with Windows** enabled and open the management window only on first launch; subsequent normal launches start in the tray.
- **Ownership-verified uninstall cleanup**: Full uninstallation runs `--cleanup-uninstall` (skipped during upgrades) to remove DeskFolder-owned desktop shortcuts (User and Public Desktop), temporary artifacts, and startup registration, reporting clearly if Windows requires manual unpinning of a taskbar shortcut.
- **Bounded local diagnostics**: Rotating `deskfolder.diag.log` (capped at 64 KB) for configuration, shortcut, launch, and lifecycle errors with no telemetry or network requests.

### 🔧 Changed
- **Simplified floating folder**: Removed the floating folder pin feature and dedicated global Enter/Space app-launch shortcuts; reduced the overflow menu to exactly **Add application…**, **Edit grid**, and **Close**.
- **Single-executable lazy background runtime**: Neither the management window nor the overlay WebView2 window is created on fresh background startup. A dormant 45-second idle reaper destroys the overlay WebView2 window after inactivity.
- **Repository & documentation structure**: Reorganized branding and screenshots into `assets/`, user/developer/design guides into `docs/`, and archived historical reports under `docs/archive/`.
- **Dependency cleanup**: Removed unused `@tauri-apps/plugin-os` and `@tauri-apps/plugin-shell` packages.
- **CI & release workflows**: Updated GitHub Actions CI to run `tsc --noEmit`, `vite build`, `cargo test --lib --locked`, and `cargo clippy --lib --no-deps --locked`; updated release workflow to validate tag versions, verify no QA markers, generate `SHA256SUMS.txt`, and create a draft release.

### 🐛 Fixed
- **Desktop right-click conflicts & leaked state**: Paired press/release tracking in the low-level mouse hook prevents Explorer's desktop context menu from colliding with DeskFolder's menu and prevents right-click state from leaking into subsequent left-clicks.
- **Ghost shadows & bottom shadow strip**: Removed duplicated/detached menu shadows and the dark translucent strip beneath floating folders.
- **Floating folder foreground dismissal**: Event-driven `EVENT_SYSTEM_FOREGROUND` handling dismisses folders when switching apps (Alt+Tab or clicking external windows).
- **Add application & tray restoration**: Fixed **Add application…** navigation from the floating folder and reliable management-window restoration/recreation from the system tray and single-instance launches.
- **Cold-start positioning & hangs**: Captured activation context early and eliminated main-thread blocking when launching folders from a fully terminated state.
- **Uninstaller branding**: Configured `uninstallerIcon` (`icons/icon.ico`, 6-frame 32bpp ICO) so the NSIS uninstaller matches the DeskFolder app icon.
- **Launch validation & resource safety**: Rejected raw control characters before trimming in `launch_app`, guarded `PrivateExtractIconsW` against over-length paths, fixed a GDI bitmap handle leak on mask overflow, and cancelled pending overlay idle release when closing the tray.

### ⚡ Performance
- **Faster hot paths & lower idle footprint**: Stack-buffer Win32 window-class checks in the mouse hook, 256-entry in-memory icon cache with throttled cache pruning, narrowed Zustand selectors, `React.memo(AppIcon)`, and release profile tuning (`lto = "thin"`, `codegen-units = 1`, `strip = true`).

### 🔒 Security & Reliability
- **Hardened configuration persistence & recovery**: Bounded `.corrupt.*` recovery backups (max 5), rejection of future config schema versions without destructive overwrites, `MoveFileExW` lock retries, `sanitize_config` validation, and tightened IPC validation.
- **Dependency & privacy hygiene**: Updated transitive Rust dependencies (`plist 1.11.1` / `quick-xml 0.43.0`, `serde_json 1.0.158`, `url 2.5.9`, `cookie 0.18.4`, `tokio 1.54.2`) to resolve all 10 reported RustSec advisories (`cargo audit` reports 0 vulnerabilities), and scrubbed local usernames from mock paths and release build path metadata.
- **Code quality**: Cleaned up straightforward Clippy warnings across `config.rs`, `shortcut.rs`, `state.rs`, `system.rs`, and `lib.rs`.

---

## [0.2.1] - 2026-12-30

### 🔧 Fixed
- **Desktop double-click jump & console flash eliminated (`hook.rs`, `main.rs`, `state.rs`, `Overlay.tsx`)**:
  - Single-clicking a DeskFolder shortcut anchors the popover directly to the desktop icon's cached bounding-box center (and dragging a desktop icon `> 10 px` no longer pops open the folder).
  - Double-clicking a DeskFolder desktop shortcut absorbs the second click (`WM_LBUTTONDOWN` + `WM_LBUTTONUP` within `GetDoubleClickTime()`) so Explorer never spawns a delayed secondary `deskfolder.exe --open-folder` process, never steals focus from the open popover, and never teleports the popover to a moved mouse cursor.
  - Unconditionally enabled `#![windows_subsystem = "windows"]` so `.lnk` launches never flash a `conhost.exe` console window frame.
  - Popover header bar drag now requires `≥ 4 px` pointer movement with the left button held (`e.detail === 1`), preventing accidental sticky Win32 `HTCAPTION` move loops on click/double-click, and added `core:window:allow-set-always-on-top` capability permission.
- **Hook matches actual shortcut stem (`hook.rs`, `shortcut.rs`)**: Matches each group's actual shortcut filename stem (with hidden or visible `.lnk` extensions) instead of `folder.name`. Shortcut creation also checks the Public Desktop for same-named items and adds `(<id-prefix>)` suffix on collision; legacy ambiguous names are skipped instead of hijacking foreign icons.
- **Hook restricted to real desktop (`hook.rs`)**: Verifies the window hierarchy (`Progman`/`WorkerW` → `SHELLDLL_DefView` → `SysListView32`), excluding File Explorer, Save dialogs, and `DirectUIHWND`/other-app `SysListView32` windows (compatible with Windows 10, Windows 11 21H2–23H2, and Windows 11 24H2+).
- **Zero-COM hook callback & precomputed cache (`hook.rs`)**: `mouse_hook_proc` no longer calls `AccessibleObjectFromPoint`, acquires `AppState.config`, clones `FoldersConfig`, or spawns threads per click. A dedicated STA refresher thread populates cached icon bounding rects, and a plain non-COM worker thread handles opens/menus.
- **Shift bypass for left-click too (`hook.rs`)**: Holding `Shift` now bypasses hook interception for both left-click and right-click.
- **Open debounce (`state.rs`, `commands.rs`)**: Duplicate open/menu requests for the same folder within 450 ms are ignored to prevent double-opens from hook + shortcut launch; cleared on explicit overlay close.
- **Icon cache retention (`lib.rs`, `icons.rs`)**: Startup no longer deletes the icon cache directory. Missing group `.ico` files are regenerated in the background (without recreating deleted shortcuts), and `prune_icon_cache` never deletes in-use `.ico` files.
- **Narrowed config write locks (`state.rs`)**: Disk saves are serialized with a separate `save_mutex` after releasing `config.write()`; shortcut COM/icon work in `rename_folder`, `repair_shortcut`, `save_folder`, and `validate_all_apps` runs outside the config write lock.
- **Cold-start `--open-folder` visibility (`tauri.conf.json`, `lib.rs`)**: `main` starts `visible: false` and is explicitly shown on normal launches, `--dashboard`, or recovery warnings — staying hidden on `--open-folder` and `--background` launches.
- **Single reusable overlay window (`state.rs`, `lib.rs`, `Overlay.tsx`)**: Replaced per-folder pre-created WebView2 overlay windows with one reusable `"overlay"` window pre-created once on the main thread during setup (no hangs, first click opens immediately). Pinning keeps that overlay on top until dismissed or switched to another folder.
- **Self-reference guard accuracy (`state.rs`, `shortcut.rs`, `AddAppDialog.tsx`, `Dashboard.tsx`, `Overlay.tsx`)**: Detects DeskFolder shortcuts by exact known shortcut path, target executable, and `--open-folder` arguments instead of folder display names, allowing a real `Chrome.lnk` inside a group named `"Chrome"`.
- **Truly atomic file replacement (`config.rs`)**: Replaced delete-then-rename fallback with `MoveFileExW` (`MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`) on Windows so the existing `folders.json` is never deleted on rename failure.
- **Corrupt config preservation & user warning (`config.rs`, `state.rs`, `commands.rs`, `Dashboard.tsx`)**: When primary (or both primary and backup) config files cannot be read, timestamped `.corrupt.*` copies are preserved before anything can overwrite them, and the Dashboard displays a dismissible warning banner.
- **Scoped `assetProtocol` (`tauri.conf.json`)**: Narrowed `assetProtocol.scope` from `["**"]` to `["$APPDATA/icons/**"]`.

### ✨ Added
- **Tray pause/resume toggle (`tray.rs`)**: Added **Pause desktop hook** check item and dynamic tooltip to the system tray menu, plus clean `shutdown_hook()` on tray quit.
- **Opt-in Start with Windows (`system.rs`, `commands.rs`, `SettingsModal.tsx`, `lib.rs`)**: Default off. Registers/removes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\DeskFolder` launching with `--background`.
- **Unit tests (`tests.rs`)**: Expanded backend suite to 28 tests covering name collisions (user & Public Desktop), hook stem matching, safe delete, icon cache retention, self-target guards, corrupt-file preservation, atomic replace failure handling, debounce, and `--background` parsing.

---

## [0.2.0] - 2026-09-24

### 🔧 Fixed
- **App-not-opening on install**: Hardened setup ordering so the `main` window is explicitly shown on normal launches (in `0.2.0`, `main` also had `visible:true` in `tauri.conf.json`; see Unreleased for the `--open-folder` cold-start fix).
- **Startup data-loss sweep**: hardened startup path against wiping user state on first/invalid load.
- **Hook off-thread + pause + Shift-bypass**: initial hook worker deferral, pause flag, and Shift+Right-click bypass (see Unreleased for zero-COM cache, Shift+Left-click, and tray toggle).
- **Shortcut containment + collision suffix**: desktop shortcuts are contained to DeskFolder-owned links; name collisions get a suffix instead of overwriting (see Unreleased for Public Desktop collision handling).
- **ShellExecute allowlist**: external URLs open via allowlisted `ShellExecuteW` (no new `open` crate dependency).
- **Import caps**: config import enforces size/count caps before applying.
- **AppID unify**: single identifier `com.deskfolder.desktop` everywhere.
- **Bounded icon cache**: icon cache is size-bounded (see Unreleased for retention of in-use `.ico` files).

### 📦 Release & Docs
- Single version truth: `0.2.0` in `package.json`, `tauri.conf.json`, `Cargo.toml`, and `src/lib/version.ts` (`APP_VERSION`); Settings shows the real version with a **Check for updates** link (false "Up to date" badge removed — no auto-updater in 0.2.0).
- **Windows 11 build 22000+ floor** documented (soft-warn; hard block deferred). Tauri has no OS-minimum config key, so the floor lives in README/release notes, not `tauri.conf.json`.
- Installers are **unsigned** — expect SmartScreen; verify with `SHA256SUMS.txt` (published per release).
- Microsoft Store / UWP apps are not yet enumerated (Win32 only).
- `minimumWebview2Version 110.0.1531.0` enforced by the Windows installer.

---

## [0.1.0-beta] - 2026-08-21

### 🚀 Highlights
- **Mobile-Style Floating Desktop Popovers**: Modern acrylic app groups that open natively right beneath desktop shortcuts or cursor coordinates without opening File Explorer.
- **Single-Click & Double-Click Launching**: Low-level Win32 hook (`hook.rs`) provides instant, single-click toggle behavior while intercepting desktop right-clicks to prevent unwanted Explorer shell context menus.
- **4 App Addition Methods**:
  1. *Installed Apps Scanner*: Scans Start Menu folders, caches installed apps with real icons, and provides search-as-you-type with 1-click rescan.
  2. *Drag & Drop from Explorer*: Drag `.exe` or `.lnk` files directly onto dialogs, cards, or popovers.
  3. *Clipboard Path Paste*: Fast paste with auto-fill of app names and extracted icons (`Ctrl+V` / button).
  4. *Group-to-Group Copy*: Duplicate applications across folders with one click.
- **2x2 & 3x3 Live Desktop Icon Previews**: Grid icon previews rendered with high-res extracted icons; traditional single-icon mode deprecated in favor of dynamic 4-app or 9-app live previews.
- **Smart Sorting Modes**: Manual custom drag-and-drop order, Recently Launched (MRU) sorting with timestamp tracking, and Alphabetical (A to Z) ordering.
- **Built-in Search**: Live search input embedded in large popovers ($\ge 5$ apps) for fast keyboard navigation, as well as in the Dashboard and Group Editor.
- **Dashboard Usability**: Drag-to-reorder group cards with persistent synchronization, "Reveal in Explorer" context menu action, and bottom-right Windows 11 style toast notifications.
- **Native Browser URL Launcher**: Rust command using Windows `cmd /c start ""` with `CREATE_NO_WINDOW` to open documentation and external links directly in the user's default browser.
- **Branded NSIS Installer & Uninstaller**: Full NSIS setup package (`DeskFolder_0.1.0_x64-setup.exe`) and MSI installer featuring the DeskFolder logo in Windows Installed Apps & Control Panel.
- **Automated CI/CD**: GitHub Actions release pipeline (`release.yml`) for automated building and attachment of NSIS setup bundles to GitHub Releases.

### 🛡️ Core Reliability & Performance
- **Deterministic ID-Keyed Shortcuts**: Unique `DeskFolder_<uuid>.lnk` filenames eliminate name collisions and broken desktop links.
- **Multi-Monitor DPI Clamping**: Clamps popups safely within the visible work area of the active monitor, respecting taskbars and negative display coordinates.
- **Atomic Persistence & Backup**: Atomic file swaps for `folders.json` with automatic `.bak` recovery.
- **High-Resolution Icon Extraction**: Win32 `SHGetFileInfoW` extraction cached with 32-bit RGBA PNG quality.
- **Global Error Boundary**: React error boundary safeguarding against UI exceptions.
- **Automated Unit Testing**: 15 backend tests verifying argument parsing, layout heuristics, monitor clamping, and atomic storage recovery.

---

## [0.0.1] - 2026-08-14
- Initial project prototype and proof-of-concept architecture.
