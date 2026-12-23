use std::path::{Path, PathBuf};

use super::tree::{NodeId, Tree};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkState {
    Ready,
    /// The path is not present in the current scan result.
    Missing,
    /// The last delete attempt failed.
    Failed(String),
    /// A delete or retry operation is currently running for this item.
    Deleting,
}

#[derive(Clone, Debug)]
pub struct MarkedItem {
    pub path: PathBuf,
    /// Case-insensitive normalized path, used for deduplication and parent/child checks.
    pub key: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub node_id: Option<NodeId>,
    pub state: MarkState,
}

/// Case-insensitive key for a path on Windows, without a trailing separator.
pub fn normalize_key(path: &Path) -> String {
    path.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

/// True when `child_key` is inside `parent_key` (not equal).
fn is_inside(parent_key: &str, child_key: &str) -> bool {
    child_key.len() > parent_key.len()
        && child_key.starts_with(parent_key)
        && child_key.as_bytes()[parent_key.len()] == b'\\'
}

pub enum MarkResult {
    Added {
        removed_descendants: Vec<MarkedItem>,
    },
    AlreadyMarked,
    InsideMarkedDir(PathBuf),
}

/// Items collected for deletion. It never holds a directory and one of its
/// descendants at the same time.
#[derive(Default)]
pub struct DeleteBasket {
    items: Vec<MarkedItem>,
}

impl DeleteBasket {
    pub fn items(&self) -> &[MarkedItem] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn total_size(&self) -> u64 {
        self.items.iter().map(|item| item.size).sum()
    }

    /// Size of items that are currently ready to be deleted.
    pub fn reclaimable_size(&self) -> u64 {
        self.items
            .iter()
            .filter(|item| matches!(item.state, MarkState::Ready))
            .map(|item| item.size)
            .sum()
    }

    pub fn failed_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| matches!(item.state, MarkState::Failed(_)))
            .count()
    }

    pub fn missing_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| matches!(item.state, MarkState::Missing))
            .count()
    }

    pub fn find_key(&self, key: &str) -> Option<&MarkedItem> {
        self.items.iter().find(|item| item.key == key)
    }

    pub fn mark(&mut self, item: MarkedItem) -> MarkResult {
        if self.items.iter().any(|existing| existing.key == item.key) {
            return MarkResult::AlreadyMarked;
        }
        if let Some(ancestor) = self
            .items
            .iter()
            .find(|existing| is_inside(&existing.key, &item.key))
        {
            return MarkResult::InsideMarkedDir(ancestor.path.clone());
        }
        let mut removed_descendants = Vec::new();
        self.items.retain(|existing| {
            if is_inside(&item.key, &existing.key) {
                removed_descendants.push(existing.clone());
                false
            } else {
                true
            }
        });
        self.items.push(item);
        MarkResult::Added {
            removed_descendants,
        }
    }

    pub fn unmark_key(&mut self, key: &str) -> Option<MarkedItem> {
        let pos = self.items.iter().position(|item| item.key == key)?;
        Some(self.items.remove(pos))
    }

    #[allow(dead_code)]
    pub fn remove_index(&mut self, index: usize) -> Option<MarkedItem> {
        if index < self.items.len() {
            Some(self.items.remove(index))
        } else {
            None
        }
    }

    pub fn clear(&mut self) -> Vec<MarkedItem> {
        std::mem::take(&mut self.items)
    }

    pub fn reset_states(&mut self) {
        for item in &mut self.items {
            item.state = MarkState::Ready;
        }
    }

    pub fn set_failed(&mut self, key: &str, message: String) {
        if let Some(item) = self.items.iter_mut().find(|item| item.key == key) {
            item.state = MarkState::Failed(message);
        }
    }

    pub fn set_deleting(&mut self, key: &str) {
        if let Some(item) = self.items.iter_mut().find(|item| item.key == key) {
            item.state = MarkState::Deleting;
        }
    }

    pub fn failed_keys(&self) -> Vec<String> {
        self.items
            .iter()
            .filter(|item| matches!(item.state, MarkState::Failed(_)))
            .map(|item| item.key.clone())
            .collect()
    }

    pub fn update_node(&mut self, key: &str, node_id: NodeId, size: u64) {
        if let Some(item) = self.items.iter_mut().find(|item| item.key == key) {
            item.node_id = Some(node_id);
            item.size = size;
            item.state = MarkState::Ready;
        }
    }

    /// Refresh each item against a freshly scanned tree.
    pub fn rematch(&mut self, tree: &Tree) {
        for item in &mut self.items {
            match tree.find_by_path(&item.path) {
                Some(node_id) => {
                    item.node_id = Some(node_id);
                    item.size = tree.node(node_id).size;
                    item.state = MarkState::Ready;
                }
                None => {
                    item.node_id = None;
                    item.state = MarkState::Missing;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, size: u64) -> MarkedItem {
        let path = PathBuf::from(path);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        MarkedItem {
            key: normalize_key(&path),
            path,
            name,
            is_dir: false,
            size,
            node_id: None,
            state: MarkState::Ready,
        }
    }

    #[test]
    fn deduplicates_and_merges_parent_child() {
        let mut basket = DeleteBasket::default();
        assert!(matches!(
            basket.mark(item(r"D:\dir\a.txt", 10)),
            MarkResult::Added { .. }
        ));
        assert!(matches!(
            basket.mark(item(r"d:\DIR\A.TXT", 10)),
            MarkResult::AlreadyMarked
        ));
        assert!(matches!(
            basket.mark(item(r"D:\dir\b.txt", 20)),
            MarkResult::Added { .. }
        ));
        assert_eq!(basket.len(), 2);
        assert_eq!(basket.total_size(), 30);

        // Marking the parent removes the marked children.
        match basket.mark(item(r"D:\dir", 100)) {
            MarkResult::Added {
                removed_descendants,
            } => assert_eq!(removed_descendants.len(), 2),
            _ => panic!("expected Added"),
        }
        assert_eq!(basket.len(), 1);
        assert_eq!(basket.total_size(), 100);

        // A child of a marked directory is rejected.
        match basket.mark(item(r"D:\dir\sub\c.txt", 5)) {
            MarkResult::InsideMarkedDir(path) => assert_eq!(path, PathBuf::from(r"D:\dir")),
            _ => panic!("expected InsideMarkedDir"),
        }
        assert_eq!(basket.len(), 1);

        // A sibling with a shared prefix is not inside the marked directory.
        assert!(matches!(
            basket.mark(item(r"D:\dir2\x.txt", 7)),
            MarkResult::Added { .. }
        ));
        assert_eq!(basket.len(), 2);
    }

    #[test]
    fn remove_and_clear() {
        let mut basket = DeleteBasket::default();
        basket.mark(item(r"C:\a.bin", 3));
        basket.mark(item(r"C:\b.bin", 4));
        let removed = basket.remove_index(0).unwrap();
        assert_eq!(removed.name, "a.bin");
        assert_eq!(basket.total_size(), 4);
        assert!(
            basket
                .unmark_key(&normalize_key(Path::new(r"c:\b.bin")))
                .is_some()
        );
        assert!(basket.is_empty());
        basket.mark(item(r"C:\c.bin", 5));
        assert_eq!(basket.clear().len(), 1);
        assert!(basket.is_empty());
    }
}
