<div align="center">
  <img src="./assets/branding/logo.png" alt="DeskFolder logo" width="96" height="96" />
  <h1>DeskFolder</h1>
  <p><strong>A cleaner desktop. Your apps, organized.</strong></p>
  <p>Mobile-style floating app folders for the Windows desktop and taskbar.</p>

  <p>
    <a href="https://github.com/i-ayushsingh/Deskfolder/releases">Download</a> ·
    <a href="./docs/user/USER_GUIDE.md">User Guide</a> ·
    <a href="./docs/user/FAQ.md">FAQ</a> ·
    <a href="./CHANGELOG.md">Changelog</a> ·
    <a href="./docs/development/DEVELOPMENT.md">Development</a>
  </p>

  <p>
    <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2011%20x64-0067c0?style=flat-square" />
    <img alt="Version" src="https://img.shields.io/badge/version-0.3.0-2d2d2d?style=flat-square" />
    <img alt="License" src="https://img.shields.io/badge/license-MIT-green?style=flat-square" />
  </p>
</div>

---

DeskFolder groups related Windows applications into clean, customizable floating folders that live directly on your desktop — and can be pinned to your taskbar. Built with Rust, Tauri v2, React, and native Win32 APIs, it runs quietly in the background without creating unnecessary browser windows when idle.

<p align="center">
  <img src="./assets/screenshots/desktop-folder.png" alt="A DeskFolder desktop shortcut with its floating folder open beneath it, showing six application icons" width="70%" />
</p>

## Features

- **Desktop floating folders** — Open grouped apps from a single desktop shortcut icon with live 2×2 or 3×3 icon previews.
- **Native taskbar folder integration** — Pin any DeskFolder desktop shortcut to the Windows taskbar. Clicking a pinned folder opens a compact flyout directly above its taskbar button, centered and clamped to the active monitor (including multi-monitor, mixed DPI, and auto-hide taskbars).
- **Compact taskbar density** — Taskbar-opened folders automatically use a tighter layout (`32 px` icons, compact tiles and spacing) while desktop folders keep their full size. Both share the same folder configuration.
- **Per-folder customization** — Choose icon preview grid (`2×2` or `3×3`), columns (`3–6`), surface style (`Default`, `Acrylic`, `Solid`, or `Minimal`), sort order (Manual, A–Z, or Recent), header visibility, and application labels.
- **Easy app management** — Add installed apps from the picker, drag and drop `.exe`/`.lnk`/`.url` files, paste paths, or reorder apps and folders via drag and drop.
- **Quiet background runtime** — Runs as a single executable. Both the management window and floating overlay are created lazily when needed, and idle overlays are released after 45 seconds.
- **Clear tray controls** — Choose **Close tray (keep folders active)** to hide the tray icon while keeping desktop and taskbar folders working, or **Quit DeskFolder completely** to exit everything.
- **Safe local storage** — Configuration stays on your machine in `folders.json` (no account, no cloud, no telemetry) with atomic replacement and bounded corruption recovery backups.

## Screenshots

**Taskbar folder** — a pinned DeskFolder opens as a compact flyout above its taskbar icon:

<p align="center">
  <img src="./assets/screenshots/taskbar-folder.png" alt="A compact DeskFolder flyout opened above a pinned folder on the Windows taskbar" width="60%" />
</p>

**Management window** — create folders and customize them (dark and light themes):

<p align="center">
  <img src="./assets/screenshots/management-window.png" alt="DeskFolder management window in dark mode listing four folders" width="49%" />
  <img src="./assets/screenshots/management-light.png" alt="DeskFolder management window in light mode listing four folders" width="49%" />
</p>

<p align="center">
  <img src="./assets/screenshots/appearance-customization.png" alt="DeskFolder Appearance tab with a live preview of the desktop icon and floating folder" width="60%" />
</p>

<sub>Management-window screenshots use sample folders rendered from the production UI build.</sub>

## Getting Started

1. Download the latest NSIS installer (`DeskFolder_*_x64-setup.exe`) from the [Releases page](https://github.com/i-ayushsingh/Deskfolder/releases).
2. Run the installer. Because installers are currently **unsigned**, Windows SmartScreen may show an unrecognized-app prompt (**More info** → **Run anyway**).
3. Launch DeskFolder. On first launch, the management window opens so you can create your first folder. On subsequent launches, DeskFolder starts quietly in the system tray.
4. Click **New folder**, add your applications, and adjust appearance options. A shortcut icon appears on your desktop — click it to open your floating folder, or pin it to your taskbar.

See the [User Guide](./docs/user/USER_GUIDE.md) for detailed instructions and the [FAQ & Troubleshooting](./docs/user/FAQ.md) page for common questions.

### Verify Your Download

Compare the SHA-256 hash of the downloaded installer against `SHA256SUMS.txt` published with the release:

```powershell
Get-FileHash DeskFolder_0.3.0_x64-setup.exe -Algorithm SHA256
```

## Requirements & Compatibility

- **Primary target**: Windows 11 x64 (build 22000 or later)
- **Best-effort**: Windows 10 x64 with Microsoft Edge WebView2 Runtime `>= 110.0.1531.0`
- **Not supported**: Windows ARM64, macOS, Linux
- **Updates**: No built-in auto-updater; check the [Releases page](https://github.com/i-ayushsingh/Deskfolder/releases) for new versions.

## Privacy

DeskFolder operates locally on your Windows PC:

- No accounts, cloud sync, analytics, or telemetry.
- Folder configurations and cached icons are stored locally in your user profile (`folders.json` and local icon cache).
- Optional rotating diagnostics (`deskfolder.diag.log`, capped at 64 KB) stay strictly on disk.

See [SECURITY.md](./SECURITY.md) for security and vulnerability reporting details.

## Documentation

- [User Guide](./docs/user/USER_GUIDE.md) — Installation, folders, taskbar pinning, customization, tray controls, and uninstall.
- [FAQ & Troubleshooting](./docs/user/FAQ.md) — Common questions and Windows integration tips.
- [Development Guide](./docs/development/DEVELOPMENT.md) — Architecture, toolchains, building, testing, and release process.
- [Design System](./docs/design/DESIGN_SYSTEM.md) — Visual language, colors, typography, and component tokens.
- [Changelog](./CHANGELOG.md) — Version history.
- [Contributing](./CONTRIBUTING.md) — How to report issues and submit pull requests.

## License

DeskFolder is released under the [MIT License](./LICENSE).
