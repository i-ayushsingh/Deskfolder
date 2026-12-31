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

#[cfg(feature = "qa-isolation")]
static QA_AUTOSTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Check whether DeskFolder is registered to start automatically at Windows sign-in
/// (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\DeskFolder`).
/// Default is OFF — nothing is written until the user explicitly enables it.
/// Under `--features qa-isolation`, reads an in-memory simulated flag instead.
pub fn get_autostart_enabled() -> bool {
    #[cfg(feature = "qa-isolation")]
    {
        QA_AUTOSTART.load(std::sync::atomic::Ordering::SeqCst)
    }
    #[cfg(not(feature = "qa-isolation"))]
    {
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
}

/// Enable or disable DeskFolder autostart at Windows sign-in (starts with `--background`).
/// Under `--features qa-isolation`, mutates an in-memory simulated flag without touching HKCU.
pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(feature = "qa-isolation")]
    {
        QA_AUTOSTART.store(enabled, std::sync::atomic::Ordering::SeqCst);
        eprintln!("[DeskFolder QA MODE] Simulated autostart={}", enabled);
        return Ok(());
    }
    #[cfg(all(windows, not(feature = "qa-isolation")))]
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
    #[cfg(all(not(windows), not(feature = "qa-isolation")))]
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
    /// Discovery category: "app" (everyday user application) or "system" (OS/SDK/admin utility or 32-bit duplicate).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// Count of entries skipped for exceeding max scan depth (telemetry via eprintln).
static SKIPPED_DEEP_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Case- and separator-normalized path key for reliable deduplication across Start Menu and App Paths.
pub fn normalize_dedup_path(path: &str) -> String {
    path.trim().replace('/', "\\").to_ascii_lowercase()
}

/// Extensions that are never direct interactive applications in the picker.
pub fn is_non_launchable_extension(ext: &str) -> bool {
    matches!(
        ext.trim().to_ascii_lowercase().as_str(),
        "dll"
            | "sys"
            | "ocx"
            | "drv"
            | "msi"
            | "msp"
            | "cab"
            | "inf"
            | "ini"
            | "log"
            | "tmp"
            | "dat"
            | "pdf"
            | "txt"
            | "doc"
            | "docx"
            | "rtf"
            | "md"
            | "html"
            | "htm"
            | "chm"
            | "xml"
            | "json"
    )
}

/// Conservative filter for uninstallers, self-binaries, OEM promotional links,
/// and non-interactive background update/IPC host binaries.
pub fn is_excluded_target(target_path: &str) -> bool {
    let norm = normalize_dedup_path(target_path);
    if norm.is_empty() {
        return true;
    }
    if norm.contains("\\online services\\") {
        return true;
    }
    let file_name = Path::new(&norm)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if file_name.is_empty() {
        return false;
    }
    if file_name == "deskfolder.exe"
        || file_name == "uninstall.exe"
        || file_name == "uninst.exe"
        || file_name == "setup.exe"
        || file_name == "install.exe"
        || (file_name.starts_with("unins") && file_name.ends_with(".exe"))
    {
        return true;
    }
    if file_name.contains("nativemessagehost")
        || file_name.contains("childsession.service.host")
        || matches!(
            file_name,
            "ms-teamsupdate.exe"
                | "onedrivefilelauncher.exe"
                | "windowspackagemanagerserver.exe"
                | "xboxpcappadminserver.exe"
                | "licensemanagershellext.exe"
                | "sdxhelper.exe"
                | "msoadfsb.exe"
                | "msoasb.exe"
                | "msoxmled.exe"
                | "skypeserver.exe"
                | "iediagcmd.exe"
                | "iediag.exe"
                | "wabmig.exe"
                | "cmmgr32.exe"
                | "table30.exe"
        )
    {
        return true;
    }
    false
}

