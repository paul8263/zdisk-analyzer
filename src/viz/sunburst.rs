use std::f32::consts::TAU;

use gpui::Rgba;

use crate::scan::tree::{NodeId, Tree};
use crate::viz::palette;

/// Ring count limits for the sunburst view.
pub const MIN_RINGS: u32 = 1;
pub const MAX_RINGS: u32 = 5;
pub const DEFAULT_RINGS: u32 = 2;
/// Minimum angular width of a sector, in radians.
pub const MIN_SWEEP: f32 = 0.008;
/// Minimum arc length at the middle of the ring, in pixels.
pub const MIN_ARC_PX: f32 = 1.5;
/// Inner radius of the center disc as a fraction of the outer radius.
pub const CENTER_RATIO: f32 = 0.28;

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct Sector {
    pub node_id: NodeId,
    pub depth: u32,
    pub r0: f32,
    pub r1: f32,
    /// Angles in radians, measured from the +x axis clockwise (screen coords),
    /// in `[0, TAU]`.
    pub a0: f32,
    pub a1: f32,
    pub color: Rgba,
    pub color_index: usize,
}

#[allow(dead_code)]
impl Sector {
    pub fn sweep(&self) -> f32 {
        self.a1 - self.a0
    }

    pub fn mid_angle(&self) -> f32 {
        (self.a0 + self.a1) * 0.5
    }

    pub fn mid_radius(&self) -> f32 {
        (self.r0 + self.r1) * 0.5
    }

    pub fn contains(&self, r: f32, a: f32) -> bool {
        r >= self.r0 && r <= self.r1 && a >= self.a0 && a <= self.a1
    }
}

#[derive(Clone, Debug, Default)]
pub struct SunburstLayout {
    pub sectors: Vec<Sector>,
    pub center_x: f32,
    pub center_y: f32,
    pub center_radius: f32,
    pub outer_radius: f32,
}

impl SunburstLayout {
    /// Lay out a DaisyDisk-style sunburst: the focused node sits in the center
    /// disc, its children form the first ring, and deeper descendants occupy
    /// outer rings up to `rings` rings.
    pub fn compute(tree: &Tree, focus: NodeId, width: f32, height: f32, rings: u32) -> Self {
        let center_x = width * 0.5;
        let center_y = height * 0.5;
        let rings = rings.clamp(MIN_RINGS, MAX_RINGS);
        let outer_radius = (width * 0.5 - 8.0).min(height * 0.5 - 8.0);
        if outer_radius < 40.0 {
            return Self {
                center_x,
                center_y,
                ..Default::default()
            };
        }
        let center_radius = outer_radius * CENTER_RATIO;
        let band = (outer_radius - center_radius) / rings as f32;
        let mut layout = Self {
            sectors: Vec::new(),
            center_x,
            center_y,
            center_radius,
            outer_radius,
        };
        layout.layout_children(tree, focus, 0.0, TAU, 1, None, center_radius, band, rings);
        layout
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_children(
        &mut self,
        tree: &Tree,
        parent: NodeId,
        a0: f32,
        a1: f32,
        depth: u32,
        parent_color_index: Option<usize>,
        center_radius: f32,
        band: f32,
        max_depth: u32,
    ) {
        if depth > max_depth || a1 <= a0 {
            return;
        }
        let positive: Vec<(NodeId, u64)> = tree
            .node(parent)
            .children
            .iter()
            .filter_map(|&id| {
                let size = tree.node(id).size;
                (size > 0).then_some((id, size))
            })
            .collect();
        let total: u64 = positive.iter().map(|(_, size)| *size).sum();
        if total == 0 {
            return;
        }

        let r0 = center_radius + (depth - 1) as f32 * band;
        let r1 = r0 + band;
        let mid_r = (r0 + r1) * 0.5;
        let span = a1 - a0;
        let mut angle = a0;

        for (index, &(node_id, size)) in positive.iter().enumerate() {
            let sweep = (size as f64 / total as f64 * span as f64) as f32;
            let start = angle;
            let end = if index + 1 == positive.len() {
                a1
            } else {
                (angle + sweep).min(a1)
            };
            angle = end;

            if end - start < MIN_SWEEP || (end - start) * mid_r < MIN_ARC_PX {
                continue;
            }
            let color_index = palette::sibling_color_index(parent_color_index, index);
            let color = palette::color_for(color_index, depth);
            self.sectors.push(Sector {
                node_id,
                depth,
                r0,
                r1,
                a0: start,
                a1: end,
                color,
                color_index,
            });
            let node = tree.node(node_id);
            if depth < max_depth && node.is_dir() && !node.children.is_empty() {
                self.layout_children(
                    tree,
                    node_id,
                    start,
                    end,
                    depth + 1,
                    Some(color_index),
                    center_radius,
                    band,
                    max_depth,
                );
            }
        }
    }

    /// Hit test in local chart coordinates. Returns `None` for the center disc
    /// and for points outside the rings.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<&Sector> {
        let dx = x - self.center_x;
        let dy = y - self.center_y;
        let r = (dx * dx + dy * dy).sqrt();
        if r < self.center_radius || r > self.outer_radius {
            return None;
        }
        let mut a = dy.atan2(dx);
        if a < 0.0 {
            a += TAU;
        }
        self.sectors.iter().rev().find(|s| s.contains(r, a))
    }

