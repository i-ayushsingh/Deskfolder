// ============================================================
// DeskFolder — Windows Desktop Shortcut (.lnk) Engine
// ============================================================
//
// Manages desktop shortcuts with user-friendly naming:
//   Filename: `<folder_name>.lnk`
//   Arguments: `--open-folder "<folder_id>"`
//   Description: "DeskFolder: <folder_name>"
//   Icon: Generated 2x2 grid or custom .ico

use crate::models::Folder;
use lnks::{Icon, ShortcutBuilder};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

/// Sanitize display strings for Windows compatibility and descriptions.
pub fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0'..='\x1f' => ' ',
            _ => c,
        })
        .collect();
    // Strip trailing dots/spaces (Windows trims them; avoids phantom collisions).
    let mut trimmed = cleaned.trim().trim_end_matches(['.', ' ']).trim().to_string();
    if trimmed.is_empty() {
        return "Folder".to_string();
    }
    // Windows reserved device names (any case, incl. with extension): map by suffixing.
    let base = trimmed.split('.').next().unwrap_or(&trimmed).to_ascii_uppercase();
    let reserved = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    );
    if reserved {
        trimmed.push('_');
    }
    if trimmed.is_empty() {
        "Folder".to_string()
    } else {
        trimmed
    }
}

/// First-8-chars of a folder id for collision suffixes.
pub(crate) fn id_prefix(id: &str) -> String {
    id.chars().take(8).collect()
}

/// Prefix for all per-folder Windows AppUserModelIDs.
pub const FOLDER_AUMID_PREFIX: &str = "com.deskfolder.desktop.folder.";

/// Stable per-folder Windows AppUserModelID so pinned taskbar shortcuts keep
/// independent identity and never group into the main management window button.
pub fn folder_aumid(folder_id: &str) -> String {
    format!("{}{}", FOLDER_AUMID_PREFIX, folder_id.trim())
}

/// Stamp `PKEY_AppUserModel_ID` on a `.lnk` file via COM `IPropertyStore`.
/// Best-effort: failure is logged and does not break shortcut creation.
#[cfg(windows)]
fn set_shortcut_aumid(lnk_path: &Path, aumid: &str) {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{GUID, Interface, PCWSTR, PROPVARIANT};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READWRITE,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    // PKEY_AppUserModel_ID = {9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 5
    const PKEY_APPUSERMODEL_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
        pid: 5,
    };

    let _guard = ComApt::new();
    unsafe {
        let Ok(link): Result<IShellLinkW, _> =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
        else {
            return;
        };
        let Ok(persist): Result<IPersistFile, _> = link.cast() else {
            return;
        };
        let wide_path: Vec<u16> = lnk_path.as_os_str().encode_wide().chain(Some(0)).collect();
        if persist
            .Load(PCWSTR::from_raw(wide_path.as_ptr()), STGM_READWRITE)
            .is_err()
        {
            return;
        }
        let Ok(store): Result<IPropertyStore, _> = link.cast() else {
            return;
        };
        let pv = PROPVARIANT::from(aumid);
        if store.SetValue(&PKEY_APPUSERMODEL_ID, &pv).is_ok() && store.Commit().is_ok() {
            let _ = persist.Save(PCWSTR::from_raw(wide_path.as_ptr()), true);
        }
    }
}

#[cfg(not(windows))]
fn set_shortcut_aumid(_lnk_path: &Path, _aumid: &str) {}

/// Resolve the Public Desktop directory (if available).
pub fn public_desktop_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(public_dir) = std::env::var("PUBLIC") {
            let p = PathBuf::from(public_dir).join("Desktop");
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

/// True if `dir` contains any entry whose filename stem matches `stem` (case-insensitive)
/// — e.g. `Chrome.lnk`, `Chrome.url`, `Chrome.exe`, or a folder named `Chrome`.
pub fn dir_has_same_stem(dir: &Path, stem: &str) -> bool {
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return false,
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if let Some(s) = p.file_stem().and_then(|s| s.to_str()) {
            if s.eq_ignore_ascii_case(stem) {
                return true;
            }
        }
        if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
            if n.eq_ignore_ascii_case(stem) {
                return true;
            }
        }
    }
    false
}

/// True if a same-named `.lnk` or desktop item exists on the Public Desktop.
pub fn has_public_desktop_collision(stem: &str) -> bool {
    match public_desktop_dir() {
        Some(pub_dir) => dir_has_same_stem(&pub_dir, stem),
        None => false,
    }
}

