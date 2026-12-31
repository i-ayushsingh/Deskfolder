# DeskFolder Regression & Verification Checklist

Verification status at completion of Master Prompt 3.1 (v0.2.1):
- `[x]` Verified via automated test suite, production compilation, isolated native QA, and/or live desktop-composed captures.
- `[~]` Verified by code preservation + automated tests; interactive Explorer pointer clicks / clean-VM install remain in `MANUAL_RELEASE_CHECKLIST.md`.

## 1. Core Architecture & Data Compatibility
- [x] Existing Tauri v2 + Rust + React 18 + TypeScript + Zustand architecture preserved without introducing new runtime dependencies.
- [x] Existing `%APPDATA%\com.deskfolder.desktop\folders.json` (schema `version: 2`) remains untouched and 100% compatible without incompatible schema migration.
- [x] Existing `Folder` IDs, `AppEntry` IDs, `folderOrder`, MRU `lastLaunched` timestamps, and all customization fields (`gridPreview`, `columns`, `layout`, `showHeader`, `showLabels`, `sortBy`, `shortcutPath`, `shortcutStatus`) round-trip intact.
- [x] Atomic `MoveFileExW` config persistence, `.bak` backup, and `.corrupt.*` recovery warning banner remain intact (`test_persistence_atomic_and_backup`, `test_corrupt_recovery_fallback`, `test_corrupt_both_config_and_backup_are_preserved`, `test_replace_file_safe_keeps_dest_on_missing_src`).

## 2. Desktop Shortcuts & Floating Overlay (Must Not Regress)
- [~] Creating/saving a folder generates a Windows `.lnk` desktop shortcut with `--open-folder "<id>"` and a composite `.ico` (`src-tauri/src/shortcut.rs`, `src-tauri/src/state.rs`).
- [x] Collision-aware `.lnk` path selection and constrained deletion preserve foreign and Public Desktop shortcuts (`test_shortcut_collision_*`, `test_safe_delete_refuses_outside_non_lnk_foreign_and_wrong_id`).
- [~] Single-click desktop hook (`hook.rs`), double-click absorption, Shift+click bypass, and desktop right-click context menu remain untouched (`test_hook_matches_actual_shortcut_stem_not_folder_name`, `test_hook_skips_public_desktop_ambiguous_entry`).
- [x] Floating folder overlay (`Overlay.tsx`) interaction architecture preserved intact, sharing pure sorting/surface layout helpers via `src/lib/popoverPreview.ts`.
- [x] Overlay `open-edit-folder` and `open-add-app-folder` Tauri events route cleanly into the redesigned in-window `FolderEditorView` (with unsaved-draft guard and automatic picker opening for `open-add-app-folder`).

## 3. Folder & Application Management Workflows
- [x] Folder list reordering (pointer drag-and-drop when unfiltered + keyboard `Alt+↑`/`Alt+↓` + context menu `Move up`/`Move down`) persists `folderOrder` and disables filtered drag corruption.
- [x] Folder duplication (`Duplicate folder`) creates an independent folder copy with cloned app entries.
- [x] Shortcut health detection surfaces missing desktop shortcuts (`Shortcut missing` + inline `Repair`) and missing app targets (`Target not found` + `Locate…`).
- [x] Multi-select Installed Applications picker searches, preserves selection across search queries, indicates already-added apps (`Added`), prevents duplicates, toggles `System utilities`, rescans on demand, and adds all selected apps in one action.
- [x] Application discovery normalizes dedup paths case-insensitively, skips broken `.lnk` targets, filters OEM promos/uninstallers/background hosts, reads PE `FileDescription` metadata, and demotes 32-bit/SysWOW64 duplicates into `system` category (`test_scanner_*`, `test_humanize_exe_stem_and_pe_sanitize`).
- [x] Custom Application form supports `Browse…`, `Paste`, file drag-and-drop, inline target validation, automatic icon extraction and display name population, launch arguments, and working directory.
- [x] Self-reference guard blocks adding `deskfolder.exe` or DeskFolder group `.lnk` files while allowing legitimate shortcuts with matching display names (`test_self_target_guard_allows_real_chrome_lnk`).
- [x] From Folders picker groups apps by source folder, searches, multi-selects, prevents duplicates, and copies entries without modifying source folders; empty state provides direct `Browse installed applications` CTA.
- [x] Editor application list supports search, drag-and-drop reordering, keyboard `Alt+↑`/`Alt+↓` reordering, editing app details, revealing target in File Explorer, locating broken targets, and removing apps.
- [x] Appearance section edits `gridPreview` (`2x2`/`3x3`), `columns` (`3–6`), `layout` (`Default`/`Acrylic`/`Solid`/`Minimal`), `showHeader`, `showLabels`, and `sortBy` (`custom`/`mru`/`alphabetical`) with immediate side-by-side live previews of both the desktop shortcut icon and floating folder layout.
- [x] Navigating between Applications and Appearance preserves draft edits; Cancel discards draft edits; Back/navigation with dirty draft prompts before discarding.

