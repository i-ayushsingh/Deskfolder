# DeskFolder v0.3.0 (Proposed Release Notes — Unpublished)

Mobile-style floating app folders for the Windows desktop — redesigned with a restrained Windows-native Quiet Fluent experience, faster adaptive floating folders, and crisp multi-resolution folder icons.

## Highlights
- **Redesigned Management Window:** Clean in-window navigation (`Folders`, `Create`, `Edit`, `Settings`), System / Dark / Light themes, Windows accent color support, multi-select installed app picker, and live side-by-side Appearance previews.
- **Uncluttered Floating Folders:** Launcher Mode opens immediately with borderless original icons and zero clutter. Use `Ctrl+F` (or just start typing while focused) to search, `Pin` to keep a folder open for the session, or `... → Edit grid` to reorder and remove entries.
- **Smart Sizing & Placement:** Small folders shrink cleanly to fit their apps; large folders scroll inside the monitor work area. Popovers place themselves cleanly `Below → Above → Right → Left` without covering your desktop shortcut.
- **Sharp Multi-Resolution Folder Icons:** Recognizable folder-tab composite `.ico` icons rendered at `16, 24, 32, 48, 64, 128, 256 px` with crisp light and dark wallpaper legibility.
- **Reliability & Data Safety:** Serialized generation-aware overlay lifecycle (eliminates topmost leaks and stale closes), faster same-folder reopening (`139 ms` median), OneDrive-redirected Desktop scanning, recovery-mode shortcut protection, and safe atomic JSON import/export.

## Requirements
- Windows 11 (x64), WebView2 Runtime `110.0.1531.0+`.
- Win32 applications and shortcuts (`.exe`, `.lnk`, `.bat`, `.cmd`, `.url`). Microsoft Store / UWP `shell:AppsFolder` enumeration is not yet included.

## Security & Integrity
Installers are **unsigned** — Windows SmartScreen may display *"More info → Run anyway"*. Always verify downloaded installers against `SHA256SUMS.txt`:
```powershell
Get-FileHash DeskFolder_*_x64-setup.exe -Algorithm SHA256
```

## Compatibility
Fully compatible with existing DeskFolder `v0.2.x` (`version: 2`) configurations.