/// Resolve the user's Desktop directory.
/// Under `--features qa-isolation`, respects `DESKFOLDER_QA_DESKTOP_DIR`.
pub fn desktop_dir(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(feature = "qa-isolation")]
    if let Ok(custom) = std::env::var("DESKFOLDER_QA_DESKTOP_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            std::fs::create_dir_all(&p).map_err(|e| format!("QA desktop mkdir: {}", e))?;
            return Ok(p);
        }
    }
    if let Ok(d) = app.path().desktop_dir() {
        if d.exists() {
            return Ok(d);
        }
    }
    #[cfg(windows)]
    {
        if let Ok(user_profile) = std::env::var("USERPROFILE") {
            let p = PathBuf::from(user_profile).join("Desktop");
            if p.exists() {
                return Ok(p);
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return Ok(PathBuf::from(home).join("Desktop"));
    }
    Err("Unable to locate Desktop directory".to_string())
}

/// Get the desktop shortcut path for a folder based on its name.
/// Name-keyed; on collision with a DIFFERENT folder id, suffix ` (<id-prefix>)`.
pub fn shortcut_path_for_folder(app: &AppHandle, folder: &Folder) -> Result<PathBuf, String> {
    shortcut_path_for_folder_id(app, &folder.name, &folder.id)
}

/// Collision-aware path calculation in explicit directories (unit-testable
/// without touching the user's real Desktop).
///
/// Checks both `user_desk` and optional `public_desk`. If a foreign item with
/// the same stem exists on either desktop, returns `<name> (<id-prefix>).lnk`.
pub fn shortcut_path_for_folder_id_in_dirs<F>(
    user_desk: &Path,
    public_desk: Option<&Path>,
    name: &str,
    id: &str,
    read_owner_id: F,
) -> PathBuf
where
    F: Fn(&Path) -> Option<String>,
{
    let clean_name = sanitize_name(name);
    let base = user_desk.join(format!("{}.lnk", clean_name));
    let suffixed = user_desk.join(format!("{} ({}).lnk", clean_name, id_prefix(id)));

    // If a same-named item exists on the Public Desktop, always suffix so Windows
    // Explorer never shows two identical desktop icon labels.
    let public_collision = public_desk
        .map(|pd| dir_has_same_stem(pd, &clean_name))
        .unwrap_or(false);
    if public_collision {
        return suffixed;
    }

    if !base.exists() {
        return base;
    }

    // Existing file is ours (same id) → reuse.
    if let Some(existing_id) = read_owner_id(&base) {
        if existing_id == id {
            return base;
        }
        // Same name, different DeskFolder id → suffixed.
        return suffixed;
    }

    // Foreign or unreadable .lnk with same name → never clobber, use suffixed name.
    suffixed
}

/// Collision-aware path: base `<name>.lnk`, or `<name> (<id-prefix>).lnk`
/// when a same-name .lnk for a different id or foreign/public item already exists.
pub fn shortcut_path_for_folder_id(app: &AppHandle, name: &str, id: &str) -> Result<PathBuf, String> {
    let desk = desktop_dir(app)?;
    let pub_desk = public_desktop_dir();
    Ok(shortcut_path_for_folder_id_in_dirs(
        &desk,
        pub_desk.as_deref(),
        name,
        id,
        read_shortcut_folder_id,
    ))
}

/// Legacy filename helper for backward cleanup.
pub fn legacy_shortcut_path(app: &AppHandle, folder_id: &str) -> Result<PathBuf, String> {
    let desk = desktop_dir(app)?;
    let safe_id: String = folder_id
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    Ok(desk.join(format!("DeskFolder_{}.lnk", safe_id)))
}

// --- Safety helpers: constrained delete + ownership verify ---

#[cfg(windows)]
struct ComApt {
    initialized: bool,
}

#[cfg(windows)]
impl ComApt {
    fn new() -> Self {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        Self { initialized }
    }
}

#[cfg(windows)]
impl Drop for ComApt {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

/// Read (target, args, description) from a .lnk via COM. None on failure / non-Windows.
fn read_lnk_full_meta(path: &Path) -> Option<(String, String, String)> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{Interface, PCWSTR};
        use windows::Win32::System::Com::{
            CoCreateInstance, CLSCTX_INPROC_SERVER, IPersistFile, STGM_READ,
        };
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        let _guard = ComApt::new();
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            persist.Load(PCWSTR::from_raw(wide.as_ptr()), STGM_READ).ok()?;
            let mut target_buf = [0u16; 1024];
            let mut find_data = std::mem::zeroed();
            let _ = link.GetPath(&mut target_buf, &mut find_data, 0);
            let mut args_buf = [0u16; 1024];
            let mut desc_buf = [0u16; 1024];
            let _ = link.GetArguments(&mut args_buf);
            let _ = link.GetDescription(&mut desc_buf);
            let target = String::from_utf16_lossy(&target_buf)
                .trim_matches(char::from(0))
                .trim()
                .to_string();
            let args = String::from_utf16_lossy(&args_buf)
                .trim_matches(char::from(0))
                .trim()
                .to_string();
            let descr = String::from_utf16_lossy(&desc_buf)
                .trim_matches(char::from(0))
                .trim()
                .to_string();
            Some((target, args, descr))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Read the icon file path configured on a `.lnk` via COM.
pub fn read_shortcut_icon_path(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{Interface, PCWSTR};
        use windows::Win32::System::Com::{
            CoCreateInstance, CLSCTX_INPROC_SERVER, IPersistFile, STGM_READ,
        };
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        let _guard = ComApt::new();
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            persist.Load(PCWSTR::from_raw(wide.as_ptr()), STGM_READ).ok()?;
            let mut icon_buf = [0u16; 1024];
            let mut idx: i32 = 0;
            link.GetIconLocation(&mut icon_buf, &mut idx).ok()?;
            let icon_str = String::from_utf16_lossy(&icon_buf)
                .trim_matches(char::from(0))
                .trim()
                .to_string();
            if icon_str.is_empty() {
                None
            } else {
                Some(PathBuf::from(icon_str))
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Read (args, description) from a .lnk via COM. None on failure / non-Windows.
fn read_lnk_meta(path: &Path) -> Option<(String, String)> {
    read_lnk_full_meta(path).map(|(_, args, descr)| (args, descr))
}

/// Check if a `.lnk` shortcut belongs to DeskFolder by inspecting its TARGET
/// executable and ARGUMENTS (NOT its filename or description).
pub fn is_deskfolder_shortcut_file(path: &Path) -> bool {
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false)
    {
        return false;
    }
    let Some((target, args, _)) = read_lnk_full_meta(path) else {
        return false;
    };
    is_deskfolder_target_or_args(&target, &args)
}

/// Pure helper: true if target executable is DeskFolder (or current_exe) or
/// args contain `--open-folder`.
pub fn is_deskfolder_target_or_args(target: &str, args: &str) -> bool {
    let target_trim = target.trim();
    if !target_trim.is_empty() {
        let is_df_name = Path::new(target_trim)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case("deskfolder.exe"))
            .unwrap_or(false);
        if is_df_name {
            return true;
        }
        if let Ok(exe) = std::env::current_exe() {
            if exe
                .to_str()
                .map(|s| s.eq_ignore_ascii_case(target_trim))
                .unwrap_or(false)
            {
                return true;
            }
        }
    }
    args.contains("--open-folder")
}

/// Extract folder id from `--open-folder "<id>"` args.
fn parse_id_from_lnk_args(args: &str) -> Option<String> {
    // Reuse canonical parser from lib.rs logic (both `--open-folder id` and `--open-folder=id`).
    let argv: Vec<String> = args.split_whitespace().map(|s| s.to_string()).collect();
    // Fast path: quoted id
    if let Some(start) = args.find("--open-folder") {
        let rest = args[start + "--open-folder".len()..].trim().trim_start_matches('=').trim();
        let id = rest.trim_matches('"').split_whitespace().next().unwrap_or("").trim_matches('"');
        if !id.is_empty() {
            return Some(id.to_string());
        }
    }
    let _ = argv;
    None
}

/// Folder id this .lnk points to (if any).
pub fn read_shortcut_folder_id(path: &Path) -> Option<String> {
    let (args, _) = read_lnk_meta(path)?;
    parse_id_from_lnk_args(&args)
}

/// True if this .lnk is DeskFolder-owned (args OR description prefix).
fn is_deskfolder_owned(path: &Path) -> bool {
    match read_lnk_meta(path) {
        Some((args, descr)) => {
            args.contains("--open-folder") || descr.starts_with("DeskFolder:")
        }
        None => false,
    }
}

/// Ensure `candidate` is inside `desktop` and has `.lnk` extension.
fn check_inside_desktop(desktop: &Path, candidate: &Path) -> Result<PathBuf, String> {
    if !candidate
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false)
    {
        return Err(format!("refusing delete: not a .lnk file: {:?}", candidate));
    }
    // Canonicalize when possible for strict containment; fall back to absolute compare.
    let abs_cand = candidate.canonicalize().unwrap_or_else(|_| candidate.to_path_buf());
    let abs_desk = desktop.canonicalize().unwrap_or_else(|_| desktop.to_path_buf());
    if abs_cand.starts_with(&abs_desk) {
        return Ok(abs_cand);
    }
    // Non-canonical fallback: parent must equal desktop (no subdirs, no traversal).
    if let Some(parent) = candidate.parent() {
        let p_abs = parent.canonicalize().unwrap_or_else(|_| parent.to_path_buf());
        if p_abs == abs_desk {
            return Ok(abs_cand);
        }
    }
    Err(format!("refusing delete outside desktop dir: {:?}", candidate))
}

fn notify_delete(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_DELETE, SHCNF_PATHW};
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            SHChangeNotify(SHCNE_DELETE, SHCNF_PATHW, Some(wide.as_ptr() as *const _), None);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

/// Testable core of `safe_delete_lnk`: refuses paths outside `desktop`,
/// non-`.lnk` extensions, non-DeskFolder-owned shortcuts, and id mismatches.
pub(crate) fn safe_delete_lnk_in_dir<FOwned, FId>(
    desk: &Path,
    candidate: &Path,
    expected_id: Option<&str>,
    is_owned: FOwned,
    read_id: FId,
) -> Result<(), String>
where
    FOwned: Fn(&Path) -> bool,
    FId: Fn(&Path) -> Option<String>,
{
    let abs = check_inside_desktop(desk, candidate)?;
    if !candidate.exists() && !abs.exists() {
        return Ok(());
    }
    // Legacy DeskFolder_<id>.lnk: filename itself encodes ownership.
    let is_legacy_match = match expected_id {
        Some(id) => {
            let safe_id: String = id
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            let expected_name = format!("DeskFolder_{}.lnk", safe_id);
            candidate
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(&expected_name))
                .unwrap_or(false)
        }
        None => false,
    };
    let owned = is_owned(candidate) || is_legacy_match;
    if !owned {
        eprintln!("[DeskFolder] refusing delete: not DeskFolder-owned: {:?}", candidate);
        return Err(format!("refusing delete: not DeskFolder-owned: {:?}", candidate));
    }
    if let Some(id) = expected_id {
        if let Some(found) = read_id(candidate) {
            if found != id && !is_legacy_match {
                eprintln!(
                    "[DeskFolder] refusing delete: id mismatch (found {}, want {}): {:?}",
                    found, id, candidate
                );
                return Err(format!(
                    "refusing delete: shortcut belongs to different folder: {:?}",
                    candidate
                ));
            }
        }
    }
    std::fs::remove_file(candidate).map_err(|e| format!("remove {:?}: {}", candidate, e))?;
    Ok(())
}