## 4. Settings, Appearance & Window Chrome
- [x] Title bar supports real window dragging (`startDashboardDragging()`), double-click maximize/restore, Minimize, Maximize/Restore, and Close (hide to tray).
- [x] Responsive layout verified at `520×600` (default) and `420×460` (minimum) with zero horizontal overflow (`scrollWidth === innerWidth`).
- [x] System, Dark, and Light appearances render with semantic tokens, legible contrast, custom themed comboboxes, and restrained Windows system accent usage.
- [x] Reduced-motion preference disables non-essential transitions.
- [x] Settings > General controls *Start with Windows* and *Desktop single-click hook* (synchronized with system tray menu & tooltip).
- [x] Settings > Data and maintenance performs JSON *Export*, JSON *Import*, *Shortcut check & repair*, and *Application rescan*.
- [x] Settings > About displays accurate version (`0.2.1`), update check link, GitHub repository, developer profile, and MIT license info.

## 5. Accessibility & Build Quality
- [x] Visible `:focus-visible` keyboard ring on all interactive elements.
- [x] Every icon-only button carries an explicit `aria-label`.
- [x] Escape closes active menus/dialogs cleanly and restores focus.
- [x] `npx tsc --noEmit --noUnusedLocals --noUnusedParameters` and `npm run build` pass with 0 errors and 0 Rollup warnings.
- [x] `cargo +stable-x86_64-pc-windows-msvc test --lib` passes all 45/45 backend tests (including live `.bat`, `.cmd`, `.lnk` launch args/cwd tests, generation-aware lifecycle guards, Rust↔TS geometry parity, PE name resolution, and 7-res ICO checks); `check --bins`, `clippy`, and `npm audit --omit=dev` (0 vulnerabilities) pass.
- [x] QA and production build artifacts separated (`scripts/build-qa.ps1` → `src-tauri/target-qa/release/deskfolder.exe`, guarded by `scripts/verify-prod-artifact.ps1`).
- [x] Same-folder & overlapping overlay lifecycle verified on clean production binary (`ORD_SAME_100`: `fail=0`, `maxDup=1`, `topLeak=0`, `crashed=False`; `OVERLAP_100`: `maxDup=1`, `settledTop=False`, `crashed=False`; `WARM_SAME_20`: `median=139 ms`, `p95=154 ms`, `max=155 ms`; 60s idle CPU `0.0277%`).
- [x] Local unsigned NSIS (`DeskFolder_0.2.1_x64-setup.exe`) and MSI (`DeskFolder_0.2.1_x64_en-US.msi`) built with verified SHA-256 checksums and metadata.
- [~] Interactive real-pointer Explorer desktop click-through and missing native visual captures remain in [MANUAL_RELEASE_CHECKLIST.md](file:///c:/Projects/Projects/deskfolder/deskfolder/docs/MANUAL_RELEASE_CHECKLIST.md).
- [~] Clean-machine VM/Sandbox install/uninstall and physical multi-monitor tests are blocked by host hardware/features (see [MASTER_3_1_FINAL_REPORT.md](file:///c:/Projects/Projects/deskfolder/deskfolder/docs/MASTER_3_1_FINAL_REPORT.md)).
