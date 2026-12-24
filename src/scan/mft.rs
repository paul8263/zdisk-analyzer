use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use super::drives::{drive_letter_of_root, filesystem_of};
use super::tree::{
    FileAttributes, FileMetadata, NodeId, NodeKind, Tree, extension_of, root_display_name,
};
use super::{ScanContext, ScanOutcome};
use crate::platform;

/// Records per MFT read chunk: 16 MiB with 1 KiB records.
const CHUNK_RECORDS: u64 = 16_384;
/// Low 48 bits of an NTFS file reference: the MFT record number.
const RECORD_NUMBER_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
/// How often (in directories) the progress path is rebuilt and published.
const CURRENT_PATH_INTERVAL: u64 = 64;

/// Returns `Ok(())` when the MFT fast path can be used for `path`.
pub fn can_use_mft(path: &Path) -> Result<(), String> {
    if !platform::is_admin() {
        return Err(crate::i18n::tr("需要管理员权限", "Administrator privileges required").to_string());
    }
    if drive_letter_of_root(path).is_none() {
        return Err(crate::i18n::tr("仅支持磁盘根目录", "Only drive roots are supported").to_string());
    }
    match filesystem_of(path) {
        Some(fs) if fs.eq_ignore_ascii_case("NTFS") => Ok(()),
        Some(fs) => Err(crate::i18n::tr_string(
            format!("仅支持 NTFS（当前为 {fs}）"),
            format!("Only NTFS is supported (current: {fs})"),
        )),
        None => Err(crate::i18n::tr("无法识别文件系统", "Unrecognized file system").to_string()),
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
        ScanOutcome::Failed(crate::i18n::tr("MFT 扫描仅支持 Windows", "MFT scan is only supported on Windows").to_string())
    }
}

#[cfg(windows)]
struct MftLink {
    parent_ref: u64,
}

#[cfg(windows)]
struct MftFileMeta {
    name: String,
    parent_ref: u64,
    is_dir: bool,
    size: u64,
    modified: Option<u64>,
    metadata: FileMetadata,
}

#[cfg(windows)]
struct AttrSummary {
    best_name: Option<ntfs_reader::NtfsFileName>,
    size: u64,
    standard_information: Option<ntfs_reader::NtfsStandardInformation>,
    has_attribute_list: bool,
}

#[cfg(windows)]
fn scan_attributes<'a>(
    attributes: impl Iterator<Item = ntfs_reader::NtfsAttribute<'a>>,
) -> AttrSummary {
    use ntfs_reader::{NtfsAttributeType, NtfsFileNamespace};

    let mut best_name = None;
    let mut best_is_win32 = false;
    let mut size = 0u64;
    let mut standard_information = None;
    let mut has_attribute_list = false;
    for attribute in attributes {
        match attribute.attribute_type() {
            Some(NtfsAttributeType::StandardInformation) => {
                standard_information = attribute.standard_information();
            }
            Some(NtfsAttributeType::Data) if attribute.name().is_none() => {
                if let Some(value_size) = attribute.value_size() {
                    size = value_size;
                }
            }
            Some(NtfsAttributeType::FileName) if !best_is_win32 => {
                if let Some(candidate) = attribute.file_name() {
                    let is_win32 = matches!(
                        candidate.namespace(),
                        Some(NtfsFileNamespace::Win32 | NtfsFileNamespace::Win32AndDos)
                    );
                    if is_win32 || best_name.is_none() {
                        best_name = Some(candidate);
                        best_is_win32 = is_win32;
                    }
                }
            }
            Some(NtfsAttributeType::AttributeList) => {
                has_attribute_list = true;
            }
            _ => {}
        }
    }
    AttrSummary {
        best_name,
        size,
        standard_information,
        has_attribute_list,
    }
}

