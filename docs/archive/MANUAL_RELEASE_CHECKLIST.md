# DeskFolder — Manual Release Verification Checklist

Run these quick checks on Windows 11 before tagging `v0.3.0`. No source-code inspection needed.

## A. Optional: Restore `App Group` shortcut
1. Open DeskFolder → **Folders**. Note `App Group` shows **Shortcut missing** (the original `.lnk` is currently in your Recycle Bin).
2. Click **Repair** (or restore `App Group.lnk` from Recycle Bin) to verify the updated 7-resolution folder-tab composite icon renders cleanly on your desktop.

## B. Desktop Single-Click & Hook Verification (Disposable Folder)
3. Click **+ New folder**, name it `QA Test`, add `Notepad` and `Calculator` (or a harmless app), and click **Save**.
4. Confirm `QA Test.lnk` appears on your Desktop with the folder-tab composite icon.
5. **Single-click** `QA Test.lnk` → confirm the floating folder opens right near the icon (no duplicate window).
6. **Double-click** `QA Test.lnk` → confirm it still opens **once** without spawning a second window.
7. **Hold Shift + Left-click** `QA Test.lnk` → confirm DeskFolder bypasses single-click interception (normal Windows selection).
8. **Right-click** `QA Test.lnk` → confirm the DeskFolder menu (`Open folder`, `Add application…`, `Edit folder`, `Delete folder`) opens cleanly.
9. Right-click the DeskFolder system tray icon → toggle **Pause desktop hook** → open DeskFolder **Settings → General** and confirm the toggle reflects paused state. Confirm clicking `QA Test.lnk` still falls back to launching normally. Unpause afterward.

## C. Launching, Pinning, Search & Edit Mode
10. Open `QA Test`, click `Notepad` → confirm `Notepad` launches and the unpinned folder closes automatically.
11. Reopen `QA Test`, click the **Pin** icon → click outside on the desktop → confirm the folder stays open. Launch `Notepad` → confirm it stays open. Click **Unpin** → click outside → confirm it closes.
12. Open `QA Test`, press `Ctrl+F`, type `note` → confirm filtering works, press `Esc` three times → clears search, closes search, then closes the folder.
13. Open `QA Test` → `...` → **Edit grid** → confirm the editing strip appears, clicking an app does **not** launch it, drag to reorder or press `Alt+Arrow`, click **Done**, then reopen to confirm order persisted.
14. Open `QA Test` → right-click an app → **Remove from folder** → confirm it disappears from the folder while the real application remains installed.

## D. Light Theme & Management Workflow
15. In **Settings → Appearance**, switch to **Light** → confirm both the Dashboard and an open floating folder switch cleanly to Light theme. Switch back to **System** or **Dark**.
16. Create a duplicate of `QA Test` (`... → Duplicate folder`), edit its name/appearance, confirm the icon updates, then delete both disposable folders (`QA Test` and its copy) and confirm their Desktop shortcuts are removed cleanly while your real shortcuts remain untouched.

## E. Clean-Machine Installer Check (VM / Windows Sandbox)
17. In a disposable VM or Windows Sandbox, run `DeskFolder_0.2.1_x64-setup.exe` (accepting the expected unsigned SmartScreen prompt), launch from Start Menu, create one folder, verify launching an app, uninstall, and confirm behavior matches documented retention policy.
