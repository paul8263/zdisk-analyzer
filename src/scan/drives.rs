use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct DriveInfo {
    pub letter: char,
    pub root: PathBuf,
    pub label: String,
    pub fs: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

impl DriveInfo {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }

    /// "C:"
    pub fn mount(&self) -> String {
        format!("{}:", self.letter)
    }

    /// "C: 系统" (falls back to "C:" when the volume has no label).
    pub fn display_name(&self) -> String {
        if self.label.is_empty() {
            self.mount()
        } else {
            format!("{} {}", self.mount(), self.label)
        }
    }
}

/// List fixed and removable drives.
pub fn list_drives() -> Vec<DriveInfo> {
    #[cfg(windows)]
    {
        list_drives_win()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
fn from_wide_nul(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(windows)]
fn list_drives_win() -> Vec<DriveInfo> {
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
    };
    use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
    use windows::core::PCWSTR;

    let mut buf = [0u16; 512];
    let len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    if len == 0 || len > buf.len() {
        return Vec::new();
    }

    let mut drives = Vec::new();
    for chunk in buf[..len].split(|&c| c == 0) {
        if chunk.is_empty() {
            continue;
        }
        let mut wide: Vec<u16> = chunk.to_vec();
        wide.push(0);
        let root_pcwstr = PCWSTR(wide.as_ptr());

        let drive_type = unsafe { GetDriveTypeW(root_pcwstr) };
        if drive_type != DRIVE_FIXED && drive_type != DRIVE_REMOVABLE {
            continue;
        }

        let mut total = 0u64;
        let mut free = 0u64;
        if unsafe { GetDiskFreeSpaceExW(root_pcwstr, None, Some(&mut total), Some(&mut free)) }
            .is_err()
        {
            continue;
        }

        let mut label_buf = [0u16; 261];
        let mut fs_buf = [0u16; 261];
        let info_ok = unsafe {
            GetVolumeInformationW(
                root_pcwstr,
                Some(&mut label_buf),
                None,
                None,
                None,
                Some(&mut fs_buf),
            )
        }
        .is_ok();

        let root_string = String::from_utf16_lossy(chunk);
        let root = PathBuf::from(&root_string);
        let letter = root_string.chars().next().unwrap_or('?');

        drives.push(DriveInfo {
            letter,
            root,
            label: if info_ok {
                from_wide_nul(&label_buf)
            } else {
                String::new()
            },
            fs: if info_ok {
                from_wide_nul(&fs_buf)
            } else {
                String::new()
            },
            total,
            free,
            removable: drive_type == DRIVE_REMOVABLE,
        });
    }
    drives.sort_by_key(|d| d.letter);
    drives
}

/// Return the filesystem name (e.g. "NTFS") of the volume containing `path`.
pub fn filesystem_of(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
        use windows::core::PCWSTR;

        let root = volume_root_of(path)?;
        let mut wide: Vec<u16> = root.encode_utf16().collect();
        wide.push(0);
        let mut fs_buf = [0u16; 261];
        let ok = unsafe {
            GetVolumeInformationW(
                PCWSTR(wide.as_ptr()),
                None,
                None,
                None,
                None,
                Some(&mut fs_buf),
            )
        }
        .is_ok();
        if ok {
            Some(from_wide_nul(&fs_buf))
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// "C:\foo\bar" -> "C:\"
pub fn volume_root_of(path: &Path) -> Option<String> {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        Some(format!("{}:\\", bytes[0] as char))
    } else {
        None
    }
}

/// True when `path` is exactly a drive root such as `C:\`.
pub fn drive_letter_of_root(path: &Path) -> Option<char> {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let rest = &s[2..];
        if rest.is_empty() || rest == "\\" || rest == "/" {
            return Some(bytes[0] as char);
        }
    }
    None
}
