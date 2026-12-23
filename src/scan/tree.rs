use std::path::{Path, PathBuf};

pub type NodeId = u32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Dir,
    File { ext: Option<String> },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileAttributes {
    pub readonly: bool,
    pub hidden: bool,
    pub system: bool,
    pub archive: bool,
    pub compressed: bool,
    pub sparse: bool,
    pub reparse_point: bool,
    pub encrypted: bool,
    pub offline: bool,
    pub temporary: bool,
}

impl FileAttributes {
    pub fn from_windows_flags(flags: u32) -> Self {
        Self {
            readonly: flags & 0x0001 != 0,
            hidden: flags & 0x0002 != 0,
            system: flags & 0x0004 != 0,
            archive: flags & 0x0020 != 0,
            temporary: flags & 0x0100 != 0,
            sparse: flags & 0x0200 != 0,
            reparse_point: flags & 0x0400 != 0,
            compressed: flags & 0x0800 != 0,
            offline: flags & 0x1000 != 0,
            encrypted: flags & 0x4000 != 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.readonly
            && !self.hidden
            && !self.system
            && !self.archive
            && !self.compressed
            && !self.sparse
            && !self.reparse_point
            && !self.encrypted
            && !self.offline
            && !self.temporary
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileMetadata {
    pub created: Option<u64>,
    pub accessed: Option<u64>,
    pub attributes: FileAttributes,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub parent: Option<NodeId>,
    pub name: Box<str>,
    /// For directories: aggregated size of the whole subtree.
    /// For files: the file size.
    pub size: u64,
    pub kind: NodeKind,
    pub file_count: u32,
    pub dir_count: u32,
    /// Read errors inside this subtree (for a directory, including its own).
    pub error_count: u32,
    /// Modification time as Unix seconds (files only).
    pub modified: Option<u64>,
    pub metadata: FileMetadata,
    pub children: Vec<NodeId>,
}

impl Node {
    pub fn is_dir(&self) -> bool {
        matches!(self.kind, NodeKind::Dir)
    }
}

/// A directory tree built during a scan, before being flattened into a `Tree`.
#[derive(Debug)]
pub struct RawNode {
    pub name: Box<str>,
    pub kind: NodeKind,
    pub size: u64,
    pub modified: Option<u64>,
    pub metadata: FileMetadata,
    pub error_count: u32,
    pub children: Vec<RawNode>,
}

impl RawNode {
    pub fn dir(name: impl Into<Box<str>>) -> Self {
        Self {
            name: name.into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            metadata: FileMetadata::default(),
            error_count: 0,
            children: Vec::new(),
        }
    }

    pub fn file(name: impl Into<Box<str>>, size: u64, modified: Option<u64>) -> Self {
        let name = name.into();
        let ext = extension_of(&name);
        Self {
            name,
            kind: NodeKind::File { ext },
            size,
            modified,
            metadata: FileMetadata::default(),
            error_count: 0,
            children: Vec::new(),
        }
    }
}

pub fn extension_of(name: &str) -> Option<String> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 == name.len() {
        return None;
    }
    Some(name[dot + 1..].to_lowercase())
}

pub fn root_display_name(path: &Path) -> String {
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.to_string_lossy().into_owned(),
    }
}

#[derive(Clone, Debug)]
pub struct Tree {
    /// Always 0.
    pub root: NodeId,
    pub root_path: PathBuf,
    pub nodes: Vec<Node>,
    pub total_errors: u64,
}

impl Tree {
    pub fn new(root_path: PathBuf, root_name: String) -> Self {
        let root = Node {
            parent: None,
            name: root_name.into_boxed_str(),
            size: 0,
            kind: NodeKind::Dir,
            file_count: 0,
            dir_count: 0,
            error_count: 0,
            modified: None,
            metadata: FileMetadata::default(),
            children: Vec::new(),
        };
        Self {
            root: 0,
            root_path,
            nodes: vec![root],
            total_errors: 0,
        }
    }

    /// Flatten a scanned `RawNode` tree (whose root represents the scan root)
    /// into the arena. `raw.children` become the children of node 0.
    pub fn from_raw(root_path: PathBuf, root_name: String, raw: RawNode) -> Self {
        let mut tree = Tree::new(root_path, root_name);
        tree.nodes[0].error_count = raw.error_count;
        for child in raw.children {
            tree.push_raw(0, child);
        }
        tree.aggregate();
        tree.sort_children();
        tree
    }

