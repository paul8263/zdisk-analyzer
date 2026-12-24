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

/// Relaunch the current executable elevated via the UAC prompt. The optional
/// initial path is passed to the elevated instance so it can resume scanning.
pub fn relaunch_as_admin(initial_path: Option<&Path>) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::mem::size_of;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Foundation::{CloseHandle, HWND};
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
        };
        use windows::Win32::System::Threading::WaitForInputIdle;
        use windows::Win32::UI::Shell::{
            SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
        };
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{PCWSTR, w};

        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_wide: Vec<u16> = exe
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let params = initial_path
            .map(|path| format!("\"{}\"", path.display()))
            .unwrap_or_default();
        let params_wide: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
        let lp_parameters = if params.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(params_wide.as_ptr())
        };

        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let result = (|| -> Result<(), String> {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
                hwnd: HWND::default(),
                lpVerb: w!("runas"),
                lpFile: PCWSTR(exe_wide.as_ptr()),
                lpParameters: lp_parameters,
                lpDirectory: PCWSTR::null(),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            unsafe { ShellExecuteExW(&mut info) }
                .map_err(|e| {
                    crate::i18n::tr_string(
                        format!("无法以管理员身份重新启动：{e}"),
                        format!("Failed to restart as administrator: {e}"),
                    )
                })?;
            if !info.hProcess.is_invalid() {
                unsafe {
                    // Give the elevated instance time to initialize its window
                    // loop before this process exits.
                    let _ = WaitForInputIdle(info.hProcess, 3000);
                    let _ = CloseHandle(info.hProcess);
                }
            }
            Ok(())
        })();
        if init.is_ok() {
            unsafe { CoUninitialize() };
        }
        result
    }
    #[cfg(not(windows))]
    {
        let _ = initial_path;
        Err(crate::i18n::tr("仅支持 Windows", "Only supported on Windows").to_string())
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
                    return Err(crate::i18n::tr("操作已中止", "Operation aborted").to_string());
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
        Err(crate::i18n::tr("仅支持 Windows", "Only supported on Windows").to_string())
    }
}
