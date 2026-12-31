# DeskFolder Developer Guide

This document covers local setup, architecture, testing, builds, and release engineering for DeskFolder.

## Prerequisites

- **OS**: Windows 10/11 `x64` (Windows 11 21H2 / build `22000+` primary target)
- **Rust**: stable MSVC toolchain (`x86_64-pc-windows-msvc`, 1.77.2+)
- **Node.js**: 20+ LTS (`npm`)
- **MSVC Build Tools**: Visual Studio C++ Build Tools (*Desktop development with C++*)
- **WebView2 Runtime**: Preinstalled on Windows 11 (`>= 110.0.1531.0`)

## Repository Structure

```
src/                  React 18 + TypeScript + Zustand frontend
  components/         Dashboard, FolderEditorView, AddAppDialog, AppearanceSection, SettingsView, Overlay
  lib/                Tauri IPC bridge, Zustand store, theme store, shared geometry mirror
src-tauri/            Rust + Tauri v2 backend & Win32 integration
  src/                hook.rs, state.rs, monitor.rs, shortcut.rs, icons.rs, launcher.rs, config.rs, system.rs, tray.rs, commands.rs
  windows/hooks.nsh   NSIS preinstall/preuninstall/postuninstall lifecycle hooks
  capabilities/       Least-privilege Tauri v2 capability definition
assets/branding/      Approved logo exports, multi-res ICO, social preview & release cover
assets/screenshots/   Public v0.3.0 screenshots used by README
docs/user/            User guide and FAQ / troubleshooting
docs/development/     Technical & architecture documentation
docs/design/          Design system tokens and visual guidelines
docs/archive/         Historical planning docs, audits, and superseded screenshots
```

## Architecture Overview

- **Single executable** (`DeskFolder.exe`): hosts the lightweight Rust background runtime, native Win32 hooks, system tray, and lazily created WebView2 windows (`"main"` and `"overlay"`).
- **Desktop & taskbar integration (`hook.rs`, `monitor.rs`, `shortcut.rs`)**:
  - `WH_MOUSE_LL` uses zero-allocation stack-buffer class checks and a precomputed `Arc<HookCache>` refreshed off-thread on a dedicated STA thread (never runs COM on the hook thread).
  - Right-click `WM_RBUTTONDOWN`/`WM_RBUTTONUP` are tracked independently and suppressed as a matched pair to avoid Explorer menu conflicts and state leaks.
  - `EVENT_SYSTEM_FOREGROUND` automatically dismisses visible floating folders when another window becomes foreground.
  - Taskbar activation tracks `Shell_TrayWnd`/`Shell_SecondaryTrayWnd` clicks, anchors compact flyouts (`density: "compact"`) adjacent to the taskbar edge, and stamps each `.lnk` with a deterministic `PKEY_AppUserModel_ID` (`com.deskfolder.desktop.folder.<folder_id>`).
- **WebView2 lifecycle (`state.rs`)**:
  - Neither `"main"` nor `"overlay"` is eagerly spawned in `tauri.conf.json`.
  - Background autostart (`--background`) and post-onboarding normal launches run with **0 WebView2 processes**.
  - `"overlay"` uses lazy creation + a dormant `Condvar`-parked **45-second idle reaper** thread so rapid consecutive opens stay warm and extended idle returns to 0 WebView2 children.
- **Configuration (`config.rs`, `models.rs`)**:
  - Schema v2 JSON stored at `%APPDATA%\com.deskfolder.desktop\folders.json`.
  - Atomic write-through via same-directory temp file + `sync_all()` + `MoveFileExW` with bounded sharing-lock retry.
  - Keeps `.bak` backup, rejects future schema versions, sanitizes bounds/oversized icon payloads (`<= 512 KB`), and bounds `.corrupt.*` archives to `5` files.
  - Bounded local diagnostic log at `deskfolder.diag.log` (`64 KB` max + single `.old` rotation).
- **Icons (`icons.rs`)**:
  - Bounded 256-entry in-memory data-URL cache + disk cache (`$APPDATA/icons`), throttled pruning (every 25 extractions), and multi-resolution 7-frame `.ico` generation (`16, 24, 32, 48, 64, 128, 256`).
- **Uninstall cleanup (`windows/hooks.nsh`, `shortcut.rs`)**:
  - On full uninstall (`$UpdateMode <> 1`), runs `deskfolder.exe --quit` then `deskfolder.exe --cleanup-uninstall` **before** app data is deleted.
  - Deletes verified DeskFolder-owned folder shortcuts across `FOLDERID_Desktop`, `%USERPROFILE%\Desktop`, and `%PUBLIC%\Desktop`, attempts supported shell unpinning for owned taskbar pins, and exits with code `42` to trigger a manual-unpin notice if Windows blocks removal.

## Common Commands

```powershell
# Install dependencies
npm ci

# Type-check and build frontend
npm run build

# Run Rust unit & integration tests (MSVC toolchain)
cd src-tauri
cargo +stable-x86_64-pc-windows-msvc test --lib

# Static analysis
cargo +stable-x86_64-pc-windows-msvc clippy --lib --no-deps

# Production build + NSIS installer
cd ..
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-msvc'
npx tauri build --bundles nsis -- --locked
```

## Isolated QA Builds

The `qa-isolation` Cargo feature enables `DESKFOLDER_QA_CONFIG_DIR` / `DESKFOLDER_QA_DESKTOP_DIR` redirection and simulates Windows autostart without touching `HKCU\...\Run`. Production releases must never enable `qa-isolation` and should be verified against `scripts/verify-prod-artifact.ps1`.