/// Delete only if inside desktop + `.lnk` + DeskFolder-owned (+ optional id match).
/// Never trust stored paths blindly. Returns Err and refuses otherwise.
fn safe_delete_lnk(app: &AppHandle, candidate: &Path, expected_id: Option<&str>) -> Result<(), String> {
    let desk = desktop_dir(app)?;
    safe_delete_lnk_in_dir(&desk, candidate, expected_id, is_deskfolder_owned, read_shortcut_folder_id)?;
    notify_delete(candidate);
    Ok(())
}

/// Create or update a desktop shortcut for a folder with custom/grid icon.
pub fn create_or_update(app: &AppHandle, folder: &Folder) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {}", e))?;
    let lnk_path = shortcut_path_for_folder(app, folder)?;
    let clean_name = sanitize_name(&folder.name);

    // Clean up old shortcut if name changed (constrained + ownership-verified).
    if let Some(old_path) = &folder.shortcut_path {
        let old_p = Path::new(old_path);
        if old_p.exists() && old_p != lnk_path {
            let _ = safe_delete_lnk(app, old_p, Some(&folder.id));
        }
    }

    // Clean up legacy DeskFolder_<id>.lnk if it exists
    if let Ok(legacy_p) = legacy_shortcut_path(app, &folder.id) {
        if legacy_p.exists() && legacy_p != lnk_path {
            let _ = safe_delete_lnk(app, &legacy_p, Some(&folder.id));
        }
    }

    // Generate or fetch the 2x2 grid / custom icon .ico file
    let icon_obj = match crate::icons::generate_folder_icon_ico(app, folder) {
        Ok(ico_path) => Icon::with_index(ico_path, 0),
        Err(_) => Icon::with_index(exe.clone(), 0),
    };

    let link = ShortcutBuilder::new(&exe)
        .arguments(format!("--open-folder \"{}\"", folder.id))
        .description(format!("DeskFolder: {}", clean_name))
        .icon(icon_obj)
        .build();

    link.save(&lnk_path)
        .map_err(|e| format!("failed to save shortcut at {:?}: {}", lnk_path, e))?;

    // Stamp a stable per-folder AppUserModelID so pinned taskbar shortcuts keep
    // independent identity and do not group into the main management window button.
    set_shortcut_aumid(&lnk_path, &folder_aumid(&folder.id));

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_UPDATEITEM, SHCNF_PATHW};
        let wide: Vec<u16> = lnk_path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            SHChangeNotify(
                SHCNE_UPDATEITEM,
                SHCNF_PATHW,
                Some(wide.as_ptr() as *const _),
                None,
            );
        }
    }

    Ok(lnk_path)
}