/// Classify a discovered entry into `"app"` (primary user application) or
/// `"system"` (administrative, SDK, accessibility, installer, or OS system utility).
/// Nothing legitimate is discarded — `"system"` entries remain accessible via the picker toggle.
pub fn classify_entry_category(
    display_name: &str,
    shortcut_path: Option<&str>,
    target_path: &str,
) -> &'static str {
    let name_lower = display_name.trim().to_ascii_lowercase();
    if name_lower == "administrative tools"
        || name_lower.ends_with(" installer")
        || name_lower.ends_with(" setup")
    {
        return "system";
    }

    if let Some(sc) = shortcut_path {
        let sc_norm = normalize_dedup_path(sc);
        if sc_norm.contains("\\administrative tools\\")
            || sc_norm.contains("\\system tools\\")
            || sc_norm.contains("\\windows kits\\")
            || sc_norm.contains("\\accessibility\\")
            || sc_norm.contains("\\maintenance\\")
            || sc_norm.contains("\\visual studio tools\\")
        {
            return "system";
        }
    }

    let target_norm = normalize_dedup_path(target_path);
    if target_norm.contains("\\windows\\system32\\") || target_norm.contains("\\windows\\syswow64\\")
    {
        let file_name = Path::new(&target_norm)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let is_everyday_app = matches!(
            file_name,
            "notepad.exe"
                | "mspaint.exe"
                | "calc.exe"
                | "snippingtool.exe"
                | "mstsc.exe"
                | "explorer.exe"
        );
        if !is_everyday_app {
            return "system";
        }
    }

    "app"
}

fn strip_arch_suffix(name: &str) -> (String, Option<&'static str>) {
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    for suffix in [" (x86)", " (32-bit)", " (wow)", " (wow64)"] {
        if lower.ends_with(suffix) {
            let base = trimmed[..trimmed.len() - suffix.len()].trim().to_ascii_lowercase();
            return (base, Some("32"));
        }
    }
    for suffix in [" (x64)", " (64-bit)", " (amd64)"] {
        if lower.ends_with(suffix) {
            let base = trimmed[..trimmed.len() - suffix.len()].trim().to_ascii_lowercase();
            return (base, Some("64"));
        }
    }
    (lower, None)
}

/// Demote 32-bit / WOW64 duplicate entries to `"system"` category when a matching
/// 64-bit or primary counterpart is already discovered.
pub fn demote_architecture_duplicates(entries: &mut [InstalledAppEntry]) {
    let mut system32_exes: HashSet<String> = HashSet::new();
    let mut primary_bases: HashSet<String> = HashSet::new();

    for entry in entries.iter() {
        let norm = normalize_dedup_path(&entry.path);
        if norm.contains("\\windows\\system32\\") {
            if let Some(fname) = Path::new(&norm).file_name().and_then(|s| s.to_str()) {
                system32_exes.insert(fname.to_string());
            }
        }
        let (base, arch) = strip_arch_suffix(&entry.name);
        if arch != Some("32") && !base.is_empty() {
            primary_bases.insert(base);
        }
    }

    for entry in entries.iter_mut() {
        let norm = normalize_dedup_path(&entry.path);
        let is_syswow_dup = if norm.contains("\\windows\\syswow64\\") {
            Path::new(&norm)
                .file_name()
                .and_then(|s| s.to_str())
                .map(|f| system32_exes.contains(f))
                .unwrap_or(false)
        } else {
            false
        };

        let (base, arch) = strip_arch_suffix(&entry.name);
        let is_name_32_dup = arch == Some("32") && primary_bases.contains(&base);

        if is_syswow_dup || is_name_32_dup {
            entry.category = Some("system".to_string());
        }
    }
}

