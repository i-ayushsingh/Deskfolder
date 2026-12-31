# DeskFolder User Guide

Welcome to **DeskFolder** — a lightweight Windows utility that organizes your applications into clean floating folders accessible from your desktop or taskbar.

---

## First Launch

The first time you open DeskFolder normally after installation:

1. The **DeskFolder management window** opens automatically so you can create your first folder.
2. **Start with Windows** is enabled by default for fresh installations so DeskFolder runs quietly in the system tray after sign-in. You can turn this off anytime in **Settings**.
3. On subsequent normal launches (from the Start Menu, Windows Search, or shortcut), DeskFolder starts or restores the system tray icon without opening the management window.

---

## Creating & Editing Folders

1. Click **New folder** in the management window (or press `Ctrl+N`).
2. Enter a clear folder name.
3. Under **Applications**, add apps using:
   - **Installed apps list** (Start Menu, Desktop, and App Paths, with a toggle to show system utilities).
   - **Custom application form** (`.exe`, `.lnk`, `.bat`, `.cmd`, or `.url` targets, optional arguments, and working directory).
   - **Drag and drop** directly from File Explorer.
4. Drag rows to reorder applications (or use keyboard/context-menu controls).
5. Click **Save** (`Ctrl+S`). DeskFolder generates a multi-resolution composite folder icon and places the shortcut on your desktop.

---

## Desktop Folders

- **Single-click** (when DeskFolder's background runtime is active) opens the floating folder beside its desktop icon.
- **Double-click** launches DeskFolder and opens the folder even if DeskFolder was completely quit.
- **Right-click** opens DeskFolder's custom folder menu (*Open folder*, *Add application…*, *Edit folder*, *Delete folder*).
- Hold **Shift** while left- or right-clicking to bypass DeskFolder's desktop hook and use standard Windows behavior.

---

## Taskbar Folders

You can pin any DeskFolder folder shortcut to the Windows taskbar:

1. Right-click your DeskFolder shortcut on the desktop (hold **Shift** while right-clicking to see Windows' native menu).
2. Choose **Pin to taskbar** (on Windows 11, you may need **Show more options → Pin to taskbar**).
3. Click the pinned icon on the taskbar to open a **compact taskbar flyout** directly above it, even while other apps are maximized.
4. Click the same pinned icon again, click outside, press `Esc`, or launch an app to dismiss it.

Each folder carries its own stable Windows AppUserModelID so multiple folders can be pinned independently without grouping into the main DeskFolder window.

> **Note:** DeskFolder never automatically pins or unpins items on your taskbar.

---

## Floating Folder Controls

- **Header**: Folder name on the left; **Search**, **Overflow menu (`⋯`)**, and **Close (`×`)** on the right.
- **Overflow menu (`⋯`)**:
  - **Add application…** — opens the management window directly to that folder's editor and Add Applications dialog.
  - **Edit grid** — lets you drag to reorder or remove apps right inside the floating folder.
  - **Close** — dismisses the floating folder (`Esc`).
- **Dismissal**: Floating folders are temporary surfaces and automatically dismiss when you click outside, switch applications (`Alt+Tab`), press `Esc`, click **Close**, or successfully launch an app.

---

## Appearance & Themes

Open any folder's **Appearance** tab to customize:

- **Desktop icon grid**: `2×2` (4 icons) or `3×3` (9 icons).
- **Columns**: 3, 4, 5, or 6 columns.
- **Surface style**: `Default`, `Acrylic`, `Solid`, or `Minimal`.
- **Application order**: `Manual`, `Recent`, or `A–Z`.
- **Show folder header** and **Show application labels** toggles.

Global settings in **Settings** (`Ctrl+,`) include:

- **Start with Windows** (on by default for fresh installs).
- **Open desktop folders with one click** (desktop hook toggle, also available in the tray menu as **Pause desktop hook**).
- **Theme**: `System default`, `Dark`, or `Light`.
- **Reduce motion**.
- **Configuration backup** (Export / Import JSON).
- **Desktop shortcuts** (Check & repair).
- **Installed applications** (Rescan).

Taskbar folders automatically use a compact presentation density while sharing the exact same folder configuration and appearance preferences.

---

## Background & System Tray Lifecycle

DeskFolder separates three states clearly:

| Action | Result |
|---|---|
| **Close management window (`×`)** | Hides the management window. Tray icon, background runtime, and desktop/taskbar folders stay active. |
| **Close tray (keep folders active)** | Hides/closes windows and removes the tray icon. Background runtime remains active so desktop and taskbar folders continue opening with one click. Relaunch DeskFolder from Start Menu anytime to bring the tray icon back. |
| **Quit DeskFolder completely** | Removes the tray icon, unregisters hooks, closes all windows, and exits completely. Double-clicking a desktop folder shortcut starts DeskFolder again. |

---

## Uninstallation

Uninstall DeskFolder from **Windows Settings → Apps → Installed apps → DeskFolder**.

- **Preserve application data (default unchecked)**: Removes generated desktop folder shortcuts, startup registration, and program files while keeping your saved folder configuration and icon cache under `%APPDATA%\com.deskfolder.desktop` so reinstalling restores your folders.
- **Delete application data (checkbox checked)**: Removes your configuration, icon caches, diagnostic logs, backups, startup registration, and generated desktop folder shortcuts.
- **Taskbar pins**: DeskFolder attempts supported Windows shell unpinning for owned folder shortcuts. Because Windows 11 may restrict programmatic removal of pinned taskbar items, if any remain you will see a brief notice to right-click the icon and choose **Unpin from taskbar**.
