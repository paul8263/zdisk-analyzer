use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use rayon::prelude::*;

use super::tree::{FileAttributes, FileMetadata, RawNode, Tree, root_display_name};
use super::{ScanContext, ScanOutcome};
use crate::util::win_path::to_long_path;

/// Standard directory traversal: walks the tree with rayon parallelism.
/// Reparse points (symlinks/junctions) are never descended into.
pub fn scan(root: &Path, ctx: &ScanContext) -> ScanOutcome {
    if !root.is_dir() {
        return ScanOutcome::Failed(crate::i18n::tr_string(
            format!("{} 不是文件夹", root.display()),
            format!("{} is not a folder", root.display()),
        ));
    }
    let root_name = root_display_name(root);
    let root_metadata = fs::metadata(to_long_path(root))
        .map(|meta| metadata_from_fs(&meta))
        .unwrap_or_default();
    let mut raw = scan_dir(root, root_name.clone(), ctx);
    raw.metadata = root_metadata;
    if ctx.is_cancelled() {
        return ScanOutcome::Cancelled;
    }
    let tree = Tree::from_raw(root.to_path_buf(), root_name, raw);
    ScanOutcome::Done(tree)
}

fn scan_dir(dir: &Path, name: String, ctx: &ScanContext) -> RawNode {
    let mut raw = RawNode::dir(name);
    if ctx.is_cancelled() {
        return raw;
    }
    ctx.dirs.fetch_add(1, Ordering::Relaxed);
    ctx.set_current(dir);

    let long_dir = to_long_path(dir);
    let read = match fs::read_dir(&long_dir) {
        Ok(rd) => rd,
        Err(_) => {
            raw.error_count += 1;
            ctx.errors.fetch_add(1, Ordering::Relaxed);
            return raw;
        }
    };

    let mut entries = Vec::new();
    for entry in read {
        match entry {
            Ok(entry) => entries.push(entry),
            Err(_) => {
                raw.error_count += 1;
                ctx.errors.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    // Avoid rayon scheduling overhead for small leaf directories, while
    // keeping parallelism when small directories contain subdirectories with
    // potentially large subtrees.
    let should_parallelize = entries.len() >= 8
        || entries
            .iter()
            .any(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    raw.children = if should_parallelize {
        entries
            .into_par_iter()
            .map(|entry| scan_entry(entry, ctx))
            .collect()
    } else {
        entries
            .into_iter()
            .map(|entry| scan_entry(entry, ctx))
            .collect()
    };
    raw
}

fn scan_entry(entry: fs::DirEntry, ctx: &ScanContext) -> RawNode {
    let name = entry.file_name().to_string_lossy().into_owned();
    if ctx.is_cancelled() {
        return RawNode::file(name, 0, None);
    }
    // `DirEntry::metadata` does not traverse symlinks; on Windows the metadata
    // is cached from the directory enumeration, so this is essentially free.
    let meta = match entry.metadata() {
        Ok(meta) => meta,
        Err(_) => {
            ctx.errors.fetch_add(1, Ordering::Relaxed);
            let mut node = RawNode::file(name, 0, None);
            node.error_count = 1;
            return node;
        }
    };

    let is_reparse = is_reparse_point(&meta);
    let metadata = metadata_from_fs(&meta);
    if meta.is_dir() {
        if is_reparse {
            // Junction / symlink / mount point: do not follow it.
            let mut raw = RawNode::dir(name);
            raw.metadata = metadata;
            return raw;
        }
        let mut raw = scan_dir(&entry.path(), name, ctx);
        raw.metadata = metadata;
        raw
    } else {
        let size = meta.len();
        let modified = meta.modified().ok().and_then(to_unix_secs);
        ctx.files.fetch_add(1, Ordering::Relaxed);
        ctx.bytes.fetch_add(size, Ordering::Relaxed);
        let mut raw = RawNode::file(name, size, modified);
        raw.metadata = metadata;
        raw
    }
}

fn metadata_from_fs(meta: &fs::Metadata) -> FileMetadata {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        FileMetadata {
            created: filetime_to_unix(meta.creation_time()),
            accessed: filetime_to_unix(meta.last_access_time()),
            attributes: FileAttributes::from_windows_flags(meta.file_attributes()),
        }
    }
    #[cfg(not(windows))]
    {
        FileMetadata {
            created: meta.created().ok().and_then(to_unix_secs),
            accessed: meta.accessed().ok().and_then(to_unix_secs),
            attributes: FileAttributes {
                readonly: meta.permissions().readonly(),
                ..Default::default()
            },
        }
    }
}

#[cfg(windows)]
fn filetime_to_unix(filetime: u64) -> Option<u64> {
    if filetime == 0 {
        return None;
    }
    // FILETIME is 100ns ticks since 1601-01-01.
    (filetime / 10_000_000).checked_sub(11_644_473_600)
}

fn is_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn to_unix_secs(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{ScanContext, ScanOutcome};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    fn make_ctx() -> ScanContext {
        let (tx, _rx) = flume::unbounded();
        ScanContext::new(Arc::new(AtomicBool::new(false)), tx)
    }

    fn temp_fixture(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("zdisk-walk-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub/deep")).unwrap();
        fs::write(dir.join("a.bin"), vec![0u8; 1000]).unwrap();
        fs::write(dir.join("sub/b.txt"), vec![0u8; 2500]).unwrap();
        fs::write(dir.join("sub/deep/c.dat"), vec![0u8; 500]).unwrap();
        dir
    }

    #[test]
    fn scans_nested_tree_and_sums_sizes() {
        let dir = temp_fixture("nested");
        let ctx = make_ctx();
        let outcome = scan(&dir, &ctx);
        let ScanOutcome::Done(tree) = outcome else {
            panic!("expected Done");
        };
        let root = tree.root_node();
        assert_eq!(root.size, 4000);
        assert_eq!(root.file_count, 3);
        assert_eq!(root.dir_count, 3); // root + sub + deep
        assert_eq!(root.error_count, 0);
        assert_eq!(ctx.files.load(Ordering::Relaxed), 3);
        assert_eq!(ctx.bytes.load(Ordering::Relaxed), 4000);
        assert_eq!(tree.total_errors, 0);
        // children are sorted by size descending
        assert_eq!(root.children.len(), 2);
        assert_eq!(tree.node(root.children[0]).name.as_ref(), "sub");
        assert_eq!(tree.node(root.children[0]).size, 3000);
        assert_eq!(tree.node(root.children[1]).name.as_ref(), "a.bin");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelled_scan_reports_cancelled() {
        let dir = temp_fixture("cancel");
        let (tx, _rx) = flume::unbounded();
        let cancel = Arc::new(AtomicBool::new(true));
        let ctx = ScanContext::new(cancel, tx);
        let outcome = scan(&dir, &ctx);
        assert!(matches!(outcome, ScanOutcome::Cancelled));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_directory_fails() {
        let ctx = make_ctx();
        let outcome = scan(
            std::path::Path::new(r"C:\definitely\not\a\real\path\zdisk"),
            &ctx,
        );
        assert!(matches!(outcome, ScanOutcome::Failed(_)));
    }
}
