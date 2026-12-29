// ============================================================
// DeskFolder — Windows System Integration & Accent Reader
// ============================================================
//
// Reads Windows 11 DWM registry settings to detect user accent colors
// and system appearance preferences.

/// Read user's Windows 11 accent color from registry (HKCU\Software\Microsoft\Windows\DWM\AccentColor).
pub fn get_system_accent_color() -> String {
    #[cfg(windows)]
    {
        use windows::core::w;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
            REG_DWORD,
        };

        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\DWM"),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_ok()
            {
                let mut value: u32 = 0;
                let mut size = std::mem::size_of::<u32>() as u32;
                let mut val_type = REG_DWORD;
                let res = RegQueryValueExW(
                    hkey,
                    w!("AccentColor"),
                    None,
                    Some(&mut val_type),
                    Some(&mut value as *mut u32 as *mut _),
                    Some(&mut size),
                );
                let _ = RegCloseKey(hkey);

                if res.is_ok() {
                    // Registry AccentColor format is 0xAABBGGRR
                    let r = value & 0xFF;
                    let g = (value >> 8) & 0xFF;
                    let b = (value >> 16) & 0xFF;
                    return format!("#{:02x}{:02x}{:02x}", r, g, b);
                }
            }
        }
    }

    // Default Fluent Blue fallback
    "#0078d4".to_string()
}

/// Check whether DeskFolder is registered to start automatically at Windows sign-in
/// (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\DeskFolder`).
/// Default is OFF — nothing is written until the user explicitly enables it.
pub fn get_autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        use windows::core::w;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
            REG_VALUE_TYPE,
        };

        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_ok()
            {
                let mut val_type = REG_VALUE_TYPE(0);
                let mut size: u32 = 0;
                let res = RegQueryValueExW(
                    hkey,
                    w!("DeskFolder"),
                    None,
                    Some(&mut val_type),
                    None,
                    Some(&mut size),
                );
                let _ = RegCloseKey(hkey);
                return res.is_ok() && size > 0;
            }
        }
    }
    false
}

/// Enable or disable DeskFolder autostart at Windows sign-in (starts with `--background`).
pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::w;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
            KEY_SET_VALUE, REG_SZ,
        };

        unsafe {
            let mut hkey = HKEY::default();
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
            .ok()
            .map_err(|e| format!("Failed to open Run registry key: {}", e))?;

            let result = if enabled {
                let exe = match std::env::current_exe() {
                    Ok(p) => p,
                    Err(e) => {
                        let _ = RegCloseKey(hkey);
                        return Err(format!("Failed to resolve exe path: {}", e));
                    }
                };
                let cmd = format!("\"{}\" --background", exe.display());
                let wide: Vec<u16> = std::ffi::OsStr::new(&cmd)
                    .encode_wide()
                    .chain(Some(0))
                    .collect();
                let byte_slice = std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * std::mem::size_of::<u16>(),
                );
                RegSetValueExW(hkey, w!("DeskFolder"), 0, REG_SZ, Some(byte_slice))
                    .ok()
                    .map_err(|e| format!("Failed to write Run registry value: {}", e))
            } else {
                // Deleting a missing value is harmless (treat as already disabled).
                let _ = RegDeleteValueW(hkey, w!("DeskFolder"));
                Ok(())
            };

            let _ = RegCloseKey(hkey);
            result
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("Autostart is only supported on Windows".to_string())
    }
}

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::AppHandle;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledAppEntry {
    pub name: String,
    pub path: String,
    pub icon: Option<String>,
}

