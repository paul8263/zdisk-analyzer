use std::path::Path;

/// Returns true when the current process runs with administrator privileges.
pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Relaunch the current executable elevated via the UAC prompt.
pub fn relaunch_as_admin() -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{PCWSTR, w};

        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let wide: Vec<u16> = exe
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("runas"),
                PCWSTR(wide.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize > 32 {
            Ok(())
        } else {
            Err("无法以管理员身份重新启动".to_string())
        }
    }
    #[cfg(not(windows))]
    {
        Err("仅支持 Windows".to_string())
    }
}

/// Open Explorer at the file's parent folder with the file selected, or open
/// the folder itself.
pub fn reveal_in_explorer(path: &Path, is_dir: bool) {
    let mut cmd = std::process::Command::new("explorer.exe");
    if is_dir {
        cmd.arg(path);
    } else {
        cmd.arg(format!("/select,{}", path.display()));
    }
    let _ = cmd.spawn();
}

/// Move a file or directory to the Windows Recycle Bin.
pub fn delete_to_recycle_bin(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        };
        use windows::Win32::UI::Shell::{
            FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FileOperation,
            IFileOperation, IShellItem, SHCreateItemFromParsingName,
        };
        use windows::core::PCWSTR;

        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let result: Result<(), String> = (|| {
                let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)
                    .map_err(|e| e.to_string())?;
                op.SetOperationFlags(
                    FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT,
                )
                .map_err(|e| e.to_string())?;
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
                    .map_err(|e| e.to_string())?;
                op.DeleteItem(&item, None).map_err(|e| e.to_string())?;
                op.PerformOperations().map_err(|e| e.to_string())?;
                if op
                    .GetAnyOperationsAborted()
                    .map_err(|e| e.to_string())?
                    .as_bool()
                {
                    return Err("操作已中止".to_string());
                }
                Ok(())
            })();
            if init.is_ok() {
                CoUninitialize();
            }
            result
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("仅支持 Windows".to_string())
    }
}