    pub fn is_in_center(&self, x: f32, y: f32) -> bool {
        let dx = x - self.center_x;
        let dy = y - self.center_y;
        dx * dx + dy * dy <= self.center_radius * self.center_radius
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
    fn first_ring_covers_full_circle() {
        let tree = tree_from(files(&[500, 300, 200]));
        let layout = SunburstLayout::compute(&tree, 0, 600.0, 600.0, DEFAULT_RINGS);
        assert_eq!(layout.sectors.len(), 3);
        let total: f32 = layout.sectors.iter().map(|s| s.sweep()).sum();
        assert!((total - TAU).abs() < 1e-4, "total = {total}");
        assert!((layout.sectors[0].a0 - 0.0).abs() < 1e-6);
        assert!((layout.sectors.last().unwrap().a1 - TAU).abs() < 1e-4);
        // sizes 500/300/200 -> sweeps 2.5/1.5/1.0 rad
        assert!((layout.sectors[0].sweep() - TAU * 0.5).abs() < 1e-3);
        assert!((layout.sectors[1].sweep() - TAU * 0.3).abs() < 1e-3);
        assert!((layout.sectors[2].sweep() - TAU * 0.2).abs() < 1e-3);
        for s in &layout.sectors {
            assert!((s.r0 - layout.center_radius).abs() < 1e-3);
            assert!(s.r1 > s.r0);
        }
    }

    #[test]
    fn nested_rings_increase_radius_and_split_angles() {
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
                children: vec![
                    RawNode::file("a.bin", 300, None),
                    RawNode::file("b.bin", 100, None),
                ],
            }],
        };
        let tree = Tree::from_raw(PathBuf::from(r"C:\data"), "data".to_string(), root);
        let layout = SunburstLayout::compute(&tree, 0, 600.0, 600.0, DEFAULT_RINGS);
        assert_eq!(layout.sectors.len(), 3);
        let dir = &layout.sectors[0];
        let a = &layout.sectors[1];
        let b = &layout.sectors[2];
        assert_eq!(dir.depth, 1);
        assert_eq!(a.depth, 2);
        assert_eq!(b.depth, 2);
        assert!(a.r0 >= dir.r1 - 1e-3);
        // Children get their own colors instead of inheriting the parent's hue.
        assert_ne!(a.color_index, dir.color_index);
        assert_ne!(b.color_index, dir.color_index);
        assert_ne!(a.color_index, b.color_index);
        // parent covers the full circle, children share the parent's span 3:1
        assert!((dir.sweep() - TAU).abs() < 1e-4);
        assert!((a.a0 - dir.a0).abs() < 1e-4);
        assert!((b.a1 - dir.a1).abs() < 1e-4);
        assert!((a.sweep() / b.sweep() - 3.0).abs() < 1e-2);
    }

    #[test]
    fn single_child_chain_uses_distinct_colors_per_level() {
        let root = RawNode {
            name: "root".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children: vec![RawNode {
                name: "only".into(),
                kind: NodeKind::Dir,
                size: 0,
                modified: None,
                error_count: 0,
                metadata: FileMetadata::default(),
                children: vec![RawNode {
                    name: "nested".into(),
                    kind: NodeKind::Dir,
                    size: 0,
                    modified: None,
                    error_count: 0,
                    metadata: FileMetadata::default(),
                    children: vec![RawNode::file("leaf.bin", 100, None)],
                }],
            }],
        };
        let tree = Tree::from_raw(PathBuf::from(r"C:\data"), "data".to_string(), root);
        let layout = SunburstLayout::compute(&tree, 0, 600.0, 600.0, DEFAULT_RINGS);
        assert_eq!(layout.sectors.len(), 2);
        let colors: Vec<usize> = layout.sectors.iter().map(|s| s.color_index).collect();
        assert_ne!(colors[0], colors[1]);
    }

    #[test]
    fn hit_test_resolves_ring_angle_and_center() {
        let tree = tree_from(files(&[500, 500]));
        let layout = SunburstLayout::compute(&tree, 0, 600.0, 600.0, DEFAULT_RINGS);
        let s0 = &layout.sectors[0];
        let p = |s: &Sector| {
            let a = s.mid_angle();
            let r = s.mid_radius();
            (layout.center_x + r * a.cos(), layout.center_y + r * a.sin())
        };
        let (x, y) = p(s0);
        assert_eq!(layout.hit_test(x, y).unwrap().node_id, s0.node_id);
        let (x, y) = p(&layout.sectors[1]);
        assert_eq!(
            layout.hit_test(x, y).unwrap().node_id,
            layout.sectors[1].node_id
        );
        assert!(layout.hit_test(layout.center_x, layout.center_y).is_none());
        assert!(layout.is_in_center(layout.center_x, layout.center_y));
        assert!(layout.hit_test(0.0, 0.0).is_none());
    }

    #[test]
    fn tiny_sectors_are_skipped() {
        let sizes: Vec<u64> = (0..2000).map(|_| 1).collect();
        let tree = tree_from(files(&sizes));
        let layout = SunburstLayout::compute(&tree, 0, 600.0, 600.0, DEFAULT_RINGS);
        assert!(
            layout.sectors.len() < 50,
            "{} sectors",
            layout.sectors.len()
        );
    }

    #[test]
    fn depth_is_capped() {
        let mut node = RawNode::file("leaf.bin", 100, None);
        for i in 0..10 {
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
        let layout = SunburstLayout::compute(&tree, 0, 800.0, 800.0, MAX_RINGS);
        assert!(layout.sectors.iter().all(|s| s.depth <= MAX_RINGS));
        assert_eq!(layout.sectors.len(), MAX_RINGS as usize);
    }

    #[test]
    fn ring_setting_controls_how_many_levels_are_shown() {
        let mut node = RawNode::file("leaf.bin", 100, None);
        for i in 0..6 {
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
        let one = SunburstLayout::compute(&tree, 0, 800.0, 800.0, MIN_RINGS);
        assert_eq!(one.sectors.len(), 1);
        assert!(one.sectors.iter().all(|s| s.depth == 1));
        let three = SunburstLayout::compute(&tree, 0, 800.0, 800.0, 3);
        assert_eq!(three.sectors.len(), 3);
        assert!(three.sectors.iter().all(|s| s.depth <= 3));
        // Radii grow with the ring setting while still filling the same disc.
        assert!((three.outer_radius - one.outer_radius).abs() < 1e-3);
    }
}