    fn push_raw(&mut self, parent: NodeId, raw: RawNode) -> NodeId {
        let RawNode {
            name,
            kind,
            size,
            modified,
            metadata,
            error_count,
            children,
        } = raw;
        let is_dir = matches!(kind, NodeKind::Dir);
        let id = self.nodes.len() as NodeId;
        self.nodes.push(Node {
            parent: Some(parent),
            name,
            size: if is_dir { 0 } else { size },
            kind,
            file_count: if is_dir { 0 } else { 1 },
            dir_count: if is_dir { 1 } else { 0 },
            error_count,
            modified,
            metadata,
            children: Vec::new(),
        });
        self.nodes[parent as usize].children.push(id);
        let mut child_ids = Vec::with_capacity(children.len());
        for child in children {
            child_ids.push(self.push_raw(id, child));
        }
        self.nodes[id as usize].children = child_ids;
        id
    }

    /// Add a child node directly to the arena. Directory sizes are filled in
    /// later by [`Tree::aggregate`].
    #[allow(dead_code)]
    pub fn add_child(
        &mut self,
        parent: NodeId,
        name: impl Into<Box<str>>,
        kind: NodeKind,
        size: u64,
        modified: Option<u64>,
    ) -> NodeId {
        let is_dir = matches!(kind, NodeKind::Dir);
        let id = self.nodes.len() as NodeId;
        self.nodes.push(Node {
            parent: Some(parent),
            name: name.into(),
            size: if is_dir { 0 } else { size },
            kind,
            file_count: if is_dir { 0 } else { 1 },
            dir_count: if is_dir { 1 } else { 0 },
            error_count: 0,
            modified,
            metadata: FileMetadata::default(),
            children: Vec::new(),
        });
        self.nodes[parent as usize].children.push(id);
        id
    }

    /// Add a node without attaching it to a parent yet. Call
    /// [`Tree::attach_child`] once the parent is known, then aggregate with
    /// [`Tree::aggregate_from_root`].
    pub fn add_detached(
        &mut self,
        name: impl Into<Box<str>>,
        kind: NodeKind,
        size: u64,
        modified: Option<u64>,
    ) -> NodeId {
        let is_dir = matches!(kind, NodeKind::Dir);
        let id = self.nodes.len() as NodeId;
        self.nodes.push(Node {
            parent: None,
            name: name.into(),
            size: if is_dir { 0 } else { size },
            kind,
            file_count: if is_dir { 0 } else { 1 },
            dir_count: if is_dir { 1 } else { 0 },
            error_count: 0,
            modified,
            metadata: FileMetadata::default(),
            children: Vec::new(),
        });
        id
    }

    /// Attach a previously detached node to `parent`.
    pub fn attach_child(&mut self, parent: NodeId, child: NodeId) {
        self.nodes[child as usize].parent = Some(parent);
        self.nodes[parent as usize].children.push(child);
    }

    /// Aggregate child sizes/counts upward. Nodes must be in pre-order
    /// (every parent id is smaller than all of its descendants), which is
    /// guaranteed by `from_raw` and `add_child`. Call once after building.
    pub fn aggregate(&mut self) {
        for id in (1..self.nodes.len()).rev() {
            let (parent, size, files, dirs, errors) = {
                let node = &self.nodes[id];
                (
                    node.parent.expect("non-root node must have a parent"),
                    node.size,
                    node.file_count,
                    node.dir_count,
                    node.error_count,
                )
            };
            let parent_node = &mut self.nodes[parent as usize];
            parent_node.size += size;
            parent_node.file_count += files;
            parent_node.dir_count += dirs;
            parent_node.error_count += errors;
        }
        self.nodes[0].dir_count += 1;
        self.total_errors = self.nodes[0].error_count as u64;
    }

    /// Aggregate sizes/counts from the root, so node ids need not be in
    /// parent-before-child order. Only nodes reachable from the root take part.
    /// Returns the number of detached/unreachable nodes.
    pub fn aggregate_from_root(&mut self) -> usize {
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![self.root];
        while let Some(id) = stack.pop() {
            order.push(id);
            stack.extend_from_slice(&self.nodes[id as usize].children);
        }
        for &id in order.iter().rev() {
            if id == self.root {
                continue;
            }
            let (parent, size, files, dirs, errors) = {
                let node = &self.nodes[id as usize];
                (
                    node.parent
                        .expect("reachable non-root node must have a parent"),
                    node.size,
                    node.file_count,
                    node.dir_count,
                    node.error_count,
                )
            };
            let parent_node = &mut self.nodes[parent as usize];
            parent_node.size += size;
            parent_node.file_count += files;
            parent_node.dir_count += dirs;
            parent_node.error_count += errors;
        }
        self.nodes[0].dir_count += 1;
        self.total_errors = self.nodes[0].error_count as u64;
        self.nodes.len() - order.len()
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id as usize]
    }

