# DeskFolder — Final Product Audit (Master Prompt 3)

**Product Version:** `0.2.1` (not bumped)  
**Target Platform:** Windows 11 (x64 MSVC)  
**Audit Scope:** Full Rust backend, React/TypeScript frontend, Tauri IPC & capabilities, Win32 hook, desktop shortcut lifecycle, persistence, security, CI, and packaging.

## 1. Issue Inventory

| ID | Severity | Status | Category | Summary | Affected Files | Root Cause & Resolution / Criteria |
| --- | --- | --- | --- | --- | --- | --- |
| **DF-001** | **P1** | **Fixed** | Lifecycle / Race | Stale `close_overlay` from an exit animation could hide or clear `WS_EX_TOPMOST` on a newly opened folder session. | `src-tauri/src/state.rs`, `src-tauri/src/commands.rs`, `src/lib/tauri.ts`, `src/components/Overlay.tsx` | `close_overlay` and `resize_overlay` lacked session generation validation. Implemented monotonic `open_seq` gating (`try_close_session`, `should_apply_close_for_seq`, `should_apply_resize_for_session`) and `closingSeqRef` guard in `Overlay.tsx`. |
| **DF-002** | **P1** | **Fixed** | Reliability / Debounce | Blanket `2500ms` CLI debounce persisted across `close_overlay`, blocking legitimate deliberate CLI reopens and inflating p95 open latency to `2,440 ms`. | `src-tauri/src/state.rs` | `last_folder_open_times` blocked all `--open-folder` calls for 2.5s regardless of close state. Added `last_close_time` + `CLI_REOPEN_AFTER_CLOSE_WINDOW = 650ms` so duplicate subprocesses are swallowed while deliberate reopen after close works quickly and folder switching is never blocked. |
| **DF-003** | **P1** | **Fixed** | Data Safety | Opening an existing desktop shortcut while running in config-recovery mode (`recovery_warning` set) triggered `shortcut::remove_by_id`. | `src-tauri/src/state.rs` | Orphan shortcut cleanup ran unconditionally when `folder_id` was absent from `cfg.folders`. Guarded cleanup behind `self.get_recovery_warning().is_none()`. |
| **DF-004** | **P1** | **Fixed** | Data Safety | `config::import_config` wrote imported JSON to disk before `commands::import_config` finished sanitization and count-cap enforcement. | `src-tauri/src/config.rs`, `src-tauri/src/commands.rs` | Removed premature `save()` from `config::import_config`; disk writes happen only after sanitization, caps, and shortcut reconciliation succeed. |
| **DF-005** | **P1** | **Fixed** | QA Infrastructure | `app_data_dir()` resolved via `SHGetKnownFolderPath`, preventing isolated native multi-folder QA without touching live user data. | `src-tauri/Cargo.toml`, `config.rs`, `icons.rs`, `shortcut.rs`, `system.rs`, `lib.rs` | Added compile-time `#[cfg(feature = "qa-isolation")]` gating `DESKFOLDER_QA_CONFIG_DIR`, `DESKFOLDER_QA_DESKTOP_DIR`, `[QA]` window title, and in-memory simulated autostart. Zero QA code compiles into production releases. |
| **DF-006** | **P2** | **Fixed** | UX / Naming | Drag-and-drop onto floating folder used raw filename stems and skipped target existence validation. | `src/components/Overlay.tsx` | Added `validateApp` + `resolveTargetName` (PE `FileDescription` / shortcut name) with normalized dedup keys. |
| **DF-007** | **P2** | **Fixed** | Visual / Focus | Search `<input>` inside floating folder rendered a double blue outline (`border` + global `:focus-visible` outline). | `src/components/Overlay.tsx` | Replaced with `focus-visible:outline-none focus:border-df-accent focus:ring-1 focus:ring-df-accent/40`. |
| **DF-008** | **P2** | **Fixed** | Code Hygiene | Minor Clippy warnings (`unnecessary_cast`, `empty_line_after_doc_comments`, `manual_div_ceil`, `unnecessary_sort_by`, `bool_comparison`). | `commands.rs`, `shortcut.rs`, `icons.rs`, `monitor.rs` | Cleaned directly without broad warning suppressions. |
| **DF-009** | **P2** | **Open (Forensic Complete)** | External / User Data | User's pre-existing `App Group.lnk` is in Recycle Bin (`$IH7K4MB.lnk`, deleted `2026-12-31 01:56:49` local time). DeskFolder uses `std::fs::remove_file` (never Recycle Bin), and two earlier deletions (`2026-12-24 18:56:42`, `2026-12-30 05:24:35`) exist — confirming Windows Shell/Explorer deletion outside DeskFolder. Left untouched; `folders.json` retained all 5 apps intact (`shortcutStatus` accurately updated to `"missing"` on next startup). | External user Desktop | Restore from Recycle Bin or click `Repair` in DeskFolder. |
| **DF-010** | **P2** | **Deferred** | Packaging | Release installers (`.exe` / `.msi`) are unsigned; Windows SmartScreen displays a prompt. | `.github/workflows/release.yml` | Documented honestly in release notes with `SHA256SUMS.txt`. |
| **DF-011** | **P2** | **Deferred** | Discovery | Microsoft Store / UWP `shell:AppsFolder` packaged apps without `.lnk` or `App Paths` entries are not enumerated. | `src-tauri/src/system.rs` | Documented in `FLOATING_FOLDER_ARCH.md`; requires `IPropertyStore` + `IApplicationActivationManager` + schema extension. |
| **DF-012** | **P3** | **Deferred** | Build / Tooling | Default GNU toolchain (`stable-x86_64-pc-windows-gnu`) fails linking `cdylib` (`export ordinal too large`). | Local dev environment | Windows MSVC (`stable-x86_64-pc-windows-msvc`) matches CI and builds cleanly. |
| **DF-013** | **P3** | **Open** | Security / CSP | `tauri.conf.json` allows `'unsafe-inline'` in `style-src` (used by dynamic Tailwind/Framer Motion inline styles). | `src-tauri/tauri.conf.json` | Acceptable for local-only desktop app; no remote script/frame origins allowed. |