/// Remove the desktop shortcut associated with a folder.
/// Never trusts stored `shortcut_path`: every delete is desktop-constrained
/// and DeskFolder-ownership verified.
pub fn remove(app: &AppHandle, folder: &Folder) -> Result<(), String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    // Stored path is only a hint — still verified inside safe_delete_lnk.
    if let Some(stored) = &folder.shortcut_path {
        candidates.push(PathBuf::from(stored));
    }
    // Current name-based paths (base + suffixed).
    if let Ok(desk) = desktop_dir(app) {
        let clean = sanitize_name(&folder.name);
        candidates.push(desk.join(format!("{}.lnk", clean)));
        candidates.push(desk.join(format!("{} ({}).lnk", clean, id_prefix(&folder.id))));
    }
    if let Ok(legacy_p) = legacy_shortcut_path(app, &folder.id) {
        candidates.push(legacy_p);
    }
    // Dedupe.
    candidates.sort();
    candidates.dedup();
    for cand in candidates {
        if cand.exists() {
            // Refusals are logged inside; missing/other-id files are skipped, not fatal.
            let _ = safe_delete_lnk(app, &cand, Some(&folder.id));
        }
    }
    Ok(())
}

/// Helper remove by ID: scans desktop for .lnk files pointing at `folder_id`
/// plus the legacy path. Constrained + ownership-verified; never touches foreign files.
pub fn remove_by_id(app: &AppHandle, folder_id: &str) -> Result<(), String> {
    // Legacy path first.
    if let Ok(legacy_p) = legacy_shortcut_path(app, folder_id) {
        if legacy_p.exists() {
            let _ = safe_delete_lnk(app, &legacy_p, Some(folder_id));
        }
    }
    // Scan desktop for matching --open-folder id.
    if let Ok(desk) = desktop_dir(app) {
        if let Ok(entries) = std::fs::read_dir(&desk) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.eq_ignore_ascii_case("lnk"))
                    .unwrap_or(false)
                {
                    continue;
                }
                if let Some(found) = read_shortcut_folder_id(&p) {
                    if found == folder_id {
                        let _ = safe_delete_lnk(app, &p, Some(folder_id));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Repair or recreate a missing shortcut.
pub fn repair(app: &AppHandle, folder: &Folder) -> Result<PathBuf, String> {
    create_or_update(app, folder)
}

/// Read `PKEY_AppUserModel_ID` from a `.lnk` file via COM `IPropertyStore`.
pub fn read_shortcut_aumid(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{GUID, Interface, PCWSTR};
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
        };
        use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        const PKEY_APPUSERMODEL_ID: PROPERTYKEY = PROPERTYKEY {
            fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
            pid: 5,
        };

        let _guard = ComApt::new();
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            persist.Load(PCWSTR::from_raw(wide.as_ptr()), STGM_READ).ok()?;
            let store: IPropertyStore = link.cast().ok()?;
            let pv = store.GetValue(&PKEY_APPUSERMODEL_ID).ok()?;
            let s = pv.to_string();
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Summary returned by uninstall shortcut cleanup.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct UninstallCleanupReport {
    pub removed_desktop_shortcuts: usize,
    pub removed_temp_files: usize,
    pub unpinned_taskbar_shortcuts: usize,
    pub remaining_taskbar_pinned: usize,
}

/// Resolve all candidate desktop directories (OneDrive/redirected known folder,
/// `%USERPROFILE%\Desktop`, and `%PUBLIC%\Desktop`), deduplicated.
pub fn all_desktop_dirs_for_cleanup() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut push_unique = |p: PathBuf| {
        if !p.exists() {
            return;
        }
        let key = p
            .canonicalize()
            .unwrap_or_else(|_| p.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if seen.insert(key) {
            dirs.push(p);
        }
    };

    #[cfg(feature = "qa-isolation")]
    if let Ok(custom) = std::env::var("DESKFOLDER_QA_DESKTOP_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            push_unique(PathBuf::from(trimmed));
            return dirs;
        }
    }

    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{FOLDERID_Desktop, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) {
            if !pwstr.is_null() {
                let s = pwstr.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pwstr.0 as *const _));
                if !s.trim().is_empty() {
                    push_unique(PathBuf::from(s));
                }
            }
        }
    }

    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        push_unique(PathBuf::from(user_profile).join("Desktop"));
    }
    if let Some(pub_desk) = public_desktop_dir() {
        push_unique(pub_desk);
    }
    dirs
}

