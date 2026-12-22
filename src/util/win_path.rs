use std::path::{Path, PathBuf};

/// Prefix a path with `\\?\` so Win32 file APIs can handle paths longer than
/// `MAX_PATH`. Relative paths are returned unchanged.
pub fn to_long_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if s.starts_with(r"\\?\") {
            return path.to_path_buf();
        }
        if let Some(rest) = s.strip_prefix(r"\\") {
            return PathBuf::from(format!(r"\\?\UNC\{rest}"));
        }
        if path.is_absolute() {
            return PathBuf::from(format!(r"\\?\{s}"));
        }
    }
    path.to_path_buf()
}
