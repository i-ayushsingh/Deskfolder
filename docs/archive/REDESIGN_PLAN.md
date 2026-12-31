# DeskFolder Phase 1–3 Structural Redesign Plan

## 1. Navigation & Information Architecture

Replace stacked modals (`GroupEditorModal`, `CustomizeModal`, `GridIconModal`, `SettingsModal`) with a single-window contextual view router inside the `main` management window (`520×600` default, `420×460` min):

```mermaid
flowchart LR
    Folders["Folders View (Dashboard)"] -->|New folder| Create["Folder Editor (Create)"]
    Folders -->|Click row / Edit| Edit["Folder Editor (Edit)"]
    Folders -->|Settings button| Settings["Settings View"]
    Create -->|Back / Cancel / Save| Folders
    Edit -->|Back / Cancel / Save| Folders
    Settings -->|Back| Folders
```

### Views & Dialog Boundaries
1. **Folders View (`folders`)**:
   - Title bar (`DeskFolder` + window caption controls).
   - Page header: `Folders` heading with folder count, Settings icon button, and primary `New folder` button.
   - Search bar shown only when $\ge 2$ folders exist (or when a search query is active); hidden in the zero-folder empty state.
   - Flat/subtly divided list of `FolderRow` items with composite folder icon preview, folder name, app count, shortcut/target health indicator, drag handle + keyboard reorder actions, Edit affordance, and contextual menu (*Open folder popup*, *Edit folder*, *Duplicate folder*, *Repair desktop shortcut*, *Delete folder*).
   - Distinct states for: Loading, Config Recovery Warning, Empty (0 folders, product-specific onboarding + `Create your first folder` CTA), and No Search Results (`Clear search`).
2. **Folder Editor View (`create` / `edit`)**:
   - Contextual back button (`← Folders`), clearly framed editable folder name input, live composite desktop icon preview (`40×40`), and live app count summary.
   - Segmented section switcher preserving unsaved draft state seamlessly:
     - **Applications**: Search within folder (when $\ge 4$ apps), primary `Add applications` button, compact `AppRow` list with real icon, display name, health badge if target missing, pointer drag handle + keyboard Move Up/Down, and clean contextual menu (*Edit details*, *Open file location*, *Move up*, *Move down*, *Remove*). Supports dropping `.exe`/`.lnk` files directly onto the editor list.
     - **Appearance**: All existing customization controls (*Desktop icon grid* `2x2`/`3x3`, *Columns* `3–6`, *Surface style* `Default`/`Acrylic`/`Solid`/`Minimal`, *Show folder header*, *Show app labels*, *Sort order* `Manual`/`Recently launched`/`Alphabetical`) paired with **side-by-side / stacked live previews** of (1) the generated desktop shortcut icon and (2) the actual floating folder layout using real folder apps and shared popover layout metrics.
   - Sticky bottom footer (`Cancel` and `Save folder` / `Create folder`) with dirty-state tracking and an unsaved-changes confirmation dialog when navigating back or closing edits.
   - Atomic folder creation: when creating a new folder with pre-populated apps and appearance options, construct and persist cleanly without leaving an orphan folder if validation fails (and roll back if secondary save fails).
