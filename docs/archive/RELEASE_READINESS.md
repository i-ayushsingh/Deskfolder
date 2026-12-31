# DeskFolder — Release Readiness & Proposed Release Notes (v0.2.1 → Recommended v0.3.0)

> **Version not bumped and nothing published remotely.**  
> **Recommended next version:** **`0.3.0`** (minor bump — substantial Quiet Fluent management redesign, floating folder redesign, adaptive geometry/placement engine, 7-res composite `.ico` icons, and reliability/lifecycle hardening while preserving schema v2 compatibility).

## Release Recommendation
**CONDITIONAL — MANUAL VERIFICATION REQUIRED**

All confirmed P0/P1 code defects are resolved, QA and production builds are separated (`src-tauri/target-qa` vs `src-tauri/target/release` with automated packaging guard), `45/45` Rust tests pass (including live `.bat`, `.cmd`, and `.lnk` launches), 60-second idle CPU is `0.0277%`, cold start median is `705 ms`, warm same-folder open median is `139 ms` (`p95 = 154 ms`), and 100 ordinary + 100 overlapping same-folder cycles passed with `0` failures, `0` duplicates, and `0` topmost leaks. Complete the manual gates in [MANUAL_RELEASE_CHECKLIST.md](file:///c:/Projects/Projects/deskfolder/deskfolder/docs/MANUAL_RELEASE_CHECKLIST.md) before tagging `v0.3.0`.

## Proposed Changelog (Unpublished)
### Added
- **Quiet Fluent management experience:** In-window contextual navigation (`Folders`, `Create`, `Edit`, `Settings`), Light/Dark/System themes, Windows DWM accent integration, reduced-motion support, and folder duplication.
- **Redesigned floating folder (Launcher Mode default):** Borderless original icons, uncluttered grid, contextual Edit Mode (`Alt+Arrow` + drag reorder), contextual Search (`Ctrl+F`, focused type-to-search, auto at ≥9 apps), session-only pinning, and accessible app/folder context menus.
- **Adaptive sizing & smart placement:** Shared Rust/TypeScript layout engine (enforced by automated parity tests) collapsing empty columns for small folders, scrolling large folders within monitor work area, and placing popovers `Below → Above → Right → Left` without overlapping shortcuts.
- **7-resolution composite desktop icons:** Recognizable folder-tab silhouette with aspect-ratio-preserved app icons at `16, 24, 32, 48, 64, 128, 256 px`.
- **Detected-name refresh & OneDrive Desktop discovery:** PE `FileDescription` / shortcut name resolution across scanner, custom picker, and drag-and-drop; non-destructive `Use detected: <name>` hint; OneDrive-redirected Desktop scanning.
- **Compile-time `qa-isolation` Cargo feature:** Safe isolated QA harness (not compiled into production releases).

### Fixed
- Generation-aware `close_overlay` / `resize_overlay` preventing stale exit animations from hiding or stripping topmost from newly opened sessions (`DF-001`).
- Refined CLI duplicate-subprocess debounce so deliberate reopen-after-close stays responsive (`DF-002`).
- Guarded orphan shortcut cleanup while in config-recovery mode (`DF-003`).
- Deferred disk write in `import_config` until after sanitization and cap checks (`DF-004`).
- Eliminated outer overlay scrollbar and double search-input focus ring (`DF-007`).
- Resolved Clippy hygiene warnings (`DF-008`).

### Known Limitations
- Installers are unsigned (Windows SmartScreen prompt expected; verify `SHA256SUMS.txt`).
- Microsoft Store / UWP `shell:AppsFolder` apps without `.lnk` or `App Paths` entries are not yet enumerated.
- Single-display verification only; multi-monitor negative coordinates verified via unit tests.
