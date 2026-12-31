// ============================================================
// DeskFolder — Safe Application Launcher & Validator
// ============================================================
//
// Handles launching executables, batch files, shortcuts, and URLs safely
// without vulnerable shell-string concatenation, silent elevation, or UI blocking.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Check whether the target file exists or is a valid HTTP(S) URL.
pub fn validate_target(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_http_url(trimmed) {
        return true;
    }
    Path::new(trimmed).exists()
}

pub fn is_http_url(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Tokenize an argument string into individual arguments safely.
pub fn parse_arguments(args_str: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';

    for ch in args_str.chars() {
        match ch {
            '"' | '\'' if !in_quotes => {
                in_quotes = true;
                quote_char = ch;
            }
            c if in_quotes && c == quote_char => {
                in_quotes = false;
            }
            ' ' | '\t' if !in_quotes => {
                if !current.is_empty() {
                    args.push(current.clone());
                    current.clear();
                }
            }
            _ => {
                current.push(ch);
            }
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/// Combine a `.lnk`'s original arguments with user-supplied custom arguments
/// without discarding shortcut arguments (e.g. browser profiles or app flags).
pub fn merge_shortcut_arguments(orig_args: Option<&str>, custom_args: &str) -> Vec<String> {
    let mut merged = Vec::new();
    if let Some(orig) = orig_args.map(str::trim).filter(|s| !s.is_empty()) {
        merged.extend(parse_arguments(orig));
    }
    merged.extend(parse_arguments(custom_args));
    merged
}

/// Validate an explicitly configured working directory (returning an error
/// if it doesn't exist) or fall back to the target's parent directory.
pub fn resolve_working_dir_checked(
    target_path: &Path,
    explicit_dir: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    if let Some(raw) = explicit_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(raw);
        if !p.exists() || !p.is_dir() {
            return Err(format!("Working directory does not exist: {}", raw));
        }
        return Ok(Some(p));
    }
    Ok(target_path.parent().map(|p| p.to_path_buf()))
}

/// Resolve appropriate working directory for the application (non-failing helper).
pub fn resolve_working_dir(target_path: &Path, explicit_dir: Option<&str>) -> Option<PathBuf> {
    if let Some(d) = explicit_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(d);
        if p.exists() && p.is_dir() {
            return Some(p);
        }
    }
    target_path.parent().map(|p| p.to_path_buf())
}

/// Convert OS spawn / ShellExecuteW errors into concise, actionable user messages.
pub fn format_spawn_error(target: &Path, err: &std::io::Error) -> String {
    match err.raw_os_error() {
        Some(2) | Some(3) => format!("Target not found: {}", target.display()),
        Some(5) => format!("Access denied launching {}", target.display()),
        Some(193) => format!("File is not a valid Windows application: {}", target.display()),
        Some(1223) => "Launch was cancelled at the permission prompt.".to_string(),
        _ => format!("Failed to launch {}: {}", target.display(), err),
    }
}

#[cfg(windows)]
fn resolve_shortcut_target(lnk_path: &Path) -> Option<(PathBuf, Option<String>, Option<PathBuf>)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    struct ComApt {
        initialized: bool,
    }
    impl ComApt {
        fn new() -> Self {
            let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
            Self { initialized }
        }
    }
    impl Drop for ComApt {
        fn drop(&mut self) {
            if self.initialized {
                unsafe { windows::Win32::System::Com::CoUninitialize() };
            }
        }
    }

    unsafe {
        let _guard = ComApt::new();

        let shell_link: Result<IShellLinkW, _> =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER);
        if let Ok(link) = shell_link {
            if let Ok(persist) = link.cast::<IPersistFile>() {
                let wide_path: Vec<u16> = lnk_path.as_os_str().encode_wide().chain(Some(0)).collect();
                if persist
                    .Load(PCWSTR::from_raw(wide_path.as_ptr()), STGM_READ)
                    .is_ok()
                {
                    let mut path_buf = [0u16; 1024];
                    let mut args_buf = [0u16; 1024];
                    let mut dir_buf = [0u16; 1024];

                    let _ = link.GetPath(&mut path_buf, std::ptr::null_mut(), 0);
                    let _ = link.GetArguments(&mut args_buf);
                    let _ = link.GetWorkingDirectory(&mut dir_buf);

                    let target_str = String::from_utf16_lossy(&path_buf)
                        .trim_matches(char::from(0))
                        .trim()
                        .to_string();
                    let args_str = String::from_utf16_lossy(&args_buf)
                        .trim_matches(char::from(0))
                        .trim()
                        .to_string();
                    let dir_str = String::from_utf16_lossy(&dir_buf)
                        .trim_matches(char::from(0))
                        .trim()
                        .to_string();

                    if !target_str.is_empty() {
                        let target_path = PathBuf::from(target_str);
                        let target_args = if args_str.is_empty() {
                            None
                        } else {
                            Some(args_str)
                        };
                        let target_dir = if dir_str.is_empty() {
                            None
                        } else {
                            Some(PathBuf::from(dir_str))
                        };
                        return Some((target_path, target_args, target_dir));
                    }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn shell_open_url(url: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    if url.contains('\0') || url.chars().any(|c| c.is_control()) {
        return Err("URL contains invalid control characters.".to_string());
    }
    let wide_url: Vec<u16> = std::ffi::OsStr::new(url).encode_wide().chain(Some(0)).collect();
    unsafe {
        let result = ShellExecuteW(
            None,
            windows::core::w!("open"),
            PCWSTR::from_raw(wide_url.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        if (result.0 as usize) <= 32 {
            return Err(format!("Could not open URL (Windows code {}).", result.0 as usize));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn shell_execute_runas(
    path: &Path,
    args_opt: Option<&str>,
    work_dir: Option<&Path>,
) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let wide_args: Option<Vec<u16>> = args_opt
        .filter(|s| !s.trim().is_empty())
        .map(|a| std::ffi::OsStr::new(a).encode_wide().chain(Some(0)).collect());
    let wide_dir: Option<Vec<u16>> =
        work_dir.map(|d| d.as_os_str().encode_wide().chain(Some(0)).collect());

    unsafe {
        let res = ShellExecuteW(
            None,
            windows::core::w!("runas"),
            PCWSTR::from_raw(wide_path.as_ptr()),
            wide_args
                .as_ref()
                .map_or(PCWSTR::null(), |a| PCWSTR::from_raw(a.as_ptr())),
            wide_dir
                .as_ref()
                .map_or(PCWSTR::null(), |d| PCWSTR::from_raw(d.as_ptr())),
            SW_SHOWNORMAL,
        );
        if (res.0 as usize) <= 32 {
            return Err(match res.0 as usize {
                5 => "Permission prompt was denied.".to_string(),
                _ => format!("Elevation failed (Windows code {}).", res.0 as usize),
            });
        }
    }
    Ok(())
}

/// Launch application detached from the DeskFolder process.
pub fn launch_app(
    path: &str,
    arguments: Option<&str>,
    working_dir: Option<&str>,
) -> Result<(), String> {
    if path.contains('\0') || path.chars().any(|c| c == '\r' || c == '\n') {
        return Err("Target application path contains invalid control characters.".to_string());
    }
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Target application path is empty.".to_string());
    }
    if let Some(a) = arguments {
        if a.contains('\0') {
            return Err("Launch arguments contain an invalid NUL character.".to_string());
        }
    }
    if let Some(wd) = working_dir {
        if wd.contains('\0') || wd.chars().any(|c| c == '\r' || c == '\n') {
            return Err("Working directory contains invalid control characters.".to_string());
        }
    }

    // Handle direct HTTP(S) URLs (e.g. from .url internet shortcuts)
    if is_http_url(trimmed) {
        #[cfg(windows)]
        return shell_open_url(trimmed);
        #[cfg(not(windows))]
        return Err("Opening URLs is only supported on Windows.".to_string());
    }

    let target = Path::new(trimmed);
    if !target.exists() {
        return Err(format!("Target application not found: {}", trimmed));
    }

    let ext = target
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    let explicit_work_dir = match working_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let p = PathBuf::from(raw);
            if !p.exists() || !p.is_dir() {
                return Err(format!("Working directory does not exist: {}", raw));
            }
            Some(p)
        }
        None => None,
    };

    let parsed_args = arguments.map(parse_arguments).unwrap_or_default();

    #[cfg(windows)]
    {
        match ext.as_str() {
            "url" => {
                use std::os::windows::ffi::OsStrExt;
                use windows::core::PCWSTR;
                use windows::Win32::UI::Shell::ShellExecuteW;
                use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

                let wide_path: Vec<u16> =
                    target.as_os_str().encode_wide().chain(Some(0)).collect();
                unsafe {
                    let result = ShellExecuteW(
                        None,
                        windows::core::w!("open"),
                        PCWSTR::from_raw(wide_path.as_ptr()),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    );
                    if (result.0 as usize) <= 32 {
                        return Err(format!(
                            "Could not open shortcut (Windows code {}).",
                            result.0 as usize
                        ));
                    }
                }
                Ok(())
            }
            "lnk" => {
                // If custom arguments or explicit working dir are provided, resolve the .lnk
                // so original shortcut arguments and working directory are preserved properly.
                if let Some(custom_args) = arguments.filter(|s| !s.trim().is_empty()) {
                    if let Some((resolved_target, orig_args, resolved_dir)) =
                        resolve_shortcut_target(target)
                    {
                        if !resolved_target.exists() {
                            return Err(format!(
                                "Shortcut target no longer exists: {}",
                                resolved_target.display()
                            ));
                        }
                        let merged_args =
                            merge_shortcut_arguments(orig_args.as_deref(), custom_args);
                        let effective_dir = explicit_work_dir
                            .as_deref()
                            .or_else(|| resolved_dir.as_deref().filter(|d| d.is_dir()))
                            .or_else(|| resolved_target.parent());

                        let mut cmd = Command::new(&resolved_target);
                        for arg in &merged_args {
                            cmd.arg(arg);
                        }
                        if let Some(dir) = effective_dir {
                            cmd.current_dir(dir);
                        }
                        match cmd.spawn() {
                            Ok(_) => return Ok(()),
                            Err(err) if err.raw_os_error() == Some(740) => {
                                let joined = match orig_args.as_deref().filter(|s| !s.trim().is_empty()) {
                                    Some(orig) => format!("{} {}", orig.trim(), custom_args.trim()),
                                    None => custom_args.to_string(),
                                };
                                return shell_execute_runas(
                                    &resolved_target,
                                    Some(&joined),
                                    effective_dir,
                                );
                            }
                            Err(err) => return Err(format_spawn_error(&resolved_target, &err)),
                        }
                    }
                }

                // Default .lnk launch via ShellExecuteW
                use std::os::windows::ffi::OsStrExt;
                use windows::core::PCWSTR;
                use windows::Win32::UI::Shell::ShellExecuteW;
                use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

                let wide_path: Vec<u16> =
                    target.as_os_str().encode_wide().chain(Some(0)).collect();
                let wide_dir: Option<Vec<u16>> = explicit_work_dir
                    .as_ref()
                    .map(|d| d.as_os_str().encode_wide().chain(Some(0)).collect());

                unsafe {
                    let result = ShellExecuteW(
                        None,
                        windows::core::w!("open"),
                        PCWSTR::from_raw(wide_path.as_ptr()),
                        PCWSTR::null(),
                        wide_dir
                            .as_ref()
                            .map_or(PCWSTR::null(), |d| PCWSTR::from_raw(d.as_ptr())),
                        SW_SHOWNORMAL,
                    );
                    if (result.0 as usize) <= 32 {
                        return Err(format!(
                            "Could not open shortcut (Windows code {}).",
                            result.0 as usize
                        ));
                    }
                }
                Ok(())
            }
            "bat" | "cmd" => {
                let work_dir = explicit_work_dir
                    .or_else(|| target.parent().map(|p| p.to_path_buf()));
                let mut cmd = Command::new("cmd.exe");
                cmd.arg("/C").arg(target);
                for arg in parsed_args {
                    cmd.arg(arg);
                }
                if let Some(dir) = work_dir {
                    cmd.current_dir(dir);
                }
                cmd.spawn().map_err(|e| format_spawn_error(target, &e))?;
                Ok(())
            }
            _ => {
                let work_dir = explicit_work_dir
                    .or_else(|| target.parent().map(|p| p.to_path_buf()));
                let mut cmd = Command::new(target);
                for arg in &parsed_args {
                    cmd.arg(arg);
                }
                if let Some(ref dir) = work_dir {
                    cmd.current_dir(dir);
                }

                match cmd.spawn() {
                    Ok(_) => Ok(()),
                    Err(err) if err.raw_os_error() == Some(740) => {
                        shell_execute_runas(target, arguments, work_dir.as_deref())
                    }
                    Err(err) => Err(format_spawn_error(target, &err)),
                }
            }
        }
    }

    #[cfg(not(windows))]
    {
        let work_dir = explicit_work_dir.or_else(|| target.parent().map(|p| p.to_path_buf()));
        let mut cmd = Command::new(target);
        for arg in parsed_args {
            cmd.arg(arg);
        }
        if let Some(dir) = work_dir {
            cmd.current_dir(dir);
        }
        cmd.spawn().map_err(|e| format_spawn_error(target, &e))?;
        Ok(())
    }
}