/// Read the attributes needed for the tree in a single pass, without resolving
/// the full path (the tree is linked by MFT record number instead). Most files
/// have all attributes in their base record; only files with an attribute list
/// pay for walking extension records too.
#[cfg(windows)]
fn read_meta(file: &ntfs_reader::NtfsFile<'_>) -> Option<MftFileMeta> {
    let mut summary = scan_attributes(file.record_attributes());
    if summary.has_attribute_list {
        summary = scan_attributes(file.attributes());
    }
    let name = summary.best_name?;
    let parent_ref = name.parent_reference();
    let (created, modified, accessed, attributes) = match summary.standard_information {
        Some(info) => (
            Some(info.created().unix_timestamp().max(0) as u64),
            Some(info.modified().unix_timestamp().max(0) as u64),
            Some(info.accessed().unix_timestamp().max(0) as u64),
            FileAttributes::from_windows_flags(info.file_attributes()),
        ),
        None => (None, None, None, FileAttributes::default()),
    };
    Some(MftFileMeta {
        name: name.to_string(),
        parent_ref,
        is_dir: file.is_directory(),
        size: summary.size,
        modified,
        metadata: FileMetadata {
            created,
            accessed,
            attributes,
        },
    })
}

/// Best-effort path for the progress display, rebuilt only occasionally from
/// the already linked nodes; never used for the final tree.
#[cfg(windows)]
fn current_path(
    tree: &Tree,
    links: &[MftLink],
    dirs: &HashMap<u64, (NodeId, u64)>,
    node_id: NodeId,
    root: &Path,
) -> PathBuf {
    use ntfs_reader::ROOT_RECORD;

    let mut parts: Vec<&str> = Vec::new();
    let mut cur = node_id;
    let mut guard = 0u32;
    while cur != tree.root && guard < 128 {
        let node = &tree.nodes[cur as usize];
        parts.push(&node.name);
        let parent_num = links[cur as usize].parent_ref & RECORD_NUMBER_MASK;
        if parent_num == ROOT_RECORD {
            break;
        }
        match dirs.get(&parent_num) {
            Some(&(parent, _)) => cur = parent,
            None => break,
        }
        guard += 1;
    }
    let mut path = root.to_path_buf();
    for part in parts.into_iter().rev() {
        path.push(part);
    }
    path
}

