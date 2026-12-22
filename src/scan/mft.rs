use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use super::drives::{drive_letter_of_root, filesystem_of};
use super::tree::{NodeId, NodeKind, Tree, extension_of, root_display_name};
use super::{ScanContext, ScanOutcome};
use crate::platform;

/// Returns `Ok(())` when the MFT fast path can be used for `path`.
pub fn can_use_mft(path: &Path) -> Result<(), String> {
    if !platform::is_admin() {
        return Err("需要管理员权限".to_string());
    }
    if drive_letter_of_root(path).is_none() {
        return Err("仅支持磁盘根目录".to_string());
    }
    match filesystem_of(path) {
        Some(fs) if fs.eq_ignore_ascii_case("NTFS") => Ok(()),
        Some(fs) => Err(format!("仅支持 NTFS（当前为 {fs}）")),
        None => Err("无法识别文件系统".to_string()),
    }
}

pub fn scan(root: &Path, ctx: &ScanContext) -> ScanOutcome {
    #[cfg(windows)]
    {
        scan_win(root, ctx)
    }
    #[cfg(not(windows))]
    {
        let _ = (root, ctx);
        ScanOutcome::Failed("MFT 扫描仅支持 Windows".to_string())
    }
}

#[cfg(windows)]
fn scan_win(root: &Path, ctx: &ScanContext) -> ScanOutcome {
    use ntfs_reader::{DefaultPathCache, FileInfo, MftScan, Volume};

    let Some(letter) = drive_letter_of_root(root) else {
        return ScanOutcome::Failed("仅支持磁盘根目录".to_string());
    };
    let device = format!(r"\\.\{letter}:");
    let volume = match Volume::new(device.as_str()) {
        Ok(volume) => volume,
        Err(e) => return ScanOutcome::Failed(format!("无法打开卷 {device}：{e}")),
    };
    let mut scan = match MftScan::new(volume) {
        Ok(scan) => scan,
        Err(e) => return ScanOutcome::Failed(format!("无法读取 MFT：{e}")),
    };

    let root_name = root_display_name(root);
    let mut tree = Tree::new(root.to_path_buf(), root_name);
    let mut dirs: HashMap<PathBuf, NodeId> = HashMap::new();
    dirs.insert(PathBuf::new(), tree.root);
    let mut cache = DefaultPathCache::new();
    let mut unresolved: u32 = 0;

    loop {
        if ctx.is_cancelled() {
            return ScanOutcome::Cancelled;
        }
        let chunk = match scan.next_chunk() {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(e) => return ScanOutcome::Failed(format!("读取 MFT 失败：{e}")),
        };
        for file in chunk.files() {
            if ctx.is_cancelled() {
                return ScanOutcome::Cancelled;
            }
            let info = FileInfo::with_cache(&file, &mut cache);
            let Some(path) = info.path.as_deref() else {
                unresolved += 1;
                ctx.errors.fetch_add(1, Ordering::Relaxed);
                continue;
            };
            let Some(rel) = strip_volume_prefix(path, letter) else {
                continue;
            };
            if rel.as_os_str().is_empty() {
                continue;
            }
            if info.is_directory {
                ensure_dir(&mut tree, &mut dirs, ctx, &rel);
                ctx.set_current(&rel);
            } else {
                let parent_rel = rel.parent().unwrap_or_else(|| Path::new(""));
                let parent = ensure_dir(&mut tree, &mut dirs, ctx, parent_rel);
                let Some(name) = rel.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                    continue;
                };
                if name.is_empty() {
                    continue;
                }
                let ext = extension_of(&name);
                let modified = info.modified.map(|dt| dt.unix_timestamp().max(0) as u64);
                tree.add_child(parent, name, NodeKind::File { ext }, info.size, modified);
                ctx.files.fetch_add(1, Ordering::Relaxed);
                ctx.bytes.fetch_add(info.size, Ordering::Relaxed);
            }
        }
    }

    tree.nodes[0].error_count += unresolved;
    tree.aggregate();
    tree.sort_children();
    ScanOutcome::Done(tree)
}

#[cfg(windows)]
fn ensure_dir(
    tree: &mut Tree,
    dirs: &mut HashMap<PathBuf, NodeId>,
    ctx: &ScanContext,
    rel: &Path,
) -> NodeId {
    if let Some(&id) = dirs.get(rel) {
        return id;
    }
    let parent_rel = rel.parent().unwrap_or_else(|| Path::new(""));
    let parent = ensure_dir(tree, dirs, ctx, parent_rel);
    let name = rel
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.is_empty() {
        return parent;
    }
    let id = tree.add_child(parent, name, NodeKind::Dir, 0, None);
    dirs.insert(rel.to_path_buf(), id);
    ctx.dirs.fetch_add(1, Ordering::Relaxed);
    id
}

/// Strip `\\.\C:\`, `\\?\C:\` or `C:\` from an MFT path.
#[cfg(windows)]
fn strip_volume_prefix(path: &Path, letter: char) -> Option<PathBuf> {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    let matches_letter = |b: u8| b.eq_ignore_ascii_case(&(letter as u8));
    if bytes.len() >= 7
        && bytes[0] == b'\\'
        && bytes[1] == b'\\'
        && (bytes[2] == b'.' || bytes[2] == b'?')
        && bytes[3] == b'\\'
        && matches_letter(bytes[4])
        && bytes[5] == b':'
        && bytes[6] == b'\\'
    {
        return Some(PathBuf::from(&s[7..]));
    }
    if bytes.len() >= 3 && matches_letter(bytes[0]) && bytes[1] == b':' && bytes[2] == b'\\' {
        return Some(PathBuf::from(&s[3..]));
    }
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn strips_device_prefix() {
        assert_eq!(
            strip_volume_prefix(Path::new(r"\\.\C:\Users\a.txt"), 'C'),
            Some(PathBuf::from(r"Users\a.txt"))
        );
        assert_eq!(
            strip_volume_prefix(Path::new(r"\\?\D:\data\x"), 'd'),
            Some(PathBuf::from(r"data\x"))
        );
        assert_eq!(
            strip_volume_prefix(Path::new(r"E:\top.bin"), 'E'),
            Some(PathBuf::from("top.bin"))
        );
        assert_eq!(
            strip_volume_prefix(Path::new(r"\\.\C:\"), 'C'),
            Some(PathBuf::new())
        );
        assert_eq!(strip_volume_prefix(Path::new(r"\\.\D:\x"), 'C'), None);
    }
}
