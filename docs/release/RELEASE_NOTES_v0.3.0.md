# DeskFolder v0.3.0

A cleaner desktop. Your apps, organized.

DeskFolder v0.3.0 brings native Windows taskbar folder integration, a compact taskbar flyout density, a lighter lazy WebView2 background runtime, hardened configuration recovery, ownership-verified uninstall cleanup, and major native interaction fixes since v0.2.1.

## Highlights

- **Taskbar-pinned folders**: Pin any DeskFolder desktop shortcut to the Windows taskbar and click it to open directly above its taskbar icon, with per-folder `AppUserModelID`, toggle dismissal, and instant switching between pinned folders.
- **Compact taskbar layout**: Folders opened from the taskbar automatically use a compact flyout (`32 px` icons, tighter tiles and chrome) while desktop folders keep their full size.
- **Lightweight background runtime**: Fresh background startup runs as a single executable with zero WebView2 child processes. Both the management window and floating overlay are created lazily, and an idle overlay is released after 45 seconds.
- **Clear tray lifecycle**: Choose **Close tray (keep folders active)** to hide the tray icon while keeping desktop and taskbar folders working, or **Quit DeskFolder completely** to exit all DeskFolder components.
- **Branded uninstaller & cleanup**: The NSIS uninstaller uses the official DeskFolder icon and removes DeskFolder-owned desktop shortcuts, startup registration, and temporary artifacts on full uninstall (reporting if Windows requires manual unpinning for any taskbar shortcut).

## Key Fixes & Improvements

- Fixed conflicting Windows desktop context menus and right-click state leaking into subsequent left-clicks.
- Removed duplicated/moving ghost shadows and the dark translucent rectangle beneath floating folders.
- Dismisses floating folders cleanly on `Alt+Tab` and foreground application switches.
- Removed the floating folder pin feature and dedicated global Enter/Space launch shortcuts; simplified the overflow menu to **Add application…**, **Edit grid**, and **Close**.
- Fixed **Add application…** navigation from the floating folder and reliable management-window restoration from the system tray.
- Eliminated cold-start hangs and random positioning when launching a folder shortcut after complete termination.
- Hardened `folders.json` persistence with bounded `.corrupt.*` backups (max 5), future schema rejection, `MoveFileExW` lock retries, stricter IPC validation, and a rotating 64 KB local diagnostic log (`deskfolder.diag.log`).
- Resolved all reported RustSec advisories via compatible dependency updates (`plist 1.11.1` / `quick-xml 0.43.0`, `serde_json 1.0.158`, `url 2.5.9`, `cookie 0.18.4`, `tokio 1.54.2`; `cargo audit` reports 0 known vulnerabilities) and scrubbed local usernames from mock data and release build paths.
- Improved performance with stack-buffer hook checks, a 256-entry icon memory cache, throttled cache pruning, `React.memo(AppIcon)`, narrowed Zustand selectors, and release profile optimization (`lto = "thin"`, `codegen-units = 1`, `strip = true`).

## Compatibility & Requirements

- **Primary target**: Windows 11 x64 (build 22000 or later).
- **Best-effort**: Windows 10 x64 with Microsoft Edge WebView2 Runtime `>= 110.0.1531.0`.
- **Not supported**: Windows ARM64, macOS, Linux.
- **Config compatibility**: Configuration schema version remains `2`. Existing v0.2.1 configurations load without destructive migration.

## Known Limitations

- Installers are **unsigned**; Windows SmartScreen may display an unrecognized-app prompt ("More info" -> "Run anyway").
- Windows 11 may prevent automatic removal of pinned taskbar items during uninstallation; if so, the uninstaller notifies you to unpin that specific item manually.
- Microsoft Store / UWP enumeration is best-effort alongside Win32 apps.
- No built-in auto-updater; check the GitHub Releases page for future versions.

## Artifacts & Integrity Verification

- `DeskFolder_0.3.0_x64-setup.exe` — Recommended NSIS installer (supports upgrade and preserve/remove data uninstall).
- `DeskFolder.exe` — Standalone production executable.
- `SHA256SUMS.txt` — SHA-256 checksums for both artifacts.

Verify your download in PowerShell:

```powershell
Get-FileHash DeskFolder_0.3.0_x64-setup.exe -Algorithm SHA256
# Compare with the matching line in SHA256SUMS.txt
```