/// Conservatively format a raw executable filename stem when no `.lnk` display
/// name or PE `FileDescription` metadata is available (e.g. `SnippingTool` -> `Snipping Tool`).
pub fn humanize_exe_stem(stem: &str) -> String {
    let trimmed = stem.trim();
    if trimmed.is_empty() {
        return "Application".to_string();
    }
    // Split CamelCase boundaries gently (e.g. SnippingTool -> Snipping Tool) without breaking acronyms like VSCode or PowerShell.
    let mut out = String::with_capacity(trimmed.len() + 4);
    let chars: Vec<char> = trimmed.chars().collect();
    for i in 0..chars.len() {
        let c = chars[i];
        if i > 0 {
            let prev = chars[i - 1];
            let next_is_lower = chars.get(i + 1).map(|n| n.is_ascii_lowercase()).unwrap_or(false);
            if c.is_ascii_uppercase() && prev.is_ascii_lowercase() && next_is_lower {
                // Keep well-known brand CamelCase compounds intact.
                let lower = trimmed.to_ascii_lowercase();
                if lower != "powershell" && lower != "onenote" && lower != "powerpoint" && lower != "onedrive" && lower != "bitwarden" && lower != "gitoutbox" && lower != "diffpeek" && lower != "opencode" && lower != "yourctrl" && lower != "deskfolder" {
                    out.push(' ');
                }
            }
        }
        out.push(c);
    }
    out
}