/// Count of entries skipped for exceeding max scan depth (telemetry via eprintln).
static SKIPPED_DEEP_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Scan Windows Start Menu and Desktop shortcuts for installed applications with extracted icons.
/// Also parses `.url` internet shortcuts and reads registry App Paths entries.
/// NOTE (v0.2.0): UWP/Store apps are NOT enumerated — document gap, manual .exe add only.
pub fn scan_installed_apps(app: &AppHandle) -> Vec<InstalledAppEntry> {
    let mut results: Vec<InstalledAppEntry> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    let mut search_roots: Vec<PathBuf> = Vec::new();

    // 1. ProgramData Start Menu
    if let Ok(program_data) = std::env::var("ProgramData") {
        let p = PathBuf::from(program_data).join("Microsoft").join("Windows").join("Start Menu").join("Programs");
        if p.exists() {
            search_roots.push(p);
        }
    }

    // 2. User AppData Start Menu
    if let Ok(app_data) = std::env::var("APPDATA") {
        let p = PathBuf::from(app_data).join("Microsoft").join("Windows").join("Start Menu").join("Programs");
        if p.exists() {
            search_roots.push(p);
        }
    }

    // 3. Desktop Shortcuts (User & Public)
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(user_profile).join("Desktop");
        if p.exists() {
            search_roots.push(p);
        }
    }
    if let Ok(public_dir) = std::env::var("PUBLIC") {
        let p = PathBuf::from(public_dir).join("Desktop");
        if p.exists() {
            search_roots.push(p);
        }
    }

    for root in search_roots {
        collect_lnk_files(app, &root, 0, &mut results, &mut seen_paths);
    }

    collect_app_paths(app, &mut results, &mut seen_paths);

    // Sort alphabetically by name
    results.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    results
}

/// Whole-word junk check: split stem on non-alphanumeric and match exact tokens
/// (so "DevTools"/"Helper" survive), plus prefix match for uninstall* and
/// phrase match for "release notes"/"web site".
fn is_junk_shortcut(lower_stem: &str) -> bool {
    let s = lower_stem.trim();
    if s == "deskfolder" {
        return true;
    }
    if s.starts_with("uninstall") || s.starts_with("install ") {
        return true;
    }
    if s.contains("release notes") || s.contains("web site") {
        return true;
    }
    const BLOCK: &[&str] = &[
        "uninstall",
        "uninstaller",
        "remove",
        "documentation",
        "documents",
        "help",
        "readme",
        "license",
        "website",
        "manual",
        "guide",
        "guides",
        "tools",
        "feedback",
        "diagnostic",
        "diagnostics",
    ];
    s.split(|c: char| !c.is_alphanumeric())
        .any(|tok| !tok.is_empty() && BLOCK.contains(&tok))
}

/// Parse a `.url` internet-shortcut file (INI format) and return the `URL=` value.
fn parse_url_file(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    for line in content.lines() {
        let t = line.trim();
        if t.len() > 4 && t[..4].eq_ignore_ascii_case("url=") {
            let url = t[4..].trim().trim_matches('"').trim();
            if !url.is_empty() {
                return Some(url.to_string());
            }
        }
    }
    None
}

fn push_entry(
    app: &AppHandle,
    results: &mut Vec<InstalledAppEntry>,
    seen_paths: &mut HashSet<String>,
    name: &str,
    target_str: String,
    icon_source_path: &str,
) {
    if seen_paths.contains(&target_str) {
        return;
    }
    seen_paths.insert(target_str.clone());
    // Best-effort icon; .url targets / missing files yield None.
    let icon = crate::icons::extract_icon(app, icon_source_path).ok();
    results.push(InstalledAppEntry {
        name: name.to_string(),
        path: target_str,
        icon,
    });
}

