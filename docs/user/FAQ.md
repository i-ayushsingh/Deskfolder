# Frequently Asked Questions & Troubleshooting

### Why is DeskFolder running in the background?
DeskFolder stays lightweight in the background (with zero WebView2 windows when idle) so your desktop folder shortcuts open on a single click and taskbar folders open smoothly without cold-start delays.

### Why does the tray icon disappear when I click Close tray?
Choosing **Close tray (keep folders active)** intentionally removes the tray icon while keeping the background runtime alive so your desktop and taskbar folders remain usable. Open DeskFolder from the Start Menu or Windows Search anytime to restore the tray icon.

### Why does a desktop folder require a double-click after I quit DeskFolder completely?
When you choose **Quit DeskFolder completely**, all DeskFolder processes and hooks exit cleanly. Without a running runtime, Windows falls back to standard double-click shortcut activation, which cold-starts DeskFolder and opens the requested folder.

### Why does a taskbar folder look smaller than a desktop folder?
Taskbar-originated folders automatically use a compact flyout layout (32 px icons and tighter padding) so they feel proportional next to the Windows taskbar while sharing the exact same configuration, order, and appearance style as the desktop view.

### Why does a folder sometimes take slightly longer to open after sitting idle?
To keep idle memory low, DeskFolder keeps its floating-folder WebView2 window warm for 45 seconds after closing, then releases it. The first open after an extended idle period lazily recreates the rendering surface; consecutive opens within 45 seconds are immediate.

### What happens to my folders when I uninstall?
- Leaving **Delete application data** unchecked preserves your folder config and icon cache so reinstalling restores your folders.
- Checking **Delete application data** deletes DeskFolder's AppData folders, backups, logs, and generated desktop shortcuts.
- DeskFolder never deletes your original installed applications or unrelated desktop shortcuts.

### Why might a pinned folder remain on my taskbar after uninstalling?
Windows 11 restricts uninstallers from programmatically removing some pinned taskbar shortcuts. If DeskFolder cannot remove a pinned folder using supported Windows Shell verbs, it displays a short notice asking you to right-click that icon and choose **Unpin from taskbar**.

### How do I restore preserved folders after reinstalling?
Simply reinstall DeskFolder with the same Windows user account. DeskFolder automatically detects your preserved `%APPDATA%\com.deskfolder.desktop\folders.json` file, skips first-launch onboarding, preserves your startup preference, and lets you restore any missing desktop shortcuts via **Settings → Desktop shortcuts → Check & repair**.

### Why does Windows show a SmartScreen warning?
DeskFolder installers are currently unsigned. Windows SmartScreen displays a standard warning for unsigned executables from independent developers. You can verify file integrity by comparing `Get-FileHash <file> -Algorithm SHA256` against `SHA256SUMS.txt` on the GitHub Release page.

### What should I do if an application fails to launch?
DeskFolder keeps the floating folder open and displays the error inline instead of silently closing. Click **Repair or edit in DeskFolder** to verify the target path, working directory, or arguments.

### How do I report a bug?
Open an issue on [GitHub Issues](https://github.com/i-ayushsingh/Deskfolder/issues) with your Windows version, DeskFolder version (from **Settings → About**), and reproduction steps. If helpful, you can check the bounded local diagnostic log at `%APPDATA%\com.deskfolder.desktop\deskfolder.diag.log` (it never logs launch arguments or environment variables).