/// Read trustworthy `FileDescription` (or `ProductName`) from a Windows PE executable's
/// embedded version info block. Returns `None` if unavailable or unhelpful.
pub fn read_pe_friendly_name(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
        };

        if !path.is_file() {
            return None;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !ext.eq_ignore_ascii_case("exe") {
            return None;
        }

        let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let mut handle = 0u32;
            let size = GetFileVersionInfoSizeW(PCWSTR::from_raw(wide_path.as_ptr()), Some(&mut handle));
            if size == 0 || size > 4 * 1024 * 1024 {
                return None;
            }
            let mut buffer = vec![0u8; size as usize];
            if GetFileVersionInfoW(
                PCWSTR::from_raw(wide_path.as_ptr()),
                handle,
                size,
                buffer.as_mut_ptr() as *mut _,
            )
            .is_err()
            {
                return None;
            }

            // Collect candidate (lang, codepage) pairs from \VarFileInfo\Translation plus common defaults.
            let mut lang_pairs: Vec<(u16, u16)> = Vec::new();
            let trans_sub: Vec<u16> = "\\VarFileInfo\\Translation"
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let mut trans_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut trans_len = 0u32;
            if VerQueryValueW(
                buffer.as_ptr() as *const _,
                PCWSTR::from_raw(trans_sub.as_ptr()),
                &mut trans_ptr,
                &mut trans_len,
            )
            .as_bool()
                && !trans_ptr.is_null()
                && trans_len >= 4
            {
                let count = (trans_len as usize) / 4;
                let slice = std::slice::from_raw_parts(trans_ptr as *const u16, count * 2);
                for chunk in slice.chunks_exact(2) {
                    lang_pairs.push((chunk[0], chunk[1]));
                }
            }
            for fallback in [(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0409, 0x0000), (0x0000, 0x04B0)]
            {
                if !lang_pairs.contains(&fallback) {
                    lang_pairs.push(fallback);
                }
            }

            for field in ["FileDescription", "ProductName"] {
                for &(lang, cp) in &lang_pairs {
                    let query = format!("\\StringFileInfo\\{:04x}{:04x}\\{}", lang, cp, field);
                    let query_w: Vec<u16> = query.encode_utf16().chain(Some(0)).collect();
                    let mut val_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                    let mut val_len = 0u32;
                    if VerQueryValueW(
                        buffer.as_ptr() as *const _,
                        PCWSTR::from_raw(query_w.as_ptr()),
                        &mut val_ptr,
                        &mut val_len,
                    )
                    .as_bool()
                        && !val_ptr.is_null()
                        && val_len > 0
                    {
                        let u16_slice =
                            std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize);
                        let nul_pos = u16_slice
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(u16_slice.len());
                        let raw = String::from_utf16_lossy(&u16_slice[..nul_pos])
                            .trim()
                            .to_string();
                        if let Some(cleaned) = sanitize_pe_description(&raw) {
                            return Some(cleaned);
                        }
                    }
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

pub fn sanitize_pe_description(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 2 || trimmed.len() > 80 {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(".exe") || lower.ends_with(".dll") {
        return None;
    }
    // Strip redundant trailing " Application" when prefix is already descriptive (e.g. "Microsoft Word Application").
    if let Some(stripped) = trimmed.strip_suffix(" Application") {
        let s = stripped.trim();
        if s.len() >= 4 {
            return Some(s.to_string());
        }
    }
    Some(trimmed.to_string())
}

/// Derive a clean human-readable display name for any user-selected target path
/// (used by the Custom Application form as well as App Paths discovery).
pub fn resolve_display_name_for_path(raw_path: &str) -> Option<String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "lnk" || ext == "url" {
        return p
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }

    if ext == "exe" {
        if let Some(pe_name) = read_pe_friendly_name(p) {
            return Some(pe_name);
        }
    }

    p.file_stem()
        .and_then(|s| s.to_str())
        .map(humanize_exe_stem)
        .filter(|s| !s.is_empty())
}

/// Scan Windows Start Menu and Desktop shortcuts for installed applications with extracted icons.
/// Also parses `.url` internet shortcuts and reads registry App Paths entries.
/// NOTE: Microsoft Store / UWP `shell:AppsFolder` packages without `.lnk` or `App Paths` entries
/// are not enumerated in this phase (documented for future shell expansion).
pub fn scan_installed_apps(app: &AppHandle) -> Vec<InstalledAppEntry> {
    let mut results: Vec<InstalledAppEntry> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    let mut search_roots: Vec<PathBuf> = Vec::new();

    // 1. ProgramData Start Menu
    if let Ok(program_data) = std::env::var("ProgramData") {
        let p = PathBuf::from(program_data)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        if p.exists() {
            search_roots.push(p);
        }
    }

    // 2. User AppData Start Menu
    if let Ok(app_data) = std::env::var("APPDATA") {
        let p = PathBuf::from(app_data)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        if p.exists() {
            search_roots.push(p);
        }
    }

    // 3. Desktop Shortcuts (User — handles OneDrive-redirected Desktop via known-folder API — & Public)
    if let Ok(desk) = crate::shortcut::desktop_dir(app) {
        if desk.exists() {
            search_roots.push(desk);
        }
    } else if let Ok(user_profile) = std::env::var("USERPROFILE") {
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

    demote_architecture_duplicates(&mut results);

    // Sort alphabetically by display name (case-insensitive)
    results.sort_by_key(|a| a.name.to_lowercase());
    results
}

/// Whole-word junk check: split stem on non-alphanumeric and match exact tokens
/// (so "DevTools"/"Helper" survive), plus prefix match for uninstall* and
/// phrase match for promotional/documentation links.
pub fn is_junk_shortcut(lower_stem: &str) -> bool {
    let s = lower_stem.trim();
    if s == "deskfolder" {
        return true;
    }
    if s.starts_with("uninstall") || s.starts_with("install ") {
        return true;
    }
    if s.contains("release notes")
        || s.contains("web site")
        || s.contains("on the web")
        || s.contains("support center")
        || s.ends_with(" offers")
    {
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
        "faq",
        "faqs",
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
    category: &str,
) {
    let key = normalize_dedup_path(&target_str);
    if key.is_empty() || seen_paths.contains(&key) {
        return;
    }
    seen_paths.insert(key);
    // Best-effort icon; .url targets / missing files yield None.
    let icon = crate::icons::extract_icon(app, icon_source_path).ok();
    results.push(InstalledAppEntry {
        name: name.to_string(),
        path: target_str,
        icon,
        category: Some(category.to_string()),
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

    // Skip Windows Startup folder so background login hooks are not listed as apps.
    if dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("Startup"))
        .unwrap_or(false)
    {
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
            let lnk_key = normalize_dedup_path(&lnk_path_str);
            if seen_paths.contains(&lnk_key) {
                continue;
            }

            if is_url {
                // `.url` internet shortcut: include Steam/Epic game launchers or web apps, skip pure web docs already filtered above.
                if let Some(url) = parse_url_file(&p) {
                    if url.starts_with("http://") || url.starts_with("https://") {
                        seen_paths.insert(lnk_key);
                        let cat = classify_entry_category(file_stem, Some(&lnk_path_str), &url);
                        push_entry(app, results, seen_paths, file_stem, url, &lnk_path_str, cat);
                    }
                }
                continue;
            }

            // Skip DeskFolder's own generated folder shortcuts on the Desktop.
            if crate::shortcut::is_deskfolder_shortcut_file(&p) {
                continue;
            }

            match crate::icons::inspect_shortcut_target(&p) {
                crate::icons::ShortcutTargetResolution::Missing(_) => {
                    // Broken shortcut whose concrete target was uninstalled or moved — skip.
                    continue;
                }
                crate::icons::ShortcutTargetResolution::Exists(target) => {
                    if target.is_dir() {
                        continue;
                    }
                    if let Some(target_ext) = target.extension().and_then(|e| e.to_str()) {
                        if is_non_launchable_extension(target_ext) {
                            continue;
                        }
                    }

                    let target_str = target.to_string_lossy().to_string();
                    if is_excluded_target(&target_str) {
                        continue;
                    }

                    seen_paths.insert(lnk_key);
                    let cat = classify_entry_category(file_stem, Some(&lnk_path_str), &target_str);
                    push_entry(
                        app,
                        results,
                        seen_paths,
                        file_stem,
                        target_str,
                        &lnk_path_str,
                        cat,
                    );
                }
                crate::icons::ShortcutTargetResolution::Unresolved => {
                    // Shell / MSI advertised shortcut without a plain filesystem GetPath (e.g. File Explorer, Control Panel).
                    let cat =
                        classify_entry_category(file_stem, Some(&lnk_path_str), &lnk_path_str);
                    push_entry(
                        app,
                        results,
                        seen_paths,
                        file_stem,
                        lnk_path_str.clone(),
                        &lnk_path_str,
                        cat,
                    );
                }
            }
        }
    }
}

/// Read `SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\*.exe` default
/// values (HKLM + HKCU); include launchable entries whose file exists. No-op off Windows.
#[cfg(windows)]
fn collect_app_paths(
    app: &AppHandle,
    results: &mut Vec<InstalledAppEntry>,
    seen_paths: &mut HashSet<String>,
) {
    use windows::core::{w, PWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE,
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
                    continue;
                }
                let exe_path = Path::new(&exe);
                if !exe_path.is_file() {
                    continue;
                }
                if let Some(ext) = exe_path.extension().and_then(|e| e.to_str()) {
                    if is_non_launchable_extension(ext) {
                        continue;
                    }
                }
                if is_excluded_target(&exe) {
                    continue;
                }
                let dedup_key = normalize_dedup_path(&exe);
                if seen_paths.contains(&dedup_key) {
                    continue;
                }

                let friendly_name = read_pe_friendly_name(exe_path).unwrap_or_else(|| {
                    let stem = exe_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&sub);
                    humanize_exe_stem(stem)
                });
                if is_junk_shortcut(&friendly_name.to_ascii_lowercase()) {
                    continue;
                }

                let cat = classify_entry_category(&friendly_name, None, &exe);
                let icon_src = exe_path.to_string_lossy().to_string();
                push_entry(
                    app,
                    results,
                    seen_paths,
                    &friendly_name,
                    exe.clone(),
                    &icon_src,
                    cat,
                );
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