## 2. Severity Counts
- **P0 (Critical):** 0
- **P1 (Significant Reliability / Data Safety / QA):** 5 found — **5 Fixed** (`DF-001`–`DF-005`)
- **P2 (Minor / Deferred):** 6 total — 3 Fixed (`DF-006`–`DF-008`), 1 External/User (`DF-009`), 2 Deferred (`DF-010`, `DF-011`)
- **P3 (Maintenance):** 2 total — 1 Deferred (`DF-012`), 1 Open low-risk (`DF-013`)

## 3. Security & Supply Chain Summary
- `npm audit --omit=dev`: **0 vulnerabilities** (critical: 0, high: 0, moderate: 0, low: 0, info: 0).
- Tauri capabilities ([default.json](file:///c:/Projects/Projects/deskfolder/deskfolder/src-tauri/capabilities/default.json)): scoped strictly to `main`, `overlay`, `overlay-*`; `dialog:allow-open`/`save`, `core:window`, `core:event` only; no arbitrary `shell:allow-execute` plugin permission granted.
- `assetProtocol` scope restricted to `$APPDATA/icons/**`.
- `open_url` allowlists `http://`, `https://`, `mailto:` and rejects NUL/control chars/quotes/UNC paths.
- `reveal_in_explorer` rejects empty/oversized/NUL paths.
- `export_config` rejects non-`.json`, Startup, and System32 paths.
- `import_config` enforces 2 MB cap, 100 folders / 2,000 apps caps, UUID regeneration, untrusted `shortcut_path` stripping, and never executes apps automatically.
- `shortcut::safe_delete_lnk_in_dir` enforces desktop containment, `.lnk` extension, DeskFolder ownership, and folder-id match.
- `launcher.rs` spawns executables directly without `cmd.exe` shell concatenation and never silently elevates (only invokes `runas` on `ERROR_ELEVATION_REQUIRED = 740`).
- CI workflow ([ci.yml](file:///c:/Projects/Projects/deskfolder/deskfolder/.github/workflows/ci.yml)) uses `permissions: contents: read` on `windows-latest` MSVC.