/// User's pinned taskbar shortcuts directory (read/verify only unless shell verb succeeds).
pub fn user_pinned_taskbar_dir() -> Option<PathBuf> {
    let appdata = std::env::var("APPDATA").ok()?;
    let p = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Internet Explorer")
        .join("Quick Launch")
        .join("User Pinned")
        .join("TaskBar");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

/// Pure ownership predicate for uninstall cleanup (unit-testable).
/// NEVER matches by filename or icon alone — requires positive target/args/AUMID evidence.
pub fn is_owned_shortcut_evidence(
    target: &str,
    args: &str,
    aumid: Option<&str>,
    known_folder_ids: &std::collections::HashSet<String>,
) -> bool {
    if let Some(id) = aumid {
        if id.trim().to_ascii_lowercase().starts_with(FOLDER_AUMID_PREFIX) {
            return true;
        }
    }
    if let Some(fid) = parse_id_from_lnk_args(args) {
        if known_folder_ids.contains(&fid) || is_deskfolder_target_or_args(target, args) {
            return true;
        }
    }
    // Check explicit DeskFolder target exe combined with `--open-folder` (never delete
    // the main DeskFolder app shortcut itself — only generated folder shortcuts).
    is_deskfolder_target_or_args(target, args) && args.contains("--open-folder")
}

/// Verify a `.lnk` file belongs to a generated DeskFolder folder shortcut using
/// target, arguments, folder ID, and `PKEY_AppUserModel_ID`.
fn is_owned_folder_shortcut_file(
    path: &Path,
    known_folder_ids: &std::collections::HashSet<String>,
) -> bool {
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false)
    {
        return false;
    }
    let meta = read_lnk_full_meta(path);
    let aumid = read_shortcut_aumid(path);
    match meta {
        Some((target, args, _)) => {
            is_owned_shortcut_evidence(&target, &args, aumid.as_deref(), known_folder_ids)
        }
        None => aumid
            .as_deref()
            .map(|id| id.trim().to_ascii_lowercase().starts_with(FOLDER_AUMID_PREFIX))
            .unwrap_or(false),
    }
}

