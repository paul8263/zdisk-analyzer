use gpui::Rgba;

use crate::scan::tree::{NodeId, Tree};
use crate::viz::palette;

/// Minimum area (px²) of a tile that is rendered and labelled.
pub const MIN_AREA: f32 = 32.0;
pub const MIN_SIDE: f32 = 4.0;
/// Maximum number of children laid out per directory (largest first).
pub const MAX_CHILDREN: usize = 24;
pub const HEADER_HEIGHT: f32 = 18.0;
pub const HEADER_MIN_W: f32 = 36.0;
pub const HEADER_MIN_H: f32 = 26.0;
pub const INNER_INSET: f32 = 1.0;
/// Only subdivide a directory when its inner area is at least this large, so the
/// displayed nesting depth follows the space a directory actually occupies.
pub const MIN_RECURSE_W: f32 = 48.0;
pub const MIN_RECURSE_H: f32 = 48.0;
pub const MIN_RECURSE_AREA: f32 = 3000.0;
/// A directory at least this large still shows its largest children when every
/// individual child is too small to meet `MIN_AREA`.
const MIN_FALLBACK_AREA: f32 = MIN_RECURSE_AREA * 4.0;

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn area(&self) -> f32 {
        self.w.max(0.0) * self.h.max(0.0)
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct TreemapRect {
    pub node_id: NodeId,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub depth: u32,
    pub color: Rgba,
    pub is_dir: bool,
    pub color_index: usize,
    /// True for a directory with no child tiles drawn underneath it (the last
    /// displayed level, an empty directory, or one too small to subdivide).
    pub is_terminal: bool,
}

impl TreemapRect {
    pub fn area(&self) -> f32 {
        self.w.max(0.0) * self.h.max(0.0)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    pub fn header_height(&self) -> f32 {
        if self.is_dir && self.w >= HEADER_MIN_W && self.h >= HEADER_MIN_H {
            HEADER_HEIGHT
        } else {
            0.0
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TreemapLayout {
    pub rects: Vec<TreemapRect>,
    pub width: f32,
    pub height: f32,
}

impl TreemapLayout {
    /// Lay out the children of `focus` inside a `width` x `height` viewport.
    /// Rectangles are emitted parent-first (pre-order), so hit testing can scan
    /// in reverse to find the deepest node under the cursor.
    pub fn compute(tree: &Tree, focus: NodeId, width: f32, height: f32) -> Self {
        let mut layout = Self {
            rects: Vec::new(),
            width,
            height,
        };
        if width <= 0.0 || height <= 0.0 {
            return layout;
        }
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        };
        layout.layout_children(tree, focus, rect, 1, None);
        layout
    }

    fn layout_children(
        &mut self,
        tree: &Tree,
        parent: NodeId,
        rect: Rect,
        depth: u32,
        parent_color_index: Option<usize>,
    ) {
        if rect.w < MIN_SIDE || rect.h < MIN_SIDE {
            return;
        }
        let all: Vec<(NodeId, f64)> = tree
            .node(parent)
            .children
            .iter()
            .filter_map(|&id| {
                let size = tree.node(id).size;
                (size > 0).then_some((id, size as f64))
            })
            .collect();
        if all.is_empty() {
            return;
        }
        let total: f64 = all.iter().map(|item| item.1).sum();
        let rect_area = rect.area() as f64;
        if total <= 0.0 || rect_area <= 0.0 {
            return;
        }
        // Hide children too small to be seen; the remaining ones fill the rect.
        let mut items = all;
        items.sort_by(|a, b| b.1.total_cmp(&a.1));
        items.truncate(MAX_CHILDREN);
        let min_size = total * (MIN_AREA as f64) / rect_area;
        let kept: Vec<(NodeId, f64)> = items
            .iter()
            .copied()
            .filter(|item| item.1 >= min_size)
            .collect();
        if !kept.is_empty() {
            items = kept;
        } else if rect.area() < MIN_FALLBACK_AREA {
            // Every child is tiny and the directory itself has little room: leave
            // it as a single terminal tile instead of drawing noise.
            return;
        }

        let mut placed = Vec::with_capacity(items.len());
        squarify(&items, rect, &mut placed);

        for (index, (node_id, child_rect)) in placed.into_iter().enumerate() {
            // Siblings get distinct colors; deeper levels derive their colors
            // from the parent's slot so every branch has its own palette and
            // tiles never inherit the parent's hue.
            let color_index = palette::sibling_color_index(parent_color_index, index);
            let color = palette::color_for(color_index, depth);
            let node = tree.node(node_id);
            let is_dir = node.is_dir();
            let visible =
                child_rect.w >= 1.0 && child_rect.h >= 1.0 && child_rect.area() >= MIN_AREA * 0.5;
            if visible {
                let rect_index = self.rects.len();
                self.rects.push(TreemapRect {
                    node_id,
                    x: child_rect.x,
                    y: child_rect.y,
                    w: child_rect.w,
                    h: child_rect.h,
                    depth,
                    color,
                    is_dir,
                    color_index,
                    is_terminal: false,
                });
                let mut has_children_shown = false;
                if is_dir && !node.children.is_empty() {
                    let header = if child_rect.w >= HEADER_MIN_W && child_rect.h >= HEADER_MIN_H {
                        HEADER_HEIGHT
                    } else {
                        0.0
                    };
                    let inner = Rect {
                        x: child_rect.x + INNER_INSET,
                        y: child_rect.y + header + INNER_INSET,
                        w: child_rect.w - INNER_INSET * 2.0,
                        h: child_rect.h - header - INNER_INSET * 2.0,
                    };
                    if inner.w >= MIN_RECURSE_W
                        && inner.h >= MIN_RECURSE_H
                        && inner.area() >= MIN_RECURSE_AREA
                    {
                        let before = self.rects.len();
                        self.layout_children(tree, node_id, inner, depth + 1, Some(color_index));
                        has_children_shown = self.rects.len() > before;
                    }
                }
                if is_dir && !has_children_shown {
                    self.rects[rect_index].is_terminal = true;
                }
            }
        }
    }

    /// Deepest rectangle containing the point (local chart coordinates).
    pub fn hit_test(&self, x: f32, y: f32) -> Option<&TreemapRect> {
        self.rects.iter().rev().find(|r| r.contains(x, y))
    }

    /// Depth-first match for a directory header strip under the point.
    #[allow(dead_code)]
    pub fn header_hit_test(&self, x: f32, y: f32) -> Option<&TreemapRect> {
        self.rects.iter().rev().find(|r| {
            let header = r.header_height();
            header > 0.0 && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + header
        })
    }

    /// Rectangles that are large enough to carry a text label, largest first.
    /// Directories are only labelled when they have a visible header strip, so
    /// their label never spills over the children drawn underneath.
    pub fn label_candidates(&self, limit: usize) -> Vec<&TreemapRect> {
        let mut candidates: Vec<&TreemapRect> = self
            .rects
            .iter()
            .filter(|r| {
                if r.is_dir {
                    r.header_height() > 0.0 && r.w >= 64.0
                } else {
                    r.w >= 64.0 && r.h >= 20.0
                }
            })
            .collect();
        candidates.sort_by(|a, b| b.area().total_cmp(&a.area()));
        candidates.truncate(limit);
        candidates
    }
}

fn worst_ratio(areas: &[f64], row_sum: f64, side: f64) -> f64 {
    let mut max = f64::MIN;
    let mut min = f64::MAX;
    for &a in areas {
        if a > max {
            max = a;
        }
        if a < min {
            min = a;
        }
    }
    if min <= 0.0 || side <= 0.0 || row_sum <= 0.0 {
        return f64::INFINITY;
    }
    let s2 = row_sum * row_sum;
    let side2 = side * side;
    (side2 * max / s2).max(s2 / (side2 * min))
}

/// Squarified treemap (Bruls, Huizing, van Wijk). Items are laid out in the
/// given order; the output order matches the input order.
fn squarify(items: &[(NodeId, f64)], rect: Rect, out: &mut Vec<(NodeId, Rect)>) {
    let total: f64 = items.iter().map(|i| i.1).sum();
    let rect_area = rect.w as f64 * rect.h as f64;
    if total <= 0.0 || rect_area <= 0.0 {
        return;
    }
    let scale = rect_area / total;
    let areas: Vec<f64> = items.iter().map(|i| i.1 * scale).collect();

    let mut remaining = rect;
    let mut idx = 0usize;
    while idx < items.len() {
        if remaining.w <= 0.0 || remaining.h <= 0.0 {
            // No space left: emit zero-sized rectangles so output order is kept.
            for &(id, _) in &items[idx..] {
                out.push((
                    id,
                    Rect {
                        x: remaining.x,
                        y: remaining.y,
                        w: 0.0,
                        h: 0.0,
                    },
                ));
            }
            break;
        }
        let side = remaining.w.min(remaining.h) as f64;
        let mut row_end = idx + 1;
        let mut row_sum = areas[idx];
        let mut best = worst_ratio(&areas[idx..row_end], row_sum, side);
        while row_end < items.len() {
            let new_sum = row_sum + areas[row_end];
            let new_worst = worst_ratio(&areas[idx..=row_end], new_sum, side);
            if new_worst > best {
                break;
            }
            row_sum = new_sum;
            best = new_worst;
            row_end += 1;
        }

        if remaining.w >= remaining.h {
            let strip_w = ((row_sum / remaining.h as f64) as f32).clamp(0.0, remaining.w);
            let mut cy = remaining.y;
            for k in idx..row_end {
                let cell_h = if k + 1 == row_end {
                    (remaining.y + remaining.h - cy).max(0.0)
                } else {
                    (areas[k] / row_sum) as f32 * remaining.h
                };
                out.push((
                    items[k].0,
                    Rect {
                        x: remaining.x,
                        y: cy,
                        w: strip_w,
                        h: cell_h,
                    },
                ));
                cy += cell_h;
            }
            remaining.x += strip_w;
            remaining.w = (remaining.w - strip_w).max(0.0);
        } else {
            let strip_h = ((row_sum / remaining.w as f64) as f32).clamp(0.0, remaining.h);
            let mut cx = remaining.x;
            for k in idx..row_end {
                let cell_w = if k + 1 == row_end {
                    (remaining.x + remaining.w - cx).max(0.0)
                } else {
                    (areas[k] / row_sum) as f32 * remaining.w
                };
                out.push((
                    items[k].0,
                    Rect {
                        x: cx,
                        y: remaining.y,
                        w: cell_w,
                        h: strip_h,
                    },
                ));
                cx += cell_w;
            }
            remaining.y += strip_h;
            remaining.h = (remaining.h - strip_h).max(0.0);
        }
        idx = row_end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::tree::{FileMetadata, NodeKind, RawNode, Tree};
    use std::path::PathBuf;

    fn tree_from(children: Vec<RawNode>) -> Tree {
        let root = RawNode {
            name: "root".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children,
        };
        Tree::from_raw(PathBuf::from(r"C:\data"), "data".to_string(), root)
    }

    fn files(sizes: &[u64]) -> Vec<RawNode> {
        sizes
            .iter()
            .enumerate()
            .map(|(i, &s)| RawNode::file(format!("f{i}.bin"), s, None))
            .collect()
    }

    #[test]
    fn tiles_viewport_without_overlap() {
        let tree = tree_from(files(&[500, 300, 150, 40, 10]));
        let layout = TreemapLayout::compute(&tree, 0, 400.0, 300.0);
        assert_eq!(layout.rects.len(), 5);
        let area: f32 = layout.rects.iter().map(|r| r.area()).sum();
        assert!((area - 400.0 * 300.0).abs() < 1.0, "area = {area}");
        for r in &layout.rects {
            assert!(r.x >= -0.01 && r.y >= -0.01);
            assert!(r.x + r.w <= 400.01 && r.y + r.h <= 300.01);
        }
        for (i, a) in layout.rects.iter().enumerate() {
            for b in layout.rects.iter().skip(i + 1) {
                let ox = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
                let oy = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
                assert!(ox <= 0.01 || oy <= 0.01, "overlap between {a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn aspect_ratios_stay_reasonable() {
        let tree = tree_from(files(&[400, 100, 100, 100, 100, 50, 50, 50, 50]));
        let layout = TreemapLayout::compute(&tree, 0, 400.0, 400.0);
        for r in &layout.rects {
            let ratio = (r.w / r.h).max(r.h / r.w);
            assert!(ratio < 8.0, "ratio {ratio} for {:?}", r);
        }
    }

    #[test]
    fn nested_children_are_inside_parent_and_hit_tested_deepest() {
        let root = RawNode {
            name: "root".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children: vec![RawNode {
                name: "dir".into(),
                kind: NodeKind::Dir,
                size: 0,
                modified: None,
                error_count: 0,
                metadata: FileMetadata::default(),
                children: vec![RawNode::file("inner.bin", 100, None)],
            }],
        };
        let tree = Tree::from_raw(PathBuf::from(r"C:\data"), "data".to_string(), root);
        let layout = TreemapLayout::compute(&tree, 0, 300.0, 200.0);
        // parent dir + inner file
        assert_eq!(layout.rects.len(), 2);
        let dir_rect = layout.rects[0].clone();
        let file_rect = layout.rects[1].clone();
        assert_eq!(layout.rects[0].depth, 1);
        assert_eq!(layout.rects[1].depth, 2);
        assert!(file_rect.x >= dir_rect.x && file_rect.y >= dir_rect.y);
        assert!(file_rect.x + file_rect.w <= dir_rect.x + dir_rect.w + 0.01);
        assert!(file_rect.y + file_rect.h <= dir_rect.y + dir_rect.h + 0.01);
        let cx = file_rect.x + file_rect.w / 2.0;
        let cy = file_rect.y + file_rect.h / 2.0;
        let hit = layout.hit_test(cx, cy).unwrap();
        assert_eq!(hit.node_id, file_rect.node_id);
        // the header strip still hits the directory
        let hit = layout.hit_test(dir_rect.x + 2.0, dir_rect.y + 4.0).unwrap();
        assert_eq!(hit.node_id, dir_rect.node_id);
        assert!(layout.hit_test(1000.0, 1000.0).is_none());
    }

    #[test]
    fn tiny_items_are_skipped() {
        let sizes: Vec<u64> = (0..2000).map(|_| 1).collect();
        let tree = tree_from(files(&sizes));
        let layout = TreemapLayout::compute(&tree, 0, 60.0, 60.0);
        assert!(layout.rects.is_empty(), "{} rects", layout.rects.len());
    }

    #[test]
    fn nesting_follows_available_area() {
        let mut node = RawNode::file("leaf.bin", 100, None);
        for i in 0..8 {
            node = RawNode {
                name: format!("d{i}").into(),
                kind: NodeKind::Dir,
                size: 0,
                modified: None,
                error_count: 0,
                metadata: FileMetadata::default(),
                children: vec![node],
            };
        }
        let tree = tree_from(vec![node]);
        let large = TreemapLayout::compute(&tree, 0, 900.0, 700.0);
        // Large tiles keep subdividing instead of stopping at a fixed depth.
        assert_eq!(large.rects.iter().map(|r| r.depth).max(), Some(9));
        assert!(
            large
                .rects
                .iter()
                .filter(|r| r.is_dir)
                .all(|r| !r.is_terminal)
        );

        let small = TreemapLayout::compute(&tree, 0, 120.0, 100.0);
        assert!(small.rects.iter().map(|r| r.depth).max().unwrap() < 9);
        assert!(small.rects.iter().any(|r| r.is_dir && r.is_terminal));
    }

    #[test]
    fn large_dir_with_many_tiny_files_shows_top_children() {
        let sizes: Vec<u64> = (0..10_000).map(|_| 1).collect();
        let dir = RawNode {
            name: "many".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children: files(&sizes),
        };
        let tree = tree_from(vec![dir]);
        let layout = TreemapLayout::compute(&tree, 0, 600.0, 400.0);
        assert_eq!(layout.rects.len(), 1 + MAX_CHILDREN);
        assert!(!layout.rects[0].is_terminal);
    }

    #[test]
    fn small_dir_with_children_stays_terminal() {
        let dir = RawNode {
            name: "tiny".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children: vec![RawNode::file("inner.bin", 10, None)],
        };
        let tree = tree_from(vec![RawNode::file("big.bin", 990, None), dir]);
        let layout = TreemapLayout::compute(&tree, 0, 300.0, 200.0);
        let tiny = layout
            .rects
            .iter()
            .find(|r| tree.node(r.node_id).name.as_ref() == "tiny")
            .expect("tiny dir is drawn");
        assert!(tiny.is_terminal);
        assert!(
            layout
                .rects
                .iter()
                .all(|r| tree.node(r.node_id).name.as_ref() != "inner.bin")
        );
    }

    #[test]
    fn child_count_and_tile_size_are_bounded() {
        let sizes: Vec<u64> = (0..500).map(|i| (i + 1) as u64).collect();
        let tree = tree_from(files(&sizes));
        let layout = TreemapLayout::compute(&tree, 0, 800.0, 600.0);
        assert!(!layout.rects.is_empty());
        assert!(layout.rects.len() <= MAX_CHILDREN);
        assert!(layout.rects.iter().all(|r| r.area() >= MIN_AREA * 0.5));
    }

    #[test]
    fn directory_labels_require_a_header() {
        let small_dir = TreemapRect {
            node_id: 0,
            x: 0.0,
            y: 0.0,
            w: 40.0,
            h: 24.0,
            depth: 1,
            color: palette::base_color(0),
            is_dir: true,
            color_index: 0,
            is_terminal: true,
        };
        let layout = TreemapLayout {
            rects: vec![small_dir],
            width: 0.0,
            height: 0.0,
        };
        assert_eq!(layout.rects[0].header_height(), 0.0);
        assert!(layout.label_candidates(10).is_empty());
    }

    #[test]
    fn deeper_levels_use_distinct_colors() {
        let dir = |name: &str, children: Vec<RawNode>| RawNode {
            name: name.into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children,
        };
        let root = dir(
            "root",
            vec![
                dir(
                    "dir_a",
                    vec![
                        RawNode::file("a1.bin", 100, None),
                        RawNode::file("a2.bin", 100, None),
                    ],
                ),
                dir(
                    "dir_b",
                    vec![
                        RawNode::file("b1.bin", 100, None),
                        RawNode::file("b2.bin", 100, None),
                    ],
                ),
            ],
        );
        let tree = Tree::from_raw(PathBuf::from(r"C:\data"), "data".to_string(), root);
        let layout = TreemapLayout::compute(&tree, 0, 600.0, 400.0);
        let dir_a = &layout.rects[0];
        // Pre-order: dir_a, a1, a2, dir_b, b1, b2
        let a1 = &layout.rects[1];
        let a2 = &layout.rects[2];
        let dir_b = &layout.rects[3];
        assert_eq!(dir_a.depth, 1);
        assert_eq!(dir_b.depth, 1);
        assert_ne!(dir_a.color_index, dir_b.color_index);
        assert_eq!(a1.depth, 2);
        assert_eq!(a2.depth, 2);
        assert_ne!(a1.color_index, a2.color_index);
        // Children no longer inherit the parent directory's hue.
        assert_ne!(a1.color_index, dir_a.color_index);
        let rgb = |r: &TreemapRect| (r.color.r, r.color.g, r.color.b);
        assert_ne!(rgb(a1), rgb(a2));
        assert_ne!(rgb(a1), rgb(dir_a));
    }

    #[test]
    fn header_hit_test_matches_only_header_strip() {
        let root = RawNode {
            name: "root".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children: vec![RawNode {
                name: "dir".into(),
                kind: NodeKind::Dir,
                size: 0,
                modified: None,
                error_count: 0,
                metadata: FileMetadata::default(),
                children: vec![RawNode::file("inner.bin", 100, None)],
            }],
        };
        let tree = Tree::from_raw(PathBuf::from(r"C:\data"), "data".to_string(), root);
        let layout = TreemapLayout::compute(&tree, 0, 300.0, 200.0);
        let dir_rect = layout.rects[0].clone();
        let header = dir_rect.header_height();
        assert!(header > 0.0);
        let hit = layout
            .header_hit_test(dir_rect.x + 2.0, dir_rect.y + header * 0.5)
            .unwrap();
        assert_eq!(hit.node_id, dir_rect.node_id);
        // Below the header is the child tile, not a folder header.
        assert!(
            layout
                .header_hit_test(dir_rect.x + 10.0, dir_rect.y + header + 10.0)
                .is_none()
        );
        assert!(
            layout
                .header_hit_test(dir_rect.x + 2.0, dir_rect.y - 1.0)
                .is_none()
        );
    }
}
