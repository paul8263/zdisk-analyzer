use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::path::PathBuf;

use crate::scan::tree::{NodeId, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LargeSort {
    Size,
    Modified,
    Name,
}

#[derive(Clone, Debug)]
pub struct LargeFileEntry {
    pub node_id: NodeId,
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct LargeFilesResult {
    pub revision: u64,
    pub scope: NodeId,
    pub min_size: u64,
    pub files: Vec<LargeFileEntry>,
    pub total_files: u64,
}

/// Collect the largest files in `scope` that are at least `min_size` bytes.
pub fn collect_large_files(
    tree: &Tree,
    revision: u64,
    scope: NodeId,
    min_size: u64,
    limit: usize,
) -> LargeFilesResult {
    let limit = limit.max(1);
    let mut heap: BinaryHeap<Reverse<(u64, NodeId)>> = BinaryHeap::new();
    let mut total_files = 0u64;
    let mut stack = vec![scope];
    while let Some(id) = stack.pop() {
        let node = tree.node(id);
        if node.is_dir() {
            stack.extend(node.children.iter().copied());
            continue;
        }
        if node.size < min_size || node.size == 0 {
            continue;
        }
        total_files += 1;
        if heap.len() < limit {
            heap.push(Reverse((node.size, id)));
        } else if let Some(&Reverse((smallest, _))) = heap.peek()
            && node.size > smallest
        {
            heap.pop();
            heap.push(Reverse((node.size, id)));
        }
    }

    let mut top: Vec<(u64, NodeId)> = heap.into_iter().map(|Reverse(entry)| entry).collect();
    top.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let files = top
        .into_iter()
        .map(|(size, id)| {
            let node = tree.node(id);
            LargeFileEntry {
                node_id: id,
                name: node.name.to_string(),
                path: tree.path_of(id),
                size,
                modified: node.modified,
            }
        })
        .collect();

    LargeFilesResult {
        revision,
        scope,
        min_size,
        files,
        total_files,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::tree::{FileMetadata, NodeKind, RawNode};
    use std::path::Path;

    fn sample_tree() -> Tree {
        let root = RawNode {
            name: "root".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children: vec![
                RawNode::file("a.bin", 500, Some(10)),
                RawNode::file("b.bin", 100, Some(30)),
                RawNode::file("c.bin", 300, Some(20)),
                RawNode::file("empty.bin", 0, Some(5)),
            ],
        };
        Tree::from_raw(PathBuf::from(r"C:\data"), "data".to_string(), root)
    }

    #[test]
    fn collects_largest_files_above_threshold() {
        let tree = sample_tree();
        let result = collect_large_files(&tree, 1, 0, 150, 10);
        assert_eq!(result.total_files, 2);
        assert_eq!(result.files.len(), 2);
        assert_eq!(result.files[0].name, "a.bin");
        assert_eq!(result.files[1].name, "c.bin");
        assert_eq!(result.files[0].path, Path::new(r"C:\data\a.bin"));
    }

    #[test]
    fn respects_limit_and_zero_threshold() {
        let tree = sample_tree();
        let result = collect_large_files(&tree, 1, 0, 0, 2);
        assert_eq!(result.total_files, 3);
        assert_eq!(result.files.len(), 2);
        assert_eq!(result.files[0].size, 500);
        assert_eq!(result.files[1].size, 300);
    }
}