    #[allow(dead_code)]
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id as usize]
    }

    pub fn root_node(&self) -> &Node {
        &self.nodes[0]
    }

    /// Sort every node's children by size, descending.
    pub fn sort_children(&mut self) {
        for i in 0..self.nodes.len() {
            let mut kids = std::mem::take(&mut self.nodes[i].children);
            kids.sort_by(|&a, &b| {
                self.nodes[b as usize]
                    .size
                    .cmp(&self.nodes[a as usize].size)
                    .then_with(|| {
                        self.nodes[a as usize]
                            .name
                            .cmp(&self.nodes[b as usize].name)
                    })
            });
            self.nodes[i].children = kids;
        }
    }

    /// Full filesystem path of a node, reconstructed from parent links.
    pub fn path_of(&self, id: NodeId) -> PathBuf {
        if id == self.root {
            return self.root_path.clone();
        }
        let mut parts: Vec<&str> = Vec::new();
        let mut cur = id;
        while cur != self.root {
            let node = &self.nodes[cur as usize];
            parts.push(&node.name);
            match node.parent {
                Some(p) => cur = p,
                None => break,
            }
        }
        let mut path = self.root_path.clone();
        for part in parts.into_iter().rev() {
            path.push(part);
        }
        path
    }

    /// Find a node by its full path, which must be inside `root_path`.
    pub fn find_by_path(&self, path: &Path) -> Option<NodeId> {
        let rel = path.strip_prefix(&self.root_path).ok()?;
        let mut cur = self.root;
        for component in rel.components() {
            let std::path::Component::Normal(part) = component else {
                return None;
            };
            let part = part.to_string_lossy();
            let next = self.nodes[cur as usize]
                .children
                .iter()
                .copied()
                .find(|&cid| self.nodes[cid as usize].name.as_ref() == part.as_ref())?;
            cur = next;
        }
        Some(cur)
    }

    /// Path from the root to `id`, inclusive.
    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = Some(id);
        while let Some(nid) = cur {
            out.push(nid);
            cur = self.nodes[nid as usize].parent;
        }
        out.reverse();
        out
    }

    pub fn is_ancestor(&self, ancestor: NodeId, id: NodeId) -> bool {
        let mut cur = Some(id);
        while let Some(nid) = cur {
            if nid == ancestor {
                return true;
            }
            cur = self.nodes[nid as usize].parent;
        }
        false
    }

    /// Detach a node and its whole subtree from the tree, updating all ancestor
    /// sizes and counts. The arena entries stay allocated (ids remain stable)
    /// but become unreachable. Returns information about what was removed.
    pub fn remove_subtree(&mut self, id: NodeId) -> Option<RemovedInfo> {
        if id == self.root || id as usize >= self.nodes.len() {
            return None;
        }
        let parent = self.nodes[id as usize].parent?;
        let info = RemovedInfo {
            size: self.nodes[id as usize].size,
            file_count: self.nodes[id as usize].file_count,
            dir_count: self.nodes[id as usize].dir_count,
            error_count: self.nodes[id as usize].error_count,
        };
        // Detach the subtree root from its parent chain so `is_ancestor` and
        // `path_of` no longer consider it part of the tree.
        self.nodes[id as usize].parent = None;
        if let Some(pos) = self.nodes[parent as usize]
            .children
            .iter()
            .position(|&c| c == id)
        {
            self.nodes[parent as usize].children.remove(pos);
        }
        let mut cur = Some(parent);
        while let Some(nid) = cur {
            let node = &mut self.nodes[nid as usize];
            node.size = node.size.saturating_sub(info.size);
            node.file_count = node.file_count.saturating_sub(info.file_count);
            node.dir_count = node.dir_count.saturating_sub(info.dir_count);
            node.error_count = node.error_count.saturating_sub(info.error_count);
            cur = node.parent;
        }
        Some(info)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemovedInfo {
    pub size: u64,
    pub file_count: u32,
    pub dir_count: u32,
    pub error_count: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Tree {
        // root
        // ├── big (dir): 100 + 50 = 150
        // │   ├── a.bin (100)
        // │   └── sub (dir): 50
        // │       └── b.txt (50)
        // └── c.log (30)
        let root = RawNode {
            name: "root".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children: vec![
                RawNode {
                    name: "big".into(),
                    kind: NodeKind::Dir,
                    size: 0,
                    modified: None,
                    error_count: 0,
                    metadata: FileMetadata::default(),
                    children: vec![
                        RawNode::file("a.bin", 100, Some(10)),
                        RawNode {
                            name: "sub".into(),
                            kind: NodeKind::Dir,
                            size: 0,
                            modified: None,
                            error_count: 0,
                            metadata: FileMetadata::default(),
                            children: vec![RawNode::file("b.txt", 50, Some(20))],
                        },
                    ],
                },
                RawNode::file("c.log", 30, None),
            ],
        };
        Tree::from_raw(PathBuf::from(r"C:\data"), "data".to_string(), root)
    }

    #[test]
    fn aggregates_sizes_and_counts() {
        let tree = sample();
        let root = tree.root_node();
        assert_eq!(root.size, 180);
        assert_eq!(root.file_count, 3);
        assert_eq!(root.dir_count, 3); // root + big + sub
        assert_eq!(tree.total_errors, 0);
        // children are sorted by size descending
        let names: Vec<&str> = root
            .children
            .iter()
            .map(|&id| tree.node(id).name.as_ref())
            .collect();
        assert_eq!(names, vec!["big", "c.log"]);
    }

    #[test]
    fn rebuilds_paths() {
        let tree = sample();
        let big = tree.root_node().children[0];
        let sub = tree.node(big).children[1];
        let b = tree.node(sub).children[0];
        assert_eq!(tree.node(b).name.as_ref(), "b.txt");
        assert_eq!(tree.path_of(b), PathBuf::from(r"C:\data\big\sub\b.txt"));
        assert_eq!(tree.path_of(tree.root), PathBuf::from(r"C:\data"));
    }

    #[test]
    fn ancestors_walks_to_root() {
        let tree = sample();
        let big = tree.root_node().children[0];
        let sub = tree.node(big).children[1];
        let chain = tree.ancestors(sub);
        assert_eq!(chain.len(), 3);
        assert_eq!(chain[0], tree.root);
        assert_eq!(chain[2], sub);
        assert!(tree.is_ancestor(tree.root, sub));
        assert!(!tree.is_ancestor(sub, big));
    }

    #[test]
    fn removes_subtree_and_updates_ancestors() {
        let mut tree = sample();
        let big = tree.root_node().children[0];
        let sub = tree.node(big).children[1];
        let removed = tree.remove_subtree(sub).unwrap();
        assert_eq!(removed.size, 50);
        assert_eq!(removed.dir_count, 1); // sub itself
        assert_eq!(tree.root_node().size, 130);
        assert_eq!(tree.root_node().file_count, 2);
        assert_eq!(tree.root_node().dir_count, 2); // root + big
        assert_eq!(tree.node(big).size, 100);
        assert_eq!(tree.node(big).children.len(), 1);
        // the root itself cannot be removed
        assert!(tree.remove_subtree(tree.root).is_none());
    }

    #[test]
    fn extension_is_lowercased() {
        assert_eq!(extension_of("Photo.JPG").as_deref(), Some("jpg"));
        assert_eq!(extension_of("README"), None);
        assert_eq!(extension_of(".gitignore"), None);
    }

    #[test]
    fn detached_nodes_link_in_any_order_and_aggregate() {
        let mut tree = Tree::new(PathBuf::from(r"C:\data"), "data".to_string());
        // Create the child before its parent so parent ids are not smaller.
        let nested = tree.add_detached(
            "b.txt",
            NodeKind::File {
                ext: Some("txt".into()),
            },
            40,
            None,
        );
        let sub = tree.add_detached("sub", NodeKind::Dir, 0, None);
        let file = tree.add_detached(
            "a.bin",
            NodeKind::File {
                ext: Some("bin".into()),
            },
            100,
            None,
        );
        let _orphan = tree.add_detached(
            "orphan.bin",
            NodeKind::File {
                ext: Some("bin".into()),
            },
            999,
            None,
        );
        tree.attach_child(sub, nested);
        tree.attach_child(tree.root, sub);
        tree.attach_child(tree.root, file);

        let unreachable = tree.aggregate_from_root();
        assert_eq!(unreachable, 1);
        tree.sort_children();
        let root = tree.root_node();
        assert_eq!(root.size, 140);
        assert_eq!(root.file_count, 2);
        assert_eq!(root.dir_count, 2); // root + sub
        assert_eq!(tree.node(sub).size, 40);
        assert_eq!(tree.path_of(nested), PathBuf::from(r"C:\data\sub\b.txt"));
    }
}
