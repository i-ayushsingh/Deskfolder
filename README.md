<div align="center">

<img src="./logo.png" alt="DeskFolder Logo" width="104" height="104" style="border-radius: 22px; box-shadow: 0 10px 30px rgba(0,0,0,0.4);" />

# DeskFolder

**Mobile-style floating app folders for the Windows desktop.**

[![Release](https://img.shields.io/github/v/release/i-ayushsingh/Deskfolder?include_prereleases&style=flat-square&color=38bdf8)](https://github.com/i-ayushsingh/Deskfolder/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-emerald.svg?style=flat-square)](LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2011-blue?style=flat-square&logo=windows)](https://github.com/i-ayushsingh/Deskfolder)
[![Tauri v2](https://img.shields.io/badge/Tauri-v2-orange?style=flat-square&logo=tauri)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-1.77%2B-brown?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![React](https://img.shields.io/badge/React-18-cyan?style=flat-square&logo=react)](https://react.dev/)

[Screenshots](#-screenshots) • [Features](#-features) • [Quick Start](#-quick-start) • [App Addition Methods](#-4-ways-to-add-apps) • [Architecture](#-architecture--tech-stack) • [Building](#-building-from-source) • [Contributing](#-contributing)

</div>

---

Windows desktop folders are clunky — double-clicking one rips open a full-screen File Explorer window that clutters your workspace and disrupts your focus.

- **DeskFolder** brings the fluid, mobile-style **"App Folder"** experience (inspired by iOS home screen groups and Android app drawers) natively to Windows: a sleek, floating acrylic-style popover rendered in a single reusable overlay window right below your desktop icon with **instant single-click app launching**.

---

## 📸 Screenshots

| Desktop Popover | Group Editor | Dashboard |
| :---: | :---: | :---: |
| ![Desktop Popover](./docs/screenshots/desktop-popover.jpg) | ![Group Editor](./docs/screenshots/group-editor.png) | ![Dashboard](./docs/screenshots/dashboard.png) |

---

## ✨ Features

- 📱 **Mobile-Style Desktop Popovers**: Click any group icon on your desktop to open a lightweight floating popover right at your cursor position (reusing a single overlay WebView window across all groups).
- ⚡ **Instant Single-Click Launch & Hook Controls**: Single-click launching scoped strictly to the real Windows desktop (`Progman`/`WorkerW` → `SHELLDLL_DefView` → `SysListView32`), matching each group's actual shortcut filename stem. Hold **Shift** to bypass interception on either left-click or right-click, and toggle **Pause desktop hook** anytime from the system tray.
- 🚀 **Opt-In Start with Windows**: Disabled by default. Enable **Start with Windows** in Settings to launch quietly in the system tray (`--background`) after sign-in so desktop shortcuts stay active.
- 🎨 **Windows 11 Native Fluent Dark Theme**: Acrylic-style (CSS) blur, native drop shadows, and clean rounded geometry.
- 🔍 **In-Popover Live Search**: Real-time search in large folder popovers ($\ge 5$ apps) for immediate keyboard navigation.
- 🖼️ **High-Res Win32 Icon Extractor**: Automatic 32-bit icon extraction for `.exe` and `.lnk` files with crisp high-DPI scaling.
- 🔄 **Smart Sorting Modes**:
  - **Manual (Custom)**: Reorder apps freely via drag-and-drop.
  - **Recently Launched (MRU)**: Dynamically sorts your most recently and frequently used apps to the top.
  - **Alphabetical (A to Z)**: Clean alphabetical sorting.
- ⚙️ **Deep Group Customization**:
  - **Desktop Preview Grids**: Choose between **2x2 Grid (4 apps preview)** and **3x3 Grid (9 apps preview)**.
  - **Dynamic Layouts**: Configure 3, 4, 5, or 6 column grid widths.
  - **Labels & Headers**: Toggle group title headers and app text labels to fit minimal or detailed setups.
- 🗂️ **Dashboard Power Tools**:
  - **Drag-to-Reorder Group Cards**: Smooth `@dnd-kit` drag-and-drop card reordering with persistent disk synchronization.
  - **Reveal in Explorer**: Right-click any app tile to reveal the target binary directly in Windows File Explorer.
  - **1-Click Shortcut Repair**: Live health validation of targets and desktop shortcuts with one-click automatic repair.
  - **JSON Backup Export & Import**: Backup your entire configuration to JSON and restore in one click.
  - **Windows 11 Toast Notifications**: Clean bottom-right toast notifications for feedback.
- 🛡️ **Robust Persistence & Safety**:
  - Name-keyed shortcuts with collision suffixes covering both the user Desktop and Public Desktop, plus desktop-contained ownership checks before deletion.
  - Self-reference guards inspect shortcut target executable and `--open-folder` arguments instead of folder names (so a real `Chrome.lnk` can be added to a group named `"Chrome"`).
  - Atomic Windows file replacement (`MoveFileExW`) preserves the existing config file on failure, keeps `.bak` recovery, and preserves timestamped `.corrupt.*` copies with a Dashboard warning banner if both config and backup are unreadable.
  - Icon cache pruning protects active group `.ico` files; startup no longer wipes cached icons and regenerates any missing group `.ico` files.
  - Tauri `assetProtocol` scope is restricted to `$APPDATA/icons/**`.
  - Global Error Boundary protects against UI exceptions with user-friendly recovery.

---

## 📥 4 Ways to Add Apps

DeskFolder provides four intuitive methods to populate your folders:

| Method | Description |
|---|---|
| 🔍 **Installed Apps Scanner** | Automatically scans your Windows Start Menu (%ProgramData% and %APPDATA%) and caches all apps with real icons. Includes a search-as-you-type picker and a 1-click **Rescan** button. |
| 🗂️ **Drag & Drop from Explorer** | Drag `.exe` or `.lnk` shortcuts directly from Windows File Explorer onto the Add Dialog, Group Card, or Popover for instant addition. |
| 📋 **Paste from Clipboard** | Copy any executable path and click **Paste Path** or hit `Ctrl+V` — DeskFolder automatically derives the application name and extracts its high-res icon. |
| 🔁 **Copy from Another Folder** | Duplicate existing apps across different folders with a single click without searching or browsing again. |

---

## 🏗️ Architecture & Tech Stack

```mermaid
graph TD
    A[Desktop Shortcut / User Interaction] -->|Single-Click Hook / Interceptor| B[DeskFolder Rust Core]
    B -->|Win32 Cursor & Work Area Clamping| C[Tauri Overlay Window]
    B -->|State Sync & Persistence| D[folders.json + Backup]
    B -->|Win32 SHGetFileInfoW| E[Icon Cache / PNG Extraction]
    B -->|ShellExecuteW / Detached Process| F[Target Application Launch]
    C -->|Fluent React UI + Framer Motion| G[Floating Popover UI]
    B -->|Settings & Management| H[Dashboard Window]
```

| Layer | Technology | Purpose |
|---|---|---|
| **App Framework** | [Tauri v2](https://tauri.app/) | Ultra-lightweight Rust backend with web frontend host |
| **Frontend UI** | [React 18](https://react.dev/) + [TypeScript](https://www.typescriptlang.org/) | Type-safe modular components |
| **Styling** | [Tailwind CSS 3](https://tailwindcss.com/) | Windows 11 Fluent Dark design system tokens |
| **Animations** | [Framer Motion](https://www.framer.com/motion/) | Smooth spring physics & fluid transitions |
| **Drag & Drop** | [@dnd-kit](https://dndkit.com/) | Reordering apps and dashboard group cards |
| **System Integrations** | Win32 API (`windows-rs`) | Multi-monitor DPI clamping, single-click hook, icon extraction, detached process execution |
| **Shortcut Engine** | `lnks` + Win32 Shell COM | Name-keyed `.lnk` creation with collision suffixes, target/argument verification, and safe deletion |
| **Packaging** | NSIS + WiX MSI | Branded Windows setup installer & uninstaller |

---

## 🚀 Quick Start

### Download Pre-built Installer
Download the latest **NSIS Setup Installer (`.exe`)** or **MSI Package** from [GitHub Releases](https://github.com/i-ayushsingh/Deskfolder/releases).

1. Run `DeskFolder_0.2.1_x64-setup.exe` to install.
2. Launch **DeskFolder** from your Start Menu or Desktop.
3. Click **"+" (Add New Group)** to create your first desktop folder.
4. Add your favorite apps via Start Menu search, drag-and-drop, or clipboard paste.
5. Click your new desktop folder icon anytime to open the floating popover!

---

## 🔨 Building from Source

### Prerequisites
1. **Rust** (stable 1.77.2+): [rustup.rs](https://rustup.rs/)
2. **Node.js** (20+ LTS): [nodejs.org](https://nodejs.org/)
3. **Microsoft C++ Build Tools** (Visual Studio Installer with "Desktop development with C++")
4. **WebView2 Runtime** (Preinstalled on Windows 11)

> **Requires Windows 11 build 22000+** (21H2 or later).
> Installers are **unsigned** — expect a Windows SmartScreen prompt ("More info" → "Run anyway"); verify downloads against `SHA256SUMS.txt` on the release page.
> Microsoft Store / UWP apps are not yet enumerated (Win32 apps only).

### Steps

```powershell
# 1. Clone the repository
git clone https://github.com/i-ayushsingh/Deskfolder.git
cd Deskfolder

# 2. Install dependencies
npm install

# 3. Run backend tests (28 unit tests)
cd src-tauri
cargo test
cd ..

# 4. Start in development mode (with hot-reloading)
npm run tauri:dev

# 5. Build production release and NSIS/MSI installers
npm run tauri:build
```

Installer packages are generated under `src-tauri/target/release/bundle/`:
- `nsis/DeskFolder_0.2.1_x64-setup.exe` — Branded NSIS installer with uninstaller
- `msi/DeskFolder_0.2.1_x64_en-US.msi` — Windows MSI installer

---

## 🤝 Contributing

Contributions, bug reports, and feature suggestions are welcome!
- Check out open issues on our [Issues page](https://github.com/i-ayushsingh/Deskfolder/issues).
- Read the [Contributing Guide](CONTRIBUTING.md) to set up your development environment.
- Review our [Security Policy](SECURITY.md) for vulnerability disclosures.

---

## 📄 License

This project is licensed under the [MIT License](LICENSE).

---

<div align="center">
  Crafted with ❤️ by <a href="https://github.com/i-ayushsingh">Ayush Singh</a>
</div>
