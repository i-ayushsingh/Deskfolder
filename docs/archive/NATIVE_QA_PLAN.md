# DeskFolder — Reproducible Native QA Plan

## 1. Isolated QA Build (`qa-isolation` feature — separate `target-qa`)
Production release builds **never** include `qa-isolation` (default features are empty). QA builds go strictly into `src-tauri/target-qa` so they can **never** overwrite `src-tauri/target/release/deskfolder.exe`:

```powershell
# 1. Build isolated QA binary into src-tauri/target-qa/release/deskfolder.exe
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-qa.ps1

# 2. Verify production artifact contains ZERO QA markers
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-prod-artifact.ps1

# 3. Launch QA binary against disposable directories
$env:DESKFOLDER_QA_CONFIG_DIR = "$env:TEMP\deskfolder-qa-config"
$env:DESKFOLDER_QA_DESKTOP_DIR = "$env:TEMP\deskfolder-qa-desktop"
.\src-tauri\target-qa\release\deskfolder.exe
```

When active, DeskFolder logs `[DeskFolder QA MODE] Isolated QA build active!`, titles the management window `DeskFolder [QA]`, nests icons under `$DESKFOLDER_QA_CONFIG_DIR\icons`, writes shortcuts only into `$DESKFOLDER_QA_DESKTOP_DIR`, and simulates `Start with Windows` strictly in memory.

## 2. Automated Test Suite
```powershell
npx tsc --noEmit --noUnusedLocals --noUnusedParameters
npm run build
cd src-tauri
cargo +stable-x86_64-pc-windows-msvc test --lib
cargo +stable-x86_64-pc-windows-msvc check --bins
cargo +stable-x86_64-pc-windows-msvc clippy --lib --bins
```

## 3. Live Desktop Hook Verification (Disposable Shortcuts)
Use uniquely named disposable shortcuts on the real Desktop only when verifying `WH_MOUSE_LL` interception:
1. Create a folder in DeskFolder pointing to harmless targets (`notepad.exe`, `calc.exe`, test `.bat`/`.url`).
2. Single-click → opens immediately anchored below/near the icon.
3. Double-click → opens once; no duplicate window or delayed Explorer launch.
4. Hold `Shift` + Left/Right-click → bypasses interception.
5. Toggle `Pause desktop hook` in tray → Settings reflects state; shortcuts fall back to normal CLI launch.
6. Delete disposable test folder → confirms shortcut removed and foreign shortcuts untouched.

## 4. Matrix Coverage
Verify across fixture counts `0, 1, 2, 3, 4, 5, 8, 9, 12, 30, 55`, columns `3–6`, `showHeader` on/off, `showLabels` on/off, `Default` / `Acrylic` / `Solid` / `Minimal`, Dark / Light / System themes, long/Unicode names, duplicate targets, missing targets, custom args/working dir, and all 4 monitor corners/edges.