#[cfg(windows)]
fn scan_win(root: &Path, ctx: &ScanContext) -> ScanOutcome {
    use ntfs_reader::{FIRST_NORMAL_RECORD, MftScan, ROOT_RECORD, Volume};

    let Some(letter) = drive_letter_of_root(root) else {
        return ScanOutcome::Failed(
            crate::i18n::tr("仅支持磁盘根目录", "Only drive roots are supported").to_string(),
        );
    };
    let device = format!(r"\\.\{letter}:");
    let volume = match Volume::new(device.as_str()) {
        Ok(volume) => volume,
        Err(e) => {
            return ScanOutcome::Failed(crate::i18n::tr_string(
                format!("无法打开卷 {device}：{e}"),
                format!("Unable to open volume {device}: {e}"),
            ));
        }
    };
    let mut scan = match MftScan::with_chunk_records(volume, CHUNK_RECORDS) {
        Ok(scan) => scan,
        Err(e) => {
            return ScanOutcome::Failed(crate::i18n::tr_string(
                format!("无法读取 MFT：{e}"),
                format!("Unable to read MFT: {e}"),
            ));
        }
    };

    let record_count = scan.record_count();
    let root_name = root_display_name(root);
    let mut tree = Tree::new(root.to_path_buf(), root_name);
    // Slot 0 mirrors the tree root; every added node gets a matching slot.
    let mut links: Vec<MftLink> = vec![MftLink { parent_ref: 0 }];
    let reserve = record_count.min(262_144) as usize;
    tree.nodes.reserve(reserve);
    links.reserve(reserve);
    let mut dirs: HashMap<u64, (NodeId, u64)> =
        HashMap::with_capacity((record_count / 8).min(1_000_000) as usize);
    let mut root_ref: Option<u64> = None;
    let mut skipped_no_name: u64 = 0;
    let mut dirs_seen: u64 = 0;
    let mut first_chunk = true;

    loop {
        if ctx.is_cancelled() {
            return ScanOutcome::Cancelled;
        }
        let chunk = match scan.next_chunk() {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(e) => {
                return ScanOutcome::Failed(crate::i18n::tr_string(
                    format!("读取 MFT 失败：{e}"),
                    format!("Failed to read MFT: {e}"),
                ));
            }
        };

        if first_chunk {
            first_chunk = false;
            if let Some(root_file) = chunk.record(ROOT_RECORD) {
                root_ref = Some(root_file.reference());
            }
            // System directories (such as $Extend) live below
            // FIRST_NORMAL_RECORD and are not yielded by chunk.files(); add
            // them so their children can still be linked.
            let range = chunk.records();
            let sys_end = FIRST_NORMAL_RECORD.min(range.end);
            for number in range.start..sys_end {
                if number == ROOT_RECORD {
                    continue;
                }
                let Some(sys_file) = chunk.record(number) else {
                    continue;
                };
                if !sys_file.is_directory() {
                    continue;
                }
                let Some(meta) = read_meta(&sys_file) else {
                    continue;
                };
                let Some(parent_ref) = root_ref else {
                    continue;
                };
                let metadata = meta.metadata;
                let id = tree.add_detached(meta.name, NodeKind::Dir, 0, None);
                tree.node_mut(id).metadata = metadata;
                links.push(MftLink { parent_ref });
                dirs.insert(number, (id, sys_file.reference()));
                dirs_seen += 1;
            }
        }

        let mut chunk_files: u64 = 0;
        let mut chunk_dirs: u64 = 0;
        let mut chunk_bytes: u64 = 0;

        for file in chunk.files() {
            if ctx.is_cancelled() {
                return ScanOutcome::Cancelled;
            }
            let Some(meta) = read_meta(&file) else {
                skipped_no_name += 1;
                continue;
            };
            let record = file.number();
            if meta.is_dir {
                let metadata = meta.metadata;
                let id = tree.add_detached(meta.name, NodeKind::Dir, 0, None);
                tree.node_mut(id).metadata = metadata;
                links.push(MftLink {
                    parent_ref: meta.parent_ref,
                });
                dirs.insert(record, (id, file.reference()));
                chunk_dirs += 1;
                dirs_seen += 1;
                if dirs_seen % CURRENT_PATH_INTERVAL == 1 {
                    let path = current_path(&tree, &links, &dirs, id, root);
                    ctx.set_current(&path);
                }
            } else {
                let ext = extension_of(&meta.name);
                let metadata = meta.metadata;
                let id =
                    tree.add_detached(meta.name, NodeKind::File { ext }, meta.size, meta.modified);
                tree.node_mut(id).metadata = metadata;
                links.push(MftLink {
                    parent_ref: meta.parent_ref,
                });
                chunk_files += 1;
                chunk_bytes += meta.size;
            }
        }

        ctx.files.fetch_add(chunk_files, Ordering::Relaxed);
        ctx.dirs.fetch_add(chunk_dirs, Ordering::Relaxed);
        ctx.bytes.fetch_add(chunk_bytes, Ordering::Relaxed);
    }

    // Link every node to its parent now that all live directories are known.
    for node_id in 1..tree.nodes.len() as NodeId {
        let link = &links[node_id as usize];
        let parent_num = link.parent_ref & RECORD_NUMBER_MASK;
        if parent_num == ROOT_RECORD {
            if root_ref == Some(link.parent_ref) {
                tree.attach_child(tree.root, node_id);
            }
        } else if let Some(&(parent_id, parent_node_ref)) = dirs.get(&parent_num)
            && parent_node_ref == link.parent_ref
        {
            tree.attach_child(parent_id, node_id);
        }
    }

    let unreachable = tree.aggregate_from_root();
    let errors = (skipped_no_name + unreachable as u64).min(u32::MAX as u64) as u32;
    tree.nodes[0].error_count += errors;
    tree.total_errors = tree.nodes[0].error_count as u64;
    tree.sort_children();
    ScanOutcome::Done(tree)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn extension_like_helpers() {
        assert_eq!(extension_of("Photo.JPG").as_deref(), Some("jpg"));
        assert_eq!(extension_of("README"), None);
        assert_eq!(extension_of(".gitignore"), None);
        assert_eq!(extension_of("a."), None);
    }
}