/// Attempt to invoke the supported Windows Shell verb (`taskbarunpin`) on a
/// DeskFolder-owned pinned taskbar shortcut. Never touches undocumented registry
/// blobs, never restarts Explorer, and never affects unrelated pinned apps.
#[cfg(windows)]
fn try_unpin_shortcut_via_shell(lnk_path: &Path) -> bool {
    use std::process::Command;
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let Some(parent) = lnk_path.parent().and_then(|p| p.to_str()) else {
        return false;
    };
    let Some(name) = lnk_path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let esc = |s: &str| s.replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'; \
         $sh=New-Object -ComObject Shell.Application; \
         $dir=$sh.NameSpace('{}'); \
         if ($dir) {{ \
           $item=$dir.ParseName('{}'); \
           if ($item) {{ \
             foreach ($v in $item.Verbs()) {{ \
               $n=($v.Name -replace '&','').Trim().ToLower(); \
               if ($n -eq 'unpin from taskbar' -or $n -eq 'taskbarunpin') {{ $v.DoIt(); break }} \
             }} \
           }} \
         }}",
        esc(parent),
        esc(name)
    );
    let _ = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    std::thread::sleep(std::time::Duration::from_millis(120));
    !lnk_path.exists()
}

#[cfg(not(windows))]
fn try_unpin_shortcut_via_shell(_lnk_path: &Path) -> bool {
    false
}