fn collect_lnk_files(
    app: &AppHandle,
    dir: &Path,
    depth: usize,
    results: &mut Vec<InstalledAppEntry>,
    seen_paths: &mut HashSet<String>,
) {
    if depth > 4 {
        let n = SKIPPED_DEEP_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
        eprintln!(
            "[DeskFolder] scan skipped deep entry (depth>4): {} (total skipped: {})",
            dir.display(),
            n
        );
        return;
    }

    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_lnk_files(app, &p, depth + 1, results, seen_paths);
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            let is_lnk = ext.eq_ignore_ascii_case("lnk");
            let is_url = ext.eq_ignore_ascii_case("url");
            if !is_lnk && !is_url {
                continue;
            }
            let file_stem = match p.file_stem().and_then(|s| s.to_str()) {
                Some(s) => s.trim(),
                None => continue,
            };

            let lower_stem = file_stem.to_lowercase();

            // Filter out junk / uninstaller / documentation shortcuts (whole-word match)
            if is_junk_shortcut(&lower_stem) {
                continue;
            }

            let lnk_path_str = p.to_string_lossy().to_string();
            if seen_paths.contains(&lnk_path_str) {
                continue;
            }

            if is_url {
                // `.url` internet shortcut: path = URL string.
                if let Some(url) = parse_url_file(&p) {
                    if url.starts_with("http://") || url.starts_with("https://") {
                        seen_paths.insert(lnk_path_str.clone());
                        push_entry(app, results, seen_paths, file_stem, url, &lnk_path_str);
                    }
                }
                continue;
            }

            // Check shortcut target (Windows): prefer resolved exe path.
            #[cfg(windows)]
            if let Some(target) = crate::icons::resolve_shortcut_target(&p) {
                if target.is_dir() {
                    continue;
                }
                if let Some(target_ext) = target.extension().and_then(|e| e.to_str()) {
                    let t_ext = target_ext.to_lowercase();
                    if t_ext == "pdf" || t_ext == "txt" || t_ext == "doc" || t_ext == "docx" || t_ext == "html" || t_ext == "htm" || t_ext == "chm" {
                        continue;
                    }
                }

                let target_str = target.to_string_lossy().to_string();
                let target_lower = target_str.to_lowercase();

                if target_lower.contains("deskfolder.exe") || target_lower.contains("uninstall.exe") {
                    continue;
                }

                seen_paths.insert(lnk_path_str.clone());
                // Target-path dedup only (no name-stem dedup so "Tools" vs "DevTools" coexist).
                push_entry(app, results, seen_paths, file_stem, target_str, &lnk_path_str);
                continue;
            }

            // Fallback: list the .lnk itself (non-Windows, or unresolvable target).
            // push_entry dedups + inserts, so no pre-insert here.
            push_entry(
                app,
                results,
                seen_paths,
                file_stem,
                lnk_path_str.clone(),
                &lnk_path_str,
            );
        }
    }
}

/// Read `SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\*.exe` default
/// values (HKLM + HKCU); include entries whose file exists. No-op off Windows.
#[cfg(windows)]
fn collect_app_paths(
    app: &AppHandle,
    results: &mut Vec<InstalledAppEntry>,
    seen_paths: &mut HashSet<String>,
) {
    use windows::core::{w, PWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY,
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE,
    };

    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                hive,
                w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths"),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                continue;
            }

            let mut index = 0u32;
            loop {
                let mut name_buf = [0u16; 260];
                let mut name_len = name_buf.len() as u32;
                let r = RegEnumKeyExW(
                    hkey,
                    index,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                );
                if r.is_err() {
                    break;
                }
                index += 1;
                let sub = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if !sub.to_lowercase().ends_with(".exe") {
                    continue;
                }

                let mut hsub = HKEY::default();
                let sub_w: Vec<u16> =
                    format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{}", sub)
                        .encode_utf16()
                        .chain(Some(0))
                        .collect();
                if RegOpenKeyExW(
                    hive,
                    windows::core::PCWSTR::from_raw(sub_w.as_ptr()),
                    0,
                    KEY_READ,
                    &mut hsub,
                )
                .is_err()
                {
                    continue;
                }

                // Default value (unnamed) holds the full exe path.
                let mut val_buf = [0u16; 1024];
                let mut val_size = (val_buf.len() * 2) as u32;
                let mut val_type = REG_VALUE_TYPE::default();
                let ok = RegQueryValueExW(
                    hsub,
                    None,
                    None,
                    Some(&mut val_type),
                    Some(val_buf.as_mut_ptr() as *mut _),
                    Some(&mut val_size),
                )
                .is_ok();
                let _ = RegCloseKey(hsub);
                if !ok {
                    continue;
                }
                let wlen = (val_size as usize / 2).min(val_buf.len());
                let exe = String::from_utf16_lossy(&val_buf[..wlen])
                    .trim_matches('\0')
                    .trim()
                    .trim_matches('"')
                    .trim()
                    .to_string();
                if exe.is_empty() || exe.contains('%') {
                    continue; // unexpanded env var; skip without new dep
                }
                let exe_path = Path::new(&exe);
                if !exe_path.is_file() {
                    continue;
                }
                let stem = exe_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&sub);
                if seen_paths.contains(&exe) {
                    continue;
                }
                let icon_src = exe_path.to_string_lossy().to_string();
                push_entry(app, results, seen_paths, stem.trim(), exe.clone(), &icon_src);
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

#[cfg(not(windows))]
fn collect_app_paths(
    _app: &AppHandle,
    _results: &mut Vec<InstalledAppEntry>,
    _seen_paths: &mut HashSet<String>,
) {
}