3. **Focused Application Picker Dialog (`AddAppDialog`)**:
   - The one intentional modal dialog for focused temporary picking/editing, with three modes (or single-form mode when editing an existing app's details):
     - **Installed**: Compact `40px` multi-select rows with checkboxes, real app icons, human-readable names, `"Added"` indicator preventing unintended duplicates, path inspection via tooltip/expandable detail, selection counter persisted across search queries, conservative category filter (`Show system & developer utilities` toggle), `Rescan` action, and primary `Add N applications` CTA.
     - **Custom path**: Target path input with explicit `Browse…` button, `Paste` button, file drag-and-drop, inline validation & automatic icon/friendly-name population, editable display name, and collapsible `Advanced launch options` (arguments & working directory in monospace).
     - **From folders**: Applications grouped under their source folder headers, cross-folder search, multi-selection with duplicate prevention, explicit copy semantics (`Copy N applications` — source folders remain untouched), and an actionable empty state (`Browse installed applications`) when no other folders contain apps.
4. **Settings View (`settings`)**:
   - In-window view with back navigation (`← Folders`), organized into four clean sections:
     - **General**: *Start with Windows* (`get_autostart`/`set_autostart`), *Desktop single-click hook* (`get_hook_paused`/`set_hook_paused` synchronized with system tray).
     - **Appearance**: *Theme* (`System`, `Dark`, `Light`), *Reduced motion* (`System default`, `Reduce motion`).
     - **Data & maintenance**: *Export configuration* (JSON), *Import configuration* (JSON), *Check & repair desktop shortcuts* (runs health check + repairs missing folder shortcuts), *Rescan installed applications*.
     - **About**: DeskFolder version (`v0.2.1`), *Check for updates*, *GitHub repository*, *Developer* (`Ayush Singh`), *License* (`MIT`).

---

## 2. Backend Refinements (Conservative, Non-Breaking)

1. **Application Discovery Quality (`src-tauri/src/system.rs`)**:
   - Normalize deduplication keys case-insensitively (`canonicalize` fallback + lowercase backslash-normalized path) so Start Menu and `App Paths` never emit case-variant duplicates.
   - Skip genuinely broken `.lnk` shortcuts whose resolved target path is non-empty and missing on disk, and exclude non-launchable target extensions (`.dll`, `.sys`, `.msi`, `.chm`, `.pdf`, `.txt`, `.doc`, `.docx`, `.html`) and OEM promo links (`Online Services\`) and background update/IPC hosts (`ms-teamsupdate.exe`, `*NativeMessageHost*`, `*AdminServer*`, `*PackageManagerServer*`, `*shellext*`).
   - Read trustworthy PE version resource `FileDescription` (`GetFileVersionInfoW` / `VerQueryValueW`) on Windows for raw `App Paths` executables (e.g., `copilotapp.exe` → `Microsoft Copilot`, `wt.exe` → `Windows Terminal`, `mspaint.exe` → `Paint`) and expose a lightweight `inspect_executable` / metadata helper or enrich `InstalledAppEntry` conservatively without renaming files on disk.
   - Classify system/SDK/admin tools (`System32`, `SysWOW64`, `Administrative Tools`, `Windows Kits`, `System Tools`, `Accessibility`, `Visual Studio Tools\VC`, and 32-bit/WOW64 architecture duplicates when a 64-bit counterpart exists) with `category: Some("system")` so the picker shows clean user apps by default while preserving full access via the *Show system utilities* toggle.
2. **Tray & Settings Hook Synchronization (`src-tauri/src/tray.rs`, `src-tauri/src/commands.rs`)**:
   - Expose `get_hook_paused` and `set_hook_paused` commands so toggling desktop single-click interception in Settings updates both `hook::PAUSED` and the system tray check item / tooltip in real time.
3. **Window Maximize State Query (`src-tauri/src/commands.rs`)**:
   - Expose `is_dashboard_maximized` (or track resize events) and wire real title-bar dragging (`startDragging()`) so window chrome behaves identically to a native Windows utility window.

---

## 3. Execution Sequence

1. **Phase 0**: Audit & documentation (`docs/UI_AUDIT.md`, `docs/DESIGN_SYSTEM.md`, `docs/REDESIGN_PLAN.md`, `docs/REGRESSION_CHECKLIST.md`).
2. **Phase 1**: Backend discovery/hook refinements + unit tests, semantic CSS tokens (Dark/Light/System/High-Contrast), preferences store, shared UI primitives, and native-feeling `TitleBar`.
3. **Phase 2**: In-window view router, redesigned `FoldersView` dashboard, compact `FolderRow` with drag + keyboard reorder, contextual menus, confirmation dialogs, and distinct empty/no-results/loading/error states.
4. **Phase 3 & 4**: Dedicated `FolderEditorView` (Applications + Appearance with live desktop-icon & popover previews, unsaved-change guard), multi-select `AddAppDialog` (Installed with system-utility filter, Custom form, grouped From Folders), and in-window `SettingsView`.
5. **Verification & Visual QA**: Type-check, production build, Rust unit tests (existing 28 + new discovery tests), remove obsolete dead components, run visual QA across all 18 required states at default and minimum window sizes in Dark and Light themes, inspect every screenshot critically, fix any visual/UX defects, and compile the final report.