/// Complete, ownership-verified cleanup executed during full uninstallation
/// BEFORE application data is removed (so folder IDs and recorded paths are still
/// available for reliable ownership verification).
pub fn cleanup_for_uninstall(config_dir: &Path) -> UninstallCleanupReport {
    let mut report = UninstallCleanupReport::default();
    let cfg_path = config_dir.join("folders.json");
    let bak_path = config_dir.join("folders.json.bak");

    let mut known_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut recorded_paths: Vec<PathBuf> = Vec::new();
    let (cfg, _) = crate::config::load_with_notice_in_paths(&cfg_path, &bak_path);
    for (id, folder) in cfg.folders {
        known_ids.insert(id);
        if let Some(sc) = folder.shortcut_path {
            recorded_paths.push(PathBuf::from(sc));
        }
    }

    // 1. Delete verified DeskFolder-owned folder shortcuts across all desktop dirs.
    let mut checked: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut try_delete_desktop_lnk = |p: &Path| {
        let key = p
            .canonicalize()
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .to_ascii_lowercase();
        if !checked.insert(key) || !p.exists() {
            return;
        }
        if is_owned_folder_shortcut_file(p, &known_ids)
            && std::fs::remove_file(p).is_ok()
        {
            notify_delete(p);
            report.removed_desktop_shortcuts += 1;
        }
    };

    for desk in all_desktop_dirs_for_cleanup() {
        if let Ok(entries) = std::fs::read_dir(&desk) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.eq_ignore_ascii_case("lnk"))
                    .unwrap_or(false)
                {
                    try_delete_desktop_lnk(&p);
                }
            }
        }
    }
    // Also check recorded shortcut paths directly (still strictly ownership-verified!).
    for rec in recorded_paths {
        if rec.exists() {
            try_delete_desktop_lnk(&rec);
        }
    }

    // 2. Remove stale DeskFolder temp files (`folders.*.tmp`) inside config dir.
    if let Ok(entries) = std::fs::read_dir(config_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if name.starts_with("folders.")
                        && name.ends_with(".tmp")
                        && std::fs::remove_file(&p).is_ok()
                    {
                        report.removed_temp_files += 1;
                    }
                }
            }
        }
    }

    // 3. Detect and attempt supported Windows Shell unpinning for owned taskbar pins.
    if let Some(tb_dir) = user_pinned_taskbar_dir() {
        if let Ok(entries) = std::fs::read_dir(&tb_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if is_owned_folder_shortcut_file(&p, &known_ids) {
                    if try_unpin_shortcut_via_shell(&p) {
                        report.unpinned_taskbar_shortcuts += 1;
                    } else if p.exists() {
                        report.remaining_taskbar_pinned += 1;
                    }
                }
            }
        }
    }

    report
}

/// Check if the shortcut for a folder currently exists on the Desktop.
pub fn exists(app: &AppHandle, folder: &Folder) -> bool {
    if let Some(stored) = &folder.shortcut_path {
        if Path::new(stored).exists() {
            return true;
        }
    }
    if let Ok(path) = shortcut_path_for_folder(app, folder) {
        if path.exists() {
            return true;
        }
    } else {
        return false;
    }
    // Also check suffixed variant explicitly (collision case where base belongs to sibling).
    if let Ok(desk) = desktop_dir(app) {
        let clean = sanitize_name(&folder.name);
        if desk.join(format!("{} ({}).lnk", clean, id_prefix(&folder.id))).exists() {
            return true;
        }
    }
    false
}
