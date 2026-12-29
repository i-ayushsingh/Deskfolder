// ============================================================
// DeskFolder — Binary entry point
// ============================================================
//
// Always use the Windows GUI subsystem (even in debug builds) so launching a
// desktop `.lnk` shortcut (`deskfolder.exe --open-folder "<id>"`) from Explorer
// NEVER flashes a `conhost.exe` / Windows Terminal window. When launched from a
// terminal (`tauri dev` / PowerShell), inherited pipes still receive stdout/stderr,
// and in debug builds we attach to the parent console if one exists.

#![windows_subsystem = "windows"]

fn main() {
    #[cfg(all(windows, debug_assertions))]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn AttachConsole(dwProcessId: u32) -> i32;
        }
        const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }

    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
        unsafe {
            let id = HSTRING::from("com.deskfolder.desktop");
            let _ = SetCurrentProcessExplicitAppUserModelID(&id);
        }
    }

    deskfolder_lib::run();
}
