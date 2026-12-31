# DeskFolder — Release Blockers (Master Prompt 3)

## Open P0 / P1 Code Blockers
**None.** All 5 confirmed P1 defects (`DF-001`–`DF-005`) have been resolved in code with deterministic unit tests.

## Resolved P1 Blockers
1. **DF-001 — Stale `close_overlay` / `resize_overlay` / `WS_EX_TOPMOST` race:** Fixed via monotonic `open_seq` session gating in Rust (`AppState::try_close_session`, `resize_active_overlay`) and `closingSeqRef` in `Overlay.tsx`, plus synchronous Win32 `HWND_NOTOPMOST` before `hide()`.
2. **DF-002 — Multi-second CLI reopen debounce (`2500ms`):** Fixed via `last_close_time` + `CLI_REOPEN_AFTER_CLOSE_WINDOW = 650ms` so duplicate subprocesses are suppressed without blocking deliberate reopen after close.
3. **DF-003 — Recovery-mode orphan shortcut deletion risk:** Fixed by guarding `shortcut::remove_by_id` with `self.get_recovery_warning().is_none()`.
4. **DF-004 — Premature write in `config::import_config`:** Fixed by deferring disk save until sanitization and caps complete.
5. **DF-005 — Lack of isolated native QA infrastructure:** Fixed via compile-time `--features qa-isolation` redirecting config, icon cache, and desktop shortcut directories and simulating autostart in memory.

## Remaining Non-Code Release Gates (Manual Verification Before Tagging)
1. **Interactive Explorer mouse-hook verification:** Execute steps 3–14 in [MANUAL_RELEASE_CHECKLIST.md](file:///c:/Projects/Projects/deskfolder/deskfolder/docs/MANUAL_RELEASE_CHECKLIST.md) using disposable desktop shortcuts.
2. **Clean-machine installer smoke test:** Blocked in this environment (`WindowsSandbox=False`, `HyperV=False`, `Vagrant=False`). Run generated NSIS/MSI installers in a clean VM or Windows Sandbox.
3. **Physical multi-monitor verification:** Blocked (1 physical display attached); deterministic unit tests cover negative coordinates, 4 taskbar edges, and DPI scales `1.0–2.0`.
