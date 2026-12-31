# Proposed Changelog — DeskFolder v0.3.0 (Unpublished)

> Product version in `package.json`, `Cargo.toml`, and `tauri.conf.json` remains `0.2.1` until release preparation is explicitly approved.

## [0.3.0] — Unreleased

### Added
- **Quiet Fluent management window:** Contextual in-window navigation (`Folders`, `Create`, `Edit`, `Settings`), System / Dark / Light themes, Windows DWM accent integration, reduced-motion support, folder duplication, and actionable config-error recovery.
- **Redesigned floating folder (Launcher Mode default):** Borderless original icons (`object-contain`), compact adaptive grid, contextual Search (`Ctrl+F`, focused type-to-search, auto-visible at ≥9 apps), contextual Edit Mode (drag & `Alt+Arrow` reorder, per-tile remove), session-only pinning, and accessible app/folder context menus.
- **Adaptive sizing & smart shortcut-relative placement:** Single geometry contract shared between Rust and TypeScript (enforced by automated parity tests), collapsing empty columns for small folders, clamping/scrolling oversized folders inside the active monitor work area, and placing popovers `Below → Above → Right → Left` without overlapping shortcuts.
- **7-resolution composite desktop icons:** Recognizable folder-tab silhouette containing aspect-ratio-preserved real application icons at `16, 24, 32, 48, 64, 128, 256 px`.
- **Detected-name resolution & OneDrive Desktop support:** PE `FileDescription` / shortcut name resolution across scanner, custom picker, and drag-and-drop; non-destructive `Use detected: <name>` action in Edit Application; OneDrive-redirected Desktop scanning.
- **Isolated QA build infrastructure:** Compile-time `--features qa-isolation` redirecting config, icon cache, and desktop shortcuts, built separately into `src-tauri/target-qa` (`scripts/build-qa.ps1`), plus deterministic production artifact guard (`scripts/verify-prod-artifact.ps1`).

### Fixed
- Generation-aware `close_overlay` / `resize_overlay` serialized with `overlay_op_mutex` and synchronous Win32 `HWND_NOTOPMOST` before hide (`0/100` topmost leaks on ordinary same-folder cycles; `0` duplicates on 100 rapid overlapping cycles).
- Tightened CLI reopen-after-close debounce (`220ms`) so deliberate same-folder reopens stay responsive (`139 ms` median, `154 ms` p95 across 20 samples).
- Prevented orphan shortcut cleanup while running in config-recovery mode.
- Deferred disk write in `config::import_config` until sanitization, caps, and shortcut reconciliation succeed.
- Eliminated outer overlay scrollbar and double search-input focus ring.
- Fixed Clippy hygiene warnings across `commands.rs`, `icons.rs`, `monitor.rs`, `shortcut.rs`, and `qa-isolation` `unreachable_code` warning in `system.rs`.

### Known Limitations
- Installers are unsigned (Windows SmartScreen prompt expected; verify against `SHA256SUMS.txt`).
- Microsoft Store / UWP `shell:AppsFolder` packaged apps without `.lnk` or `App Paths` entries are not yet enumerated.
- Single-display live verification only; multi-monitor negative coordinates are covered by unit tests.
