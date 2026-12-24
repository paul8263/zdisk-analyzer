use std::cell::RefCell;
use std::collections::HashSet;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, BorderStyle, Bounds, Context, Corners, FontWeight, Hsla, IntoElement,
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, Path, PathBuilder, Pixels, Point,
    Rgba, Window, canvas, div, point, px, quad, rgb, rgba, size, svg,
};

use crate::app::{AppView, ScanState};
use crate::i18n;
use crate::scan::ScanMode;
use crate::scan::tree::NodeId;
use crate::ui::icons;
use crate::ui::{
    TITLEBAR_H, TOOLBAR_H, accent, accent_hover, bg_chart, bg_panel, bg_panel_alt, border,
    button_base, danger, danger_button, text_muted, text_primary, text_secondary, toggle_button,
};
use crate::util::format::{format_bytes, format_count, format_percent};
use crate::viz::ViewMode;
use crate::viz::palette;
use crate::viz::sunburst::{MAX_RINGS, MIN_RINGS, SunburstLayout};
use crate::viz::treemap::{Rect, TreemapLayout};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartKey {
    pub revision: u64,
    pub focus: NodeId,
    pub mode: ViewMode,
    pub rings: u32,
    pub width_bits: u32,
    pub height_bits: u32,
}

#[derive(Clone)]
pub enum ChartLayout {
    Treemap(Rc<TreemapLayout>),
    Sunburst(Rc<SunburstLayout>),
}

#[derive(Default)]
pub struct ChartState {
    pub layout: Option<ChartLayout>,
    pub key: Option<ChartKey>,
    sunburst_paths: Option<Rc<SunburstPathCache>>,
    hatch_cache: Option<Rc<HatchCache>>,
}

pub const SUNBURST_ANIM_DURATION: Duration = Duration::from_millis(260);
pub const TREEMAP_ANIM_DURATION: Duration = Duration::from_millis(260);
pub const SELECTION_ANIM_DURATION: Duration = Duration::from_millis(220);

/// Active fade between an old and new selection (either side may be `None`).
#[derive(Clone)]
pub struct SelectionAnim {
    pub from: Option<NodeId>,
    pub to: Option<NodeId>,
    pub start: Instant,
}

/// Per-node selection strength derived from `SelectionAnim` (0..=1).
#[derive(Clone, Copy)]
struct SelectionVisual {
    from: Option<NodeId>,
    to: Option<NodeId>,
    progress: f32,
    /// Strength of the spotlight dimming applied to non-selected nodes.
    spotlight: f32,
}

impl SelectionVisual {
    fn none() -> Self {
        Self {
            from: None,
            to: None,
            progress: 1.0,
            spotlight: 0.0,
        }
    }

    fn strength(&self, node_id: NodeId) -> f32 {
        if self.to == Some(node_id) {
            self.progress.clamp(0.0, 1.0)
        } else if self.from == Some(node_id) {
            (1.0 - self.progress).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Soft glow layers around a highlighted node, from the inner halo outward.
const GLOW_LAYER_ALPHA: [f32; 8] = [0.30, 0.22, 0.16, 0.11, 0.075, 0.05, 0.032, 0.02];
const GLOW_LAYER_WIDTH: f32 = 4.0;
const SPOTLIGHT_DIM: f32 = 0.28;
const SPOTLIGHT_COLOR: u32 = 0x06080c;
const SELECTION_SHIFT: f32 = 3.0;
const HATCH_SPACING: f32 = 14.0;
const HATCH_COLOR: u32 = 0xff6b70;
const HATCH_SHADOW: u32 = 0x4a0f13;

fn mix_color(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

#[derive(Clone)]
struct HatchPair {
    dark: Path,
    bright: Path,
}

#[derive(Clone)]
struct HatchCache {
    origin_x: f32,
    origin_y: f32,
    marked: Rc<HashSet<NodeId>>,
    treemap: Vec<(NodeId, HatchPair)>,
    sunburst: Vec<(NodeId, HatchPair)>,
}

impl HatchCache {
    fn treemap_paths(&self) -> &[(NodeId, HatchPair)] {
        &self.treemap
    }

    fn sunburst_paths(&self) -> &[(NodeId, HatchPair)] {
        &self.sunburst
    }
}

#[derive(Clone)]
struct SunburstPathCache {
    origin_x: f32,
    origin_y: f32,
    paths: Vec<Option<Path>>,
}

fn find_hatch(paths: &[(NodeId, HatchPair)], node_id: NodeId) -> Option<&HatchPair> {
    paths
        .iter()
        .find(|(id, _)| *id == node_id)
        .map(|(_, pair)| pair)
}

fn paint_hatch_pair(window: &mut Window, pair: &HatchPair, alpha: f32) {
    window.paint_path(
        pair.dark.clone(),
        with_alpha(rgb(HATCH_SHADOW), 0.55 * alpha),
    );
    window.paint_path(
        pair.bright.clone(),
        with_alpha(rgb(HATCH_COLOR), 0.85 * alpha),
    );
}

fn push_unique(pts: &mut [(f32, f32); 4], count: &mut usize, point: (f32, f32)) {
    if *count < 4
        && !pts[..*count]
            .iter()
            .any(|&(x, y)| (x - point.0).abs() < 0.01 && (y - point.1).abs() < 0.01)
    {
        pts[*count] = point;
        *count += 1;
    }
}

/// Build the diagonal hatch paths clipped to a rectangle (treemap tile).
fn build_hatch_rect_paths(
    origin: Point<Pixels>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> Option<HatchPair> {
    if w < 16.0 || h < 16.0 {
        return None;
    }
    let x0 = x;
    let y0 = y;
    let x1 = x + w;
    let y1 = y + h;
    let start = ((x0 - y1) / HATCH_SPACING).floor() as i32;
    let end = ((x1 - y0) / HATCH_SPACING).ceil() as i32;
    let mut dark = PathBuilder::stroke(px(3.0));
    let mut bright = PathBuilder::stroke(px(1.6));
    let mut any = false;
    for i in start..=end {
        let c = i as f32 * HATCH_SPACING;
        let mut pts = [(0.0f32, 0.0f32); 4];
        let mut count = 0usize;
        let yy = x0 - c;
        if yy >= y0 && yy <= y1 {
            push_unique(&mut pts, &mut count, (x0, yy));
        }
        let yy = x1 - c;
        if yy >= y0 && yy <= y1 {
            push_unique(&mut pts, &mut count, (x1, yy));
        }
        let xx = c + y0;
        if xx >= x0 && xx <= x1 {
            push_unique(&mut pts, &mut count, (xx, y0));
        }
        let xx = c + y1;
        if xx >= x0 && xx <= x1 {
            push_unique(&mut pts, &mut count, (xx, y1));
        }
        if count >= 2 {
            let p0 = point(origin.x + px(pts[0].0), origin.y + px(pts[0].1));
            let p1 = point(origin.x + px(pts[1].0), origin.y + px(pts[1].1));
            dark.move_to(p0);
            dark.line_to(p1);
            bright.move_to(p0);
            bright.line_to(p1);
            any = true;
        }
    }
    if !any {
        return None;
    }
    Some(HatchPair {
        dark: dark.build().ok()?,
        bright: bright.build().ok()?,
    })
}

fn paint_hatch_rect(
    window: &mut Window,
    origin: Point<Pixels>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    alpha: f32,
) {
    if alpha <= 0.01 {
        return;
    }
    if let Some(pair) = build_hatch_rect_paths(origin, x, y, w, h) {
        paint_hatch_pair(window, &pair, alpha);
    }
}

fn clip_ge(t0: &mut f32, t1: &mut f32, a: f32, b: f32) -> bool {
    if b.abs() < 1e-6 {
        return a >= 0.0;
    }
    let root = -a / b;
    if b > 0.0 {
        if root > *t0 {
            *t0 = root;
        }
    } else if root < *t1 {
        *t1 = root;
    }
    *t0 <= *t1
}

/// Clip a line segment `foot + t * (1, 1) / sqrt(2)` to a convex wedge of at
/// most 180 degrees.
#[allow(clippy::too_many_arguments)]
fn clip_line_to_wedge(
    t0: f32,
    t1: f32,
    fx: f32,
    fy: f32,
    cx: f32,
    cy: f32,
    inv_sqrt2: f32,
    a0: f32,
    a1: f32,
) -> Option<(f32, f32)> {
    let vx = fx - cx;
    let vy = fy - cy;
    let u0x = a0.cos();
    let u0y = a0.sin();
    let u1x = a1.cos();
    let u1y = a1.sin();
    let mut lo = t0;
    let mut hi = t1;
    // cross(u0, v) >= 0
    if !clip_ge(
        &mut lo,
        &mut hi,
        u0x * vy - u0y * vx,
        inv_sqrt2 * (u0x - u0y),
    ) {
        return None;
    }
    // cross(u1, v) <= 0
    if !clip_ge(
        &mut lo,
        &mut hi,
        -(u1x * vy - u1y * vx),
        -inv_sqrt2 * (u1x - u1y),
    ) {
        return None;
    }
    Some((lo, hi))
}

fn append_hatch_segment(
    dark: &mut PathBuilder,
    bright: &mut PathBuilder,
    fx: f32,
    fy: f32,
    inv_sqrt2: f32,
    t0: f32,
    t1: f32,
) {
    let p0 = point(px(fx + t0 * inv_sqrt2), px(fy + t0 * inv_sqrt2));
    let p1 = point(px(fx + t1 * inv_sqrt2), px(fy + t1 * inv_sqrt2));
    dark.move_to(p0);
    dark.line_to(p1);
    bright.move_to(p0);
    bright.line_to(p1);
}

/// Build the diagonal hatch paths clipped to an annular sector (sunburst).
#[allow(clippy::too_many_arguments)]
fn build_hatch_sector_paths(
    cx: f32,
    cy: f32,
    r0: f32,
    r1: f32,
    a0: f32,
    a1: f32,
) -> Option<HatchPair> {
    let sweep = a1 - a0;
    let mid_r = (r0 + r1) * 0.5;
    if sweep <= 1e-4 || r1 - r0 < 16.0 || sweep * mid_r < 20.0 {
        return None;
    }
    let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
    let c_min = (cx - r1) - (cy + r1);
    let c_max = (cx + r1) - (cy - r1);
    let start = (c_min / HATCH_SPACING).floor() as i32;
    let end = (c_max / HATCH_SPACING).ceil() as i32;
    let full = sweep >= TAU - 1e-4;
    let mut wedge_storage = [(a0, a1); 2];
    let wedge_count = if full {
        0
    } else if sweep > PI {
        wedge_storage[0] = (a0, a0 + PI);
        wedge_storage[1] = (a0 + PI, a1);
        2
    } else {
        1
    };
    let mut dark = PathBuilder::stroke(px(3.0));
    let mut bright = PathBuilder::stroke(px(1.6));
    let mut any = false;
    for i in start..=end {
        let c = i as f32 * HATCH_SPACING;
        let delta = (cx - cy - c) * 0.5;
        let dist = delta.abs() * std::f32::consts::SQRT_2;
        if dist >= r1 {
            continue;
        }
        let half1 = (r1 * r1 - dist * dist).sqrt();
        let fx = cx - delta;
        let fy = cy + delta;
        let mut intervals = [(0.0f32, 0.0f32); 2];
        let mut interval_count = 0usize;
        if r0 <= 0.0 || dist >= r0 {
            intervals[0] = (-half1, half1);
            interval_count = 1;
        } else {
            let half0 = (r0 * r0 - dist * dist).sqrt();
            if -half0 > -half1 + 0.5 {
                intervals[interval_count] = (-half1, -half0);
                interval_count += 1;
            }
            if half1 > half0 + 0.5 {
                intervals[interval_count] = (half0, half1);
                interval_count += 1;
            }
        }
        for &(ta, tb) in &intervals[..interval_count] {
            if full {
                if tb - ta >= 1.0 {
                    append_hatch_segment(&mut dark, &mut bright, fx, fy, inv_sqrt2, ta, tb);
                    any = true;
                }
            } else {
                for &(wa0, wa1) in &wedge_storage[..wedge_count] {
                    if let Some((lo, hi)) =
                        clip_line_to_wedge(ta, tb, fx, fy, cx, cy, inv_sqrt2, wa0, wa1)
                        && hi - lo >= 1.0
                    {
                        append_hatch_segment(&mut dark, &mut bright, fx, fy, inv_sqrt2, lo, hi);
                        any = true;
                    }
                }
            }
        }
    }
    if !any {
        return None;
    }
    Some(HatchPair {
        dark: dark.build().ok()?,
        bright: bright.build().ok()?,
    })
}

/// Paint the diagonal hatch clipped to an annular sector (sunburst).
#[allow(clippy::too_many_arguments)]
fn paint_hatch_sector(
    window: &mut Window,
    cx: f32,
    cy: f32,
    r0: f32,
    r1: f32,
    a0: f32,
    a1: f32,
    alpha: f32,
) {
    if alpha <= 0.01 {
        return;
    }
    if let Some(pair) = build_hatch_sector_paths(cx, cy, r0, r1, a0, a1) {
        paint_hatch_pair(window, &pair, alpha);
    }
}

fn build_hatch_cache(
    layout: &ChartLayout,
    origin_x: f32,
    origin_y: f32,
    marked: Rc<HashSet<NodeId>>,
) -> HatchCache {
    let mut treemap = Vec::new();
    let mut sunburst = Vec::new();
    match layout {
        ChartLayout::Treemap(l) => {
            let origin = point(px(origin_x), px(origin_y));
            for rect in &l.rects {
                if !marked.contains(&rect.node_id) {
                    continue;
                }
                let header = rect.header_height();
                if let Some(pair) = build_hatch_rect_paths(
                    origin,
                    rect.x,
                    rect.y + header,
                    rect.w,
                    (rect.h - header).max(0.0),
                ) {
                    treemap.push((rect.node_id, pair));
                }
            }
        }
        ChartLayout::Sunburst(l) => {
            let cx = origin_x + l.center_x;
            let cy = origin_y + l.center_y;
            for sector in &l.sectors {
                if !marked.contains(&sector.node_id) {
                    continue;
                }
                if let Some(pair) =
                    build_hatch_sector_paths(cx, cy, sector.r0, sector.r1, sector.a0, sector.a1)
                {
                    sunburst.push((sector.node_id, pair));
                }
            }
        }
    }
    HatchCache {
        origin_x,
        origin_y,
        marked,
        treemap,
        sunburst,
    }
}

/// Active expand/collapse transition between two sunburst layouts.
#[derive(Clone)]
pub struct SunburstAnim {
    pub from: Rc<SunburstLayout>,
    pub to: Rc<SunburstLayout>,
    pub start: Instant,
    /// +1.0 when drilling down (zoom in), -1.0 when going up (zoom out).
    pub direction: f32,
}

/// Active zoom transition between two treemap layouts.
#[derive(Clone)]
pub struct TreemapAnim {
    pub from: Rc<TreemapLayout>,
    pub to: Rc<TreemapLayout>,
    pub start: Instant,
    /// +1.0 when drilling down (zoom in), -1.0 when going up (zoom out).
    pub direction: f32,
    /// On drill-down: the drilled directory's rect in `from` (layout coordinates).
    /// On go-up: the directory's rect in `to` (layout coordinates).
    pub anchor: Option<Rect>,
}

/// Recompute the chart layout if the tree, focus, view mode or chart size
/// changed, starting a chart transition when the focus moved between
/// ancestor and descendant.
pub fn ensure_layout(view: &mut AppView, width: f32, height: f32) {
    if !view.view_mode.is_chart() {
        let mut state = view.chart_state.borrow_mut();
        state.layout = None;
        state.key = None;
        state.sunburst_paths = None;
        state.hatch_cache = None;
        drop(state);
        view.sunburst_anim = None;
        view.treemap_anim = None;
        return;
    }
    let Some(tree) = view.tree.clone() else {
        let mut state = view.chart_state.borrow_mut();
        state.layout = None;
        state.key = None;
        state.sunburst_paths = None;
        state.hatch_cache = None;
        drop(state);
        view.sunburst_anim = None;
        view.treemap_anim = None;
        return;
    };
    let key = ChartKey {
        revision: view.tree_revision,
        focus: view.focus,
        mode: view.view_mode,
        rings: view.sunburst_rings,
        width_bits: width.to_bits(),
        height_bits: height.to_bits(),
    };
    let (old_key, old_layout) = {
        let state = view.chart_state.borrow();
        if state.key == Some(key) && state.layout.is_some() {
            return;
        }
        (state.key, state.layout.clone())
    };
    let layout = match view.view_mode {
        ViewMode::Treemap => ChartLayout::Treemap(Rc::new(TreemapLayout::compute(
            &tree, view.focus, width, height,
        ))),
        ViewMode::Sunburst => ChartLayout::Sunburst(Rc::new(SunburstLayout::compute(
            &tree,
            view.focus,
            width,
            height,
            view.sunburst_rings,
        ))),
        ViewMode::LargeFiles | ViewMode::Duplicates => return,
    };

    view.sunburst_anim = None;
    view.treemap_anim = None;
    if let (Some(old_key), Some(old_layout)) = (old_key, old_layout)
        && old_key.revision == key.revision
        && old_key.mode == key.mode
        && old_key.focus != key.focus
    {
        let direction = if tree.is_ancestor(old_key.focus, key.focus) {
            1.0
        } else if tree.is_ancestor(key.focus, old_key.focus) {
            -1.0
        } else {
            0.0
        };
        if direction != 0.0 {
            match (old_layout, &layout) {
                (ChartLayout::Sunburst(old), ChartLayout::Sunburst(new_layout)) => {
                    view.sunburst_anim = Some(SunburstAnim {
                        from: old,
                        to: new_layout.clone(),
                        start: Instant::now(),
                        direction,
                    });
                }
                (ChartLayout::Treemap(old), ChartLayout::Treemap(new_layout)) => {
                    let anchor = if direction > 0.0 {
                        old.rects.iter().find(|r| r.node_id == key.focus)
                    } else {
                        new_layout.rects.iter().find(|r| r.node_id == old_key.focus)
                    }
                    .map(|r| Rect {
                        x: r.x,
                        y: r.y,
                        w: r.w,
                        h: r.h,
                    });
                    view.treemap_anim = Some(TreemapAnim {
                        from: old,
                        to: new_layout.clone(),
                        start: Instant::now(),
                        direction,
                        anchor,
                    });
                }
                _ => {}
            }
        }
    }

    let mut state = view.chart_state.borrow_mut();
    state.layout = Some(layout);
    state.key = Some(key);
    state.sunburst_paths = None;
    state.hatch_cache = None;
}

fn local_point(view: &AppView, position: Point<Pixels>) -> (f32, f32) {
    (
        f32::from(position.x) - view.sidebar_width(),
        f32::from(position.y) - TITLEBAR_H - TOOLBAR_H,
    )
}

/// Node under a window-space point in the chart, if any.
pub fn node_at(view: &AppView, position: Point<Pixels>) -> Option<NodeId> {
    let layout = view.chart_state.borrow().layout.clone()?;
    let (x, y) = local_point(view, position);
    match layout {
        ChartLayout::Treemap(l) => l.hit_test(x, y).map(|r| r.node_id),
        ChartLayout::Sunburst(l) => l.hit_test(x, y).map(|s| s.node_id),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartClickKind {
    TreemapHeader,
    TreemapBody,
    SunburstSector,
}

#[derive(Clone, Copy, Debug)]
pub struct ChartClick {
    pub node_id: NodeId,
    pub kind: ChartClickKind,
}

/// Chart item under a window-space point, with whether a treemap click landed
/// on a directory's header strip.
pub fn click_at(view: &AppView, position: Point<Pixels>) -> Option<ChartClick> {
    let layout = view.chart_state.borrow().layout.clone()?;
    let (x, y) = local_point(view, position);
    match layout {
        ChartLayout::Treemap(l) => {
            let rect = l.hit_test(x, y)?;
            let header = rect.header_height();
            let on_header = header > 0.0 && y <= rect.y + header;
            Some(ChartClick {
                node_id: rect.node_id,
                kind: if on_header {
                    ChartClickKind::TreemapHeader
                } else {
                    ChartClickKind::TreemapBody
                },
            })
        }
        ChartLayout::Sunburst(l) => {
            let sector = l.hit_test(x, y)?;
            Some(ChartClick {
                node_id: sector.node_id,
                kind: ChartClickKind::SunburstSector,
            })
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Pick the nearest visible node in `direction` from the current selection.
pub fn navigate_visible(
    view: &AppView,
    current: Option<NodeId>,
    direction: NavDirection,
) -> Option<NodeId> {
    let layout = view.chart_state.borrow().layout.clone()?;
    let nodes: Vec<(NodeId, f32, f32)> = match layout {
        ChartLayout::Treemap(l) => l
            .rects
            .iter()
            .map(|rect| (rect.node_id, rect.x + rect.w * 0.5, rect.y + rect.h * 0.5))
            .collect(),
        ChartLayout::Sunburst(l) => l
            .sectors
            .iter()
            .map(|sector| {
                let mid = sector.mid_angle();
                let radius = sector.mid_radius();
                (
                    sector.node_id,
                    l.center_x + mid.cos() * radius,
                    l.center_y + mid.sin() * radius,
                )
            })
            .collect(),
    };
    if nodes.is_empty() {
        return None;
    }
    let Some(current) = current else {
        return Some(nodes[0].0);
    };
    let Some(&(_, current_x, current_y)) = nodes.iter().find(|(id, _, _)| *id == current) else {
        return Some(nodes[0].0);
    };
    let mut best: Option<(f32, NodeId)> = None;
    for &(id, x, y) in &nodes {
        if id == current {
            continue;
        }
        let (primary, perpendicular) = match direction {
            NavDirection::Left if x < current_x - 0.5 => (current_x - x, (y - current_y).abs()),
            NavDirection::Right if x > current_x + 0.5 => (x - current_x, (y - current_y).abs()),
            NavDirection::Up if y < current_y - 0.5 => (current_y - y, (x - current_x).abs()),
            NavDirection::Down if y > current_y + 0.5 => (y - current_y, (x - current_x).abs()),
            _ => continue,
        };
        let score = primary + perpendicular * 1.8;
        if best.is_none_or(|(best_score, _)| score < best_score) {
            best = Some((score, id));
        }
    }
    best.map(|(_, id)| id)
}

/// Whether `node_id` is actually painted in the current chart layout.
pub fn is_node_visible(view: &AppView, node_id: NodeId) -> bool {
    let layout = view.chart_state.borrow().layout.clone();
    match layout {
        Some(ChartLayout::Treemap(l)) => l.rects.iter().any(|r| r.node_id == node_id),
        Some(ChartLayout::Sunburst(l)) => l.sectors.iter().any(|s| s.node_id == node_id),
        None => false,
    }
}

pub fn in_sunburst_center(view: &AppView, position: Point<Pixels>) -> bool {
    let layout = view.chart_state.borrow().layout.clone();
    let Some(ChartLayout::Sunburst(l)) = layout else {
        return false;
    };
    let (x, y) = local_point(view, position);
    l.is_in_center(x, y)
}

fn label_color(color: Rgba) -> Rgba {
    let luminance = 0.299 * color.r + 0.587 * color.g + 0.114 * color.b;
    if luminance > 0.62 {
        rgb(0x101318)
    } else {
        rgb(0xf4f6fa)
    }
}

const LEVEL_SLIDER_W: f32 = 92.0;
const LEVEL_SLIDER_H: f32 = 24.0;
const LEVEL_SLIDER_PAD: f32 = 7.0;

fn level_slider_x(levels: u32) -> f32 {
    let t =
        (levels.clamp(MIN_RINGS, MAX_RINGS) - MIN_RINGS) as f32 / (MAX_RINGS - MIN_RINGS) as f32;
    LEVEL_SLIDER_PAD + t * (LEVEL_SLIDER_W - LEVEL_SLIDER_PAD * 2.0)
}

fn level_slider_value(local_x: f32) -> u32 {
    let usable = LEVEL_SLIDER_W - LEVEL_SLIDER_PAD * 2.0;
    let t = ((local_x - LEVEL_SLIDER_PAD) / usable).clamp(0.0, 1.0);
    let steps = (MAX_RINGS - MIN_RINGS) as f32;
    MIN_RINGS + (t * steps).round() as u32
}

/// Floating control in the top-left corner of the sunburst canvas that sets how
/// many rings (directory levels) are shown at once.
fn render_level_slider(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let levels = view.sunburst_rings.clamp(MIN_RINGS, MAX_RINGS);
    let bounds_cell: Rc<RefCell<Option<Bounds<Pixels>>>> = Rc::new(RefCell::new(None));
    let down_cell = bounds_cell.clone();
    let move_cell = bounds_cell.clone();
    let paint_cell = bounds_cell;

    let track = canvas(
        move |_, _, _| {},
        move |bounds, (), window, _| {
            *paint_cell.borrow_mut() = Some(bounds);
            let ox = bounds.origin.x;
            let oy = bounds.origin.y;
            let mid_y = LEVEL_SLIDER_H * 0.5;
            let usable = LEVEL_SLIDER_W - LEVEL_SLIDER_PAD * 2.0;
            let track_left = LEVEL_SLIDER_PAD - 1.5;
            let knob_x = level_slider_x(levels);
            let knob_abs = f32::from(ox) + knob_x;

            window.paint_quad(quad(
                Bounds {
                    origin: point(ox + px(track_left), oy + px(mid_y - 2.0)),
                    size: size(px(usable + 3.0), px(4.0)),
                },
                Corners::all(px(2.0)),
                rgb(0x2b3340),
                px(0.0),
                rgb(0x2b3340),
                BorderStyle::Solid,
            ));
            let fill_w = (knob_x - LEVEL_SLIDER_PAD).max(0.0);
            if fill_w > 0.0 {
                window.paint_quad(quad(
                    Bounds {
                        origin: point(ox + px(LEVEL_SLIDER_PAD), oy + px(mid_y - 2.0)),
                        size: size(px(fill_w), px(4.0)),
                    },
                    Corners::all(px(2.0)),
                    accent(),
                    px(0.0),
                    accent(),
                    BorderStyle::Solid,
                ));
            }
            for step in MIN_RINGS..=MAX_RINGS {
                let dot_x = f32::from(ox) + level_slider_x(step);
                let color = if step <= levels {
                    accent()
                } else {
                    rgb(0x4a5566)
                };
                window.paint_quad(quad(
                    Bounds {
                        origin: point(px(dot_x - 2.0), oy + px(mid_y - 2.0)),
                        size: size(px(4.0), px(4.0)),
                    },
                    Corners::all(px(2.0)),
                    color,
                    px(0.0),
                    color,
                    BorderStyle::Solid,
                ));
            }
            window.paint_quad(quad(
                Bounds {
                    origin: point(px(knob_abs - 6.5), oy + px(mid_y - 6.5)),
                    size: size(px(13.0), px(13.0)),
                },
                Corners::all(px(6.5)),
                accent(),
                px(2.0),
                bg_panel(),
                BorderStyle::Solid,
            ));
        },
    );

    let on_down = cx.listener(move |view, event: &MouseDownEvent, _window, cx| {
        cx.stop_propagation();
        if let Some(bounds) = *down_cell.borrow() {
            let local_x = f32::from(event.position.x - bounds.origin.x);
            view.set_sunburst_rings(level_slider_value(local_x), cx);
        }
    });
    let on_move = cx.listener(move |view, event: &MouseMoveEvent, _window, cx| {
        cx.stop_propagation();
        if view.hovered.is_some() || view.hover_pos.is_some() {
            view.hovered = None;
            view.hover_pos = None;
            cx.notify();
        }
        if event.pressed_button == Some(MouseButton::Left)
            && let Some(bounds) = *move_cell.borrow()
        {
            let local_x = f32::from(event.position.x - bounds.origin.x);
            view.set_sunburst_rings(level_slider_value(local_x), cx);
        }
    });

    div()
        .id("levels-control")
        .absolute()
        .top(px(12.0))
        .left(px(12.0))
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(30.0))
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(border())
        .bg(rgba(0x151920eb))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
        )
        .on_mouse_move(on_move)
        .child(
            div()
                .text_xs()
                .text_color(text_secondary())
                .child(i18n::tr("显示层级", "Levels")),
        )
        .child(
            div()
                .id("levels-slider")
                .w(px(LEVEL_SLIDER_W))
                .h(px(LEVEL_SLIDER_H))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, on_down)
                .child(track.size_full()),
        )
        .child(
            div()
                .text_xs()
                .text_color(text_primary())
                .w(px(28.0))
                .child(i18n::tr_string(
                    format!("{levels} 层"),
                    format!("{levels}"),
                )),
        )
        .into_any_element()
}

fn scan_mode_label(mode: ScanMode) -> &'static str {
    match mode {
        ScanMode::MftFast => i18n::tr("MFT 快速扫描", "MFT fast scan"),
        ScanMode::Standard => i18n::tr("标准扫描", "Standard scan"),
        ScanMode::Auto => i18n::tr("自动", "Auto"),
    }
}

/// Centered guidance shown when there is no chart to paint: initial welcome,
/// scan in progress, failure/cancel, or an empty directory.
fn render_empty_state(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let mut icon = icons::DISK;
    let mut icon_color = text_muted();
    let title: String;
    let subtitle: String;
    let mut detail: Option<String> = None;
    let mut path_line: Option<String> = None;
    let mut show_pick = false;
    let mut show_rescan = false;
    let mut show_cancel = false;
    let mut show_drives = false;

    if let Some(tree) = &view.tree {
        icon = icons::FOLDER;
        title = i18n::tr("此目录为空", "This folder is empty").into();
        subtitle = i18n::tr(
            "这里没有可显示的文件或文件夹，可以重新扫描或选择其他文件夹。",
            "There are no files or folders to show here. Rescan or choose another folder.",
        )
        .into();
        path_line = Some(tree.root_path.display().to_string());
        show_rescan = true;
        show_pick = true;
    } else {
        match &view.scan_state {
            ScanState::Scanning {
                root,
                mode,
                files,
                dirs,
                bytes,
                current,
                ..
            } => {
                icon_color = accent();
                title = i18n::tr("正在扫描…", "Scanning…").into();
                subtitle = format!("{} · {}", scan_mode_label(*mode), root.display());
                detail = Some(i18n::tr_string(
                    format!(
                        "文件 {} · 文件夹 {} · 已扫描 {}",
                        format_count(*files),
                        format_count(*dirs),
                        format_bytes(*bytes)
                    ),
                    format!(
                        "{} files · {} folders · {} scanned",
                        format_count(*files),
                        format_count(*dirs),
                        format_bytes(*bytes)
                    ),
                ));
                if !current.is_empty() {
                    path_line = Some(current.clone());
                }
                show_cancel = true;
            }
            ScanState::Failed(message) => {
                icon = icons::CIRCLE_ALERT;
                icon_color = danger();
                title = i18n::tr("扫描失败", "Scan failed").into();
                subtitle = i18n::tr(
                    "无法完成此位置的扫描，可以重试或选择其他文件夹。",
                    "The scan could not be completed. Retry or choose another folder.",
                )
                .into();
                detail = Some(message.clone());
                show_rescan = view.last_scan_path.is_some();
                show_pick = true;
            }
            ScanState::Cancelled => {
                title = i18n::tr("已取消扫描", "Scan cancelled").into();
                subtitle = i18n::tr(
                    "扫描已停止，可以重新扫描或选择其他文件夹。",
                    "The scan was stopped. Rescan or choose another folder.",
                )
                .into();
                show_rescan = view.last_scan_path.is_some();
                show_pick = true;
            }
            ScanState::Idle | ScanState::Finished { .. } => {
                title = i18n::tr("开始分析磁盘空间", "Analyze Disk Space").into();
                subtitle = i18n::tr(
                    "选择一个磁盘或文件夹，也可以把文件夹直接拖到窗口中。",
                    "Choose a drive or folder, or drag a folder into the window.",
                )
                .into();
                show_pick = true;
                show_drives = true;
            }
        }
    }

    let mut actions = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap_2()
        .flex_wrap();
    if show_pick {
        actions = actions.child(
            toggle_button("empty-pick-folder", i18n::tr("选择文件夹", "Select Folder"), true)
                .on_click(cx.listener(|view, _, _, cx| view.pick_folder(cx))),
        );
    }
    if show_rescan {
        actions = actions.child(
            button_base("empty-rescan", i18n::tr("重新扫描", "Rescan"), true)
                .on_click(cx.listener(|view, _, _, cx| view.rescan(cx))),
        );
    }
    if show_cancel {
        actions = actions.child(
            danger_button("empty-cancel", i18n::tr("取消扫描", "Cancel Scan"), true)
                .on_click(cx.listener(|view, _, _, cx| view.cancel_scan(cx))),
        );
    }

    let drive_row = (show_drives && !view.drives.is_empty()).then(|| {
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap_2()
            .flex_wrap();
        for drive in view.drives.iter().take(4) {
            let root = drive.root.clone();
            row = row.child(
                button_base(
                    ("empty-drive", drive.letter as usize),
                    i18n::tr_string(
                        format!("扫描 {}", drive.mount()),
                        format!("Scan {}", drive.mount()),
                    ),
                    true,
                )
                .on_click(cx.listener(move |view, _, _, cx| view.start_scan(root.clone(), cx))),
            );
        }
        row
    });

    let mut content = div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .max_w(px(520.0))
        .px_6()
        .text_center()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(72.0))
                .rounded_full()
                .bg(bg_panel_alt())
                .border_1()
                .border_color(border())
                .child(svg().data(icon).size(px(34.0)).text_color(icon_color)),
        )
        .child(
            div()
                .text_size(px(20.0))
                .line_height(px(28.0))
                .font_weight(FontWeight::BOLD)
                .text_color(text_primary())
                .child(title),
        )
        .child(
            div()
                .text_sm()
                .line_height(px(22.0))
                .text_color(text_secondary())
                .max_w(px(440.0))
                .whitespace_normal()
                .child(subtitle),
        );

    if let Some(detail) = detail {
        content = content.child(
            div()
                .text_xs()
                .line_height(px(18.0))
                .text_color(if matches!(view.scan_state, ScanState::Failed(_)) {
                    danger()
                } else {
                    text_secondary()
                })
                .max_w(px(460.0))
                .whitespace_normal()
                .child(detail),
        );
    }
    if let Some(path) = path_line {
        content = content.child(
            div()
                .text_xs()
                .line_height(px(18.0))
                .text_color(text_muted())
                .max_w(px(520.0))
                .whitespace_normal()
                .child(path),
        );
    }

    content = content.child(actions);
    if let Some(drive_row) = drive_row {
        content = content.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .child(i18n::tr("或直接扫描磁盘", "Or scan a drive directly")),
                )
                .child(drive_row),
        );
    }
    if matches!(view.scan_state, ScanState::Idle) && view.tree.is_none() {
        content = content.child(
            div()
                .text_xs()
                .text_color(text_muted())
                .child(i18n::tr(
                    "支持圆环图 / 方块图切换 · 点击目录可下钻查看",
                    "Switch between sunburst and treemap · click a folder to drill down",
                )),
        );
    }

    div()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .child(content)
        .into_any_element()
}

pub fn render_chart(
    view: &AppView,
    cx: &mut Context<AppView>,
    chart_w: f32,
    chart_h: f32,
) -> AnyElement {
    let layout = view.chart_state.borrow().layout.clone();
    let hovered = view.hovered;
    let detail_hovered = view.detail_hovered;
    let basket_hovered = view.basket_hovered;
    let highlight = hovered.or(detail_hovered).or(basket_hovered);
    let selected = view.selected.filter(|&id| id != view.focus);
    let selection = if let Some(anim) = &view.selection_anim {
        let raw = (anim.start.elapsed().as_secs_f32() / SELECTION_ANIM_DURATION.as_secs_f32())
            .clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - raw).powi(3);
        let spotlight = match (anim.from, anim.to) {
            (Some(_), Some(_)) => 1.0,
            (None, Some(_)) => eased,
            (Some(_), None) => 1.0 - eased,
            (None, None) => 0.0,
        };
        SelectionVisual {
            from: anim.from,
            to: anim.to,
            progress: eased,
            spotlight,
        }
    } else {
        SelectionVisual {
            from: None,
            to: selected,
            progress: 1.0,
            spotlight: if selected.is_some() { 1.0 } else { 0.0 },
        }
    };
    let paint_layout = layout.clone();
    let marked = view.marked_nodes.clone();
    let paint_marked = marked.clone();
    // Hovered nodes are highlighted uniformly, so there is no separate header
    // hover state to recompute from the cursor position.
    let paint_hovered_header: Option<NodeId> = None;
    let anim = if view.view_mode == ViewMode::Sunburst {
        view.sunburst_anim.as_ref().map(|a| {
            let raw = (a.start.elapsed().as_secs_f32() / SUNBURST_ANIM_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - raw).powi(3);
            (a.from.clone(), a.to.clone(), eased, a.direction)
        })
    } else {
        None
    };
    let treemap_anim = if view.view_mode == ViewMode::Treemap {
        view.treemap_anim.as_ref().map(|a| {
            let raw = (a.start.elapsed().as_secs_f32() / TREEMAP_ANIM_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - raw).powi(3);
            (a.from.clone(), a.to.clone(), eased, a.direction, a.anchor)
        })
    } else {
        None
    };
    let treemap_anim_active = treemap_anim.is_some();
    let chart_animating = anim.is_some() || treemap_anim_active;
    let center_opacity = anim.as_ref().map(|(_, _, eased, _)| *eased).unwrap_or(1.0);
    let paint_anim = anim.clone();
    let paint_treemap_anim = treemap_anim;
    let tree_empty = view.tree.is_some()
        && layout.as_ref().is_some_and(|layout| match layout {
            ChartLayout::Treemap(l) => l.rects.is_empty(),
            ChartLayout::Sunburst(l) => l.sectors.is_empty(),
        });
    let show_empty_state = view.tree.is_none() || tree_empty;
    let origin_x = view.sidebar_width();
    let origin_y = TITLEBAR_H + TOOLBAR_H;
    let (sunburst_paths, hatch_cache) = if chart_animating || show_empty_state {
        (None, None)
    } else if let Some(layout) = layout.as_ref() {
        let mut state = view.chart_state.borrow_mut();
        if view.view_mode == ViewMode::Sunburst
            && !matches!(
                state.sunburst_paths.as_ref(),
                Some(cache) if cache.origin_x == origin_x && cache.origin_y == origin_y
            )
            && let ChartLayout::Sunburst(l) = layout
        {
            let cx0 = origin_x + l.center_x;
            let cy0 = origin_y + l.center_y;
            let paths = l
                .sectors
                .iter()
                .map(|sector| sector_path(cx0, cy0, sector.r0, sector.r1, sector.a0, sector.a1))
                .collect();
            state.sunburst_paths = Some(Rc::new(SunburstPathCache {
                origin_x,
                origin_y,
                paths,
            }));
        }
        let hatch_stale = !matches!(
            state.hatch_cache.as_ref(),
            Some(cache) if cache.origin_x == origin_x
                && cache.origin_y == origin_y
                && Rc::ptr_eq(&cache.marked, &marked)
        );
        if hatch_stale {
            state.hatch_cache = Some(Rc::new(build_hatch_cache(
                layout,
                origin_x,
                origin_y,
                marked.clone(),
            )));
        }
        let paths = if view.view_mode == ViewMode::Sunburst {
            state.sunburst_paths.clone()
        } else {
            None
        };
        (paths, state.hatch_cache.clone())
    } else {
        (None, None)
    };
    let paint_sunburst_paths = sunburst_paths.clone();
    let paint_hatch = hatch_cache;

    let paint = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _cx: &mut App| {
        let Some(layout) = &paint_layout else {
            return;
        };
        match layout {
            ChartLayout::Treemap(l) => {
                if let Some((from, to, eased, direction, anchor)) = &paint_treemap_anim {
                    paint_treemap_transition(
                        from,
                        to,
                        *anchor,
                        bounds.origin,
                        highlight,
                        selection,
                        paint_hovered_header,
                        Some(paint_marked.as_ref()),
                        *eased,
                        *direction,
                        window,
                    );
                } else {
                    paint_treemap(
                        l,
                        bounds.origin,
                        highlight,
                        selection,
                        paint_hovered_header,
                        Some(paint_marked.as_ref()),
                        paint_hatch.as_ref().map(|cache| cache.treemap_paths()),
                        window,
                    );
                }
            }
            ChartLayout::Sunburst(l) => {
                if let Some((from, to, eased, direction)) = &paint_anim {
                    paint_sunburst_transition(
                        from,
                        to,
                        bounds.origin,
                        highlight,
                        selection,
                        Some(paint_marked.as_ref()),
                        *eased,
                        *direction,
                        window,
                    );
                } else {
                    paint_sunburst(
                        l,
                        bounds.origin,
                        highlight,
                        selection,
                        Some(paint_marked.as_ref()),
                        paint_hatch.as_ref().map(|cache| cache.sunburst_paths()),
                        paint_sunburst_paths
                            .as_ref()
                            .map(|cache| cache.paths.as_slice()),
                        window,
                    );
                }
            }
        }
    };

    let mut container = div()
        .id("chart")
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .bg(bg_chart())
        .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _window, cx| {
            let hit = node_at(view, event.position);
            let new_pos = hit.map(|_| local_point(view, event.position));
            let hover_changed = view.hovered != hit;
            let had_extra_hover = view.detail_hovered.is_some() || view.basket_hovered.is_some();
            view.hovered = hit;
            // Cursor movement inside the same node updates the stored position
            // silently; only crossing into another node triggers a re-render.
            view.hover_pos = new_pos;
            if hover_changed || had_extra_hover {
                view.detail_hovered = None;
                view.basket_hovered = None;
                cx.notify();
            }
        }))
        .on_mouse_exit(cx.listener(|view, _event: &MouseExitEvent, _window, cx| {
            if view.hovered.is_some()
                || view.hover_pos.is_some()
                || view.detail_hovered.is_some()
                || view.basket_hovered.is_some()
            {
                view.hovered = None;
                view.hover_pos = None;
                view.detail_hovered = None;
                view.basket_hovered = None;
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, _window, cx| {
                view.handle_chart_click(event, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|view, event: &MouseDownEvent, _window, cx| {
                view.handle_chart_right_click(event, cx);
            }),
        )
        .child(canvas(move |_, _, _| {}, paint).size_full());

    if view.view_mode == ViewMode::Sunburst && !show_empty_state {
        container = container.child(render_level_slider(view, cx));
    }

    // Labels for large treemap tiles, drawn as absolutely positioned divs over
    // the canvas. Labels use a fixed 14px line height and stay inside their tile:
    // directory names live in the header strip; a directory at the last displayed
    // level shows its size right below the header, and file names/sizes are only
    // drawn when the tile has room for them.
    if !treemap_anim_active
        && let (Some(tree), Some(ChartLayout::Treemap(l))) = (view.tree.as_ref(), layout.as_ref())
    {
        for rect in l.label_candidates(80) {
            let node = tree.node(rect.node_id);
            let width = (rect.w - 8.0).max(0.0);
            if width < 24.0 {
                continue;
            }
            let sel = selection.strength(rect.node_id);
            let hover = if highlight == Some(rect.node_id) {
                1.0
            } else {
                0.0
            };
            let boost = sel.max(hover);
            let mut actual_color = rect.color;
            if boost > 0.0 {
                actual_color = mix_color(actual_color, palette::hover_color(actual_color), boost);
            }
            let dim = selection.spotlight * (1.0 - boost) * SPOTLIGHT_DIM;
            if dim > 0.001 {
                actual_color = mix_color(actual_color, rgb(SPOTLIGHT_COLOR), dim);
            }
            if rect.is_dir {
                let header = rect.header_height();
                if header <= 0.0 {
                    continue;
                }
                let color = label_color(palette::darken(actual_color, 0.6));
                let show_icon = width >= 76.0;
                container = container.child(
                    div()
                        .absolute()
                        .left(px(rect.x + 4.0))
                        .top(px(rect.y + 2.0))
                        .w(px(width))
                        .h(px(header - 3.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .overflow_hidden()
                        .when(show_icon, |el| {
                            el.child(
                                svg()
                                    .data(icons::FOLDER)
                                    .size(px(12.0))
                                    .flex_none()
                                    .text_color(color),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .line_height(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color)
                                .whitespace_nowrap()
                                .truncate()
                                .child(node.name.to_string()),
                        ),
                );
                // The last displayed directory level has no child tiles, so its
                // body is free to show how much space the directory occupies.
                if rect.is_terminal && rect.h >= header + 20.0 {
                    let size_color = label_color(actual_color);
                    container = container.child(
                        div()
                            .absolute()
                            .left(px(rect.x + 4.0))
                            .top(px(rect.y + header + 2.0))
                            .w(px(width))
                            .h(px(14.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_xs()
                                    .line_height(px(14.0))
                                    .text_color(size_color.opacity(0.85))
                                    .whitespace_nowrap()
                                    .truncate()
                                    .child(format_bytes(node.size)),
                            ),
                    );
                }
            } else {
                let color = label_color(actual_color);
                let show_size = rect.h >= 38.0 && width >= 64.0;
                container = container.child(
                    div()
                        .absolute()
                        .left(px(rect.x + 4.0))
                        .top(px(rect.y + 2.0))
                        .w(px(width))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_xs()
                                .line_height(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color)
                                .whitespace_nowrap()
                                .truncate()
                                .child(node.name.to_string()),
                        )
                        .when(show_size, |el| {
                            el.child(
                                div()
                                    .text_xs()
                                    .line_height(px(14.0))
                                    .text_color(color.opacity(0.78))
                                    .whitespace_nowrap()
                                    .truncate()
                                    .child(format_bytes(node.size)),
                            )
                        }),
                );
            }
        }
    }

    // Center info overlay for the sunburst.
    if !show_empty_state
        && let (Some(tree), Some(ChartLayout::Sunburst(l))) = (view.tree.as_ref(), layout.as_ref())
    {
        let focus_node = tree.node(view.focus);
        let r = l.center_radius;
        let name_size = (r * 0.19).clamp(14.0, 20.0);
        let size_size = (r * 0.145).clamp(12.0, 15.0);
        let hint_size = (r * 0.12).clamp(10.0, 12.0);
        container = container.child(
            div()
                .absolute()
                .left(px(l.center_x - r + 6.0))
                .top(px(l.center_y - r + 6.0))
                .w(px((r - 6.0) * 2.0))
                .h(px((r - 6.0) * 2.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .opacity(center_opacity)
                .child(
                    div()
                        .text_size(px(name_size))
                        .line_height(px(name_size * 1.3))
                        .font_weight(FontWeight::BOLD)
                        .text_color(text_primary())
                        .max_w(px(r * 1.6))
                        .whitespace_nowrap()
                        .truncate()
                        .child(focus_node.name.to_string()),
                )
                .child(
                    div()
                        .text_size(px(size_size))
                        .line_height(px(size_size * 1.35))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_primary())
                        .max_w(px(r * 1.6))
                        .whitespace_nowrap()
                        .truncate()
                        .child(format_bytes(focus_node.size)),
                )
                .when(view.focus != tree.root, |el| {
                    el.child(
                        div()
                            .text_size(px(hint_size))
                            .line_height(px(hint_size * 1.35))
                            .text_color(text_muted())
                            .child(i18n::tr("点击中心返回上级", "Click center to go up")),
                    )
                }),
        );
    }

    // Warning banner when the current directory is inside a marked directory.
    if let (Some(tree), Some(marked_id)) = (view.tree.as_ref(), view.marked_ancestor(view.focus)) {
        let name = tree.node(marked_id).name.to_string();
        container = container.child(
            div()
                .absolute()
                .top(px(10.0))
                .left(px(0.0))
                .right(px(0.0))
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgba(0x2a1215f2))
                        .border_1()
                        .border_color(danger())
                        .child(
                            svg()
                                .data(icons::TRASH)
                                .size(px(14.0))
                                .flex_none()
                                .text_color(danger()),
                        )
                        .child(div().text_xs().text_color(text_primary()).child(
                            i18n::tr_string(
                                format!("当前目录位于待删除目录「{name}」内，将删除整个目录"),
                                format!(
                                    "This folder is inside the marked folder \"{name}\"; deleting it removes the whole folder"
                                ),
                            ),
                        ))
                        .child(
                            div()
                                .id("banner-unmark")
                                .text_xs()
                                .text_color(accent())
                                .cursor_pointer()
                                .hover(|s| s.text_color(accent_hover()))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.unmark_node(marked_id, cx)
                                }))
                                .child(i18n::tr("取消标记", "Unmark")),
                        ),
                ),
        );
    }

    // Hover tooltip, anchored to the cursor and flipped away from the chart
    // edges so it never covers a fixed corner of the chart.
    if !chart_animating
        && let (Some(hid), Some(tree)) = (hovered, view.tree.as_ref())
        && let Some(node) = tree.nodes.get(hid as usize)
    {
        let focus_size = tree.node(view.focus).size.max(1);
        let pct = format_percent(node.size, focus_size);
        let name_line = node.name.to_string();
        let size_line = format!("{} · {}", format_bytes(node.size), pct);
        let path_line = tree.path_of(hid).display().to_string();

        let text_w = |text: &str, ascii: f32, wide: f32| -> f32 {
            text.chars()
                .map(|c| if c.is_ascii() { ascii } else { wide })
                .sum()
        };
        let est_w = (text_w(&name_line, 10.0, 14.0)
            .max(text_w(&size_line, 8.0, 14.0))
            .max(text_w(&path_line, 7.0, 12.0))
            + 32.0)
            .clamp(220.0, 460.0);
        let est_h = 100.0;
        let offset = 14.0;
        let (mx, my) = view.hover_pos.unwrap_or((12.0, 12.0));

        let mut left = mx + offset;
        if left + est_w > chart_w - 8.0 {
            left = mx - offset - est_w;
        }
        let left = left.clamp(8.0, (chart_w - est_w - 8.0).max(8.0));

        let mut top = my + offset;
        if top + est_h > chart_h - 8.0 {
            top = my - offset - est_h;
        }
        let top = top.clamp(8.0, (chart_h - est_h - 8.0).max(8.0));

        container = container.child(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(est_w))
                .px_4()
                .py_3()
                .rounded_lg()
                .bg(rgba(0x090c11f7))
                .border_1()
                .border_color(accent().opacity(0.45))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_base()
                        .line_height(px(22.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(text_primary())
                        .whitespace_nowrap()
                        .truncate()
                        .child(name_line),
                )
                .child(
                    div()
                        .text_sm()
                        .line_height(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_primary())
                        .whitespace_nowrap()
                        .truncate()
                        .child(size_line),
                )
                .child(
                    div()
                        .text_xs()
                        .line_height(px(18.0))
                        .text_color(text_secondary())
                        .whitespace_nowrap()
                        .truncate()
                        .child(path_line),
                ),
        );
    }

    // Guidance overlay when there is nothing to paint: no scan yet, scanning,
    // failure/cancel, or an empty directory.
    if show_empty_state {
        container = container.child(render_empty_state(view, cx));
    }

    container.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn paint_treemap(
    layout: &TreemapLayout,
    origin: Point<Pixels>,
    hovered: Option<NodeId>,
    selection: SelectionVisual,
    hovered_header: Option<NodeId>,
    marked: Option<&HashSet<NodeId>>,
    hatch: Option<&[(NodeId, HatchPair)]>,
    window: &mut Window,
) {
    paint_treemap_mapped(
        layout,
        origin,
        Rect {
            x: 0.0,
            y: 0.0,
            w: layout.width,
            h: layout.height,
        },
        1.0,
        hovered,
        selection,
        hovered_header,
        marked,
        hatch,
        window,
    );
}

/// Paint a zoom (drill down) or shrink (go up) transition between two treemap
/// layouts. Both layouts fade across each other over an opaque backdrop, and move
/// geometrically into place:
/// - Drill down: the parent layout zooms so the drilled directory fills the
///   viewport, while the new layout expands from that directory's tile.
/// - Go up: the current layout shrinks into the directory's tile position in the
///   parent while the parent fades in underneath.
#[allow(clippy::too_many_arguments)]
fn paint_treemap_transition(
    from: &TreemapLayout,
    to: &TreemapLayout,
    anchor: Option<Rect>,
    origin: Point<Pixels>,
    hovered: Option<NodeId>,
    selection: SelectionVisual,
    hovered_header: Option<NodeId>,
    marked: Option<&HashSet<NodeId>>,
    t: f32,
    direction: f32,
    window: &mut Window,
) {
    let vw = to.width;
    let vh = to.height;
    if vw <= 0.0 || vh <= 0.0 {
        return;
    }
    let full = Rect {
        x: 0.0,
        y: 0.0,
        w: vw,
        h: vh,
    };
    let anchor = anchor.filter(|a| a.w > 0.0 && a.h > 0.0);

    // Opaque backdrop so the fading layers always blend against the chart
    // background instead of whatever was drawn in the previous frame.
    window.paint_quad(quad(
        Bounds {
            origin,
            size: size(px(vw), px(vh)),
        },
        px(0.0),
        bg_chart(),
        px(0.0),
        bg_chart(),
        BorderStyle::Solid,
    ));

    if direction >= 0.0 {
        // Drill down: the old layout zooms about the drilled tile until the tile
        // fills the viewport while fading out; the new layout rides inside that
        // tile's screen rect and fades in on top.
        if from.width <= 0.0 || from.height <= 0.0 {
            paint_treemap_mapped(
                to,
                origin,
                full,
                t,
                hovered,
                selection,
                hovered_header,
                marked,
                None,
                window,
            );
            return;
        }
        let s0x = vw / from.width;
        let s0y = vh / from.height;
        let c0x = from.width * 0.5;
        let c0y = from.height * 0.5;
        let (c1x, c1y, s1x, s1y) = match anchor {
            Some(a) => (a.x + a.w * 0.5, a.y + a.h * 0.5, vw / a.w, vh / a.h),
            None => (c0x, c0y, s0x, s0y),
        };
        // Interpolate zoom exponentially and the camera center linearly so the
        // zoom speed feels uniform.
        let sx = s0x * (s1x / s0x).powf(t);
        let sy = s0y * (s1y / s0y).powf(t);
        let cx = c0x + (c1x - c0x) * t;
        let cy = c0y + (c1y - c0y) * t;
        let bx = vw * 0.5 - cx * sx;
        let by = vh * 0.5 - cy * sy;
        let old_dest = Rect {
            x: bx,
            y: by,
            w: from.width * sx,
            h: from.height * sy,
        };
        paint_treemap_mapped(
            from,
            origin,
            old_dest,
            1.0 - t,
            None,
            SelectionVisual::none(),
            None,
            None,
            None,
            window,
        );

        let new_dest = match anchor {
            Some(a) => Rect {
                x: bx + a.x * sx,
                y: by + a.y * sy,
                w: a.w * sx,
                h: a.h * sy,
            },
            None => full,
        };
        paint_treemap_mapped(
            to,
            origin,
            new_dest,
            t,
            hovered,
            selection,
            hovered_header,
            marked,
            None,
            window,
        );
    } else {
        // Go up: the current layout shrinks into the directory's tile rect while
        // fading out, and the parent layout fades in underneath.
        if from.width <= 0.0 || from.height <= 0.0 {
            paint_treemap_mapped(
                to,
                origin,
                full,
                1.0,
                hovered,
                selection,
                hovered_header,
                marked,
                None,
                window,
            );
            return;
        }
        let dest = match anchor {
            Some(a) => Rect {
                x: a.x * t,
                y: a.y * t,
                w: vw + (a.w - vw) * t,
                h: vh + (a.h - vh) * t,
            },
            None => full,
        };
        paint_treemap_mapped(
            from,
            origin,
            dest,
            1.0 - t,
            None,
            SelectionVisual::none(),
            None,
            None,
            None,
            window,
        );
        paint_treemap_mapped(
            to,
            origin,
            full,
            t,
            hovered,
            selection,
            hovered_header,
            marked,
            None,
            window,
        );
    }
}

/// Paint `layout` mapped from its layout space into `dest` (local chart
/// coordinates, which may extend beyond the viewport while zooming).
#[allow(clippy::too_many_arguments)]
fn paint_treemap_mapped(
    layout: &TreemapLayout,
    origin: Point<Pixels>,
    dest: Rect,
    alpha: f32,
    hovered: Option<NodeId>,
    selection: SelectionVisual,
    hovered_header: Option<NodeId>,
    marked: Option<&HashSet<NodeId>>,
    hatch: Option<&[(NodeId, HatchPair)]>,
    window: &mut Window,
) {
    if alpha <= 0.01
        || dest.w <= 0.0
        || dest.h <= 0.0
        || layout.width <= 0.0
        || layout.height <= 0.0
    {
        return;
    }
    let scale_x = dest.w / layout.width;
    let scale_y = dest.h / layout.height;
    let border_color: Hsla = with_alpha(bg_chart(), alpha).into();

    for r in &layout.rects {
        let x = dest.x + r.x * scale_x;
        let y = dest.y + r.y * scale_y;
        let w = r.w * scale_x;
        let h = r.h * scale_y;
        let bounds = Bounds {
            origin: point(origin.x + px(x), origin.y + px(y)),
            size: size(px(w), px(h)),
        };
        let sel = selection.strength(r.node_id);
        let hover = if hovered == Some(r.node_id) || hovered_header == Some(r.node_id) {
            1.0
        } else {
            0.0
        };
        let boost = sel.max(hover);
        let mut color = r.color;
        if boost > 0.0 {
            color = mix_color(color, palette::hover_color(color), boost);
        }
        let dim = selection.spotlight * (1.0 - boost) * SPOTLIGHT_DIM;
        if dim > 0.001 {
            color = mix_color(color, rgb(SPOTLIGHT_COLOR), dim);
        }
        window.paint_quad(quad(
            bounds,
            px(0.0),
            with_alpha(color, alpha),
            px(1.0),
            border_color,
            BorderStyle::Solid,
        ));
        let header = r.header_height() * scale_y;
        if header > 0.0 {
            let header_bounds = Bounds {
                origin: bounds.origin,
                size: size(bounds.size.width, px(header)),
            };
            window.paint_quad(quad(
                header_bounds,
                px(0.0),
                with_alpha(palette::darken(color, 0.6), alpha),
                px(0.0),
                border_color,
                BorderStyle::Solid,
            ));
        }
        if marked.is_some_and(|set| set.contains(&r.node_id)) {
            let tint: Hsla = with_alpha(danger(), 0.95 * alpha).into();
            window.paint_quad(quad(
                bounds,
                px(0.0),
                with_alpha(danger(), 0.20 * alpha),
                px(0.0),
                tint,
                BorderStyle::Solid,
            ));
            if let Some(pair) = hatch.and_then(|paths| find_hatch(paths, r.node_id)) {
                paint_hatch_pair(window, pair, alpha);
            } else {
                paint_hatch_rect(
                    window,
                    origin,
                    x,
                    y + header,
                    w,
                    (h - header).max(0.0),
                    alpha,
                );
            }
            let border: Hsla = with_alpha(danger(), 0.95 * alpha).into();
            window.paint_quad(quad(
                bounds,
                px(0.0),
                with_alpha(bg_chart(), 0.0),
                px(2.0),
                border,
                BorderStyle::Solid,
            ));
        }
    }

    // Highlights are painted in a second pass so glow rings sit on top of
    // neighboring tiles instead of being covered by them.
    for r in &layout.rects {
        let sel = selection.strength(r.node_id);
        let hover = if hovered == Some(r.node_id) || hovered_header == Some(r.node_id) {
            1.0
        } else {
            0.0
        };
        if sel <= 0.001 && hover <= 0.0 {
            continue;
        }
        let x = dest.x + r.x * scale_x;
        let y = dest.y + r.y * scale_y;
        let w = r.w * scale_x;
        let h = r.h * scale_y;
        let bounds = Bounds {
            origin: point(origin.x + px(x), origin.y + px(y)),
            size: size(px(w), px(h)),
        };
        let glow_strength = sel.max(hover * 0.65);
        let glow_color = if sel > 0.01 {
            accent_hover()
        } else {
            rgb(0xf4f6fa)
        };
        for (index, layer_alpha) in GLOW_LAYER_ALPHA.iter().enumerate() {
            let spread = (2.0 + index as f32 * 2.0) * (0.35 + 0.65 * glow_strength);
            let expand = spread + GLOW_LAYER_WIDTH * 0.5;
            let ring_bounds = Bounds {
                origin: point(origin.x + px(x - expand), origin.y + px(y - expand)),
                size: size(px(w + expand * 2.0), px(h + expand * 2.0)),
            };
            let ring_alpha = layer_alpha * glow_strength * alpha;
            let ring_color: Hsla = with_alpha(glow_color, ring_alpha).into();
            window.paint_quad(quad(
                ring_bounds,
                px(0.0),
                with_alpha(bg_chart(), 0.0),
                px(GLOW_LAYER_WIDTH),
                ring_color,
                BorderStyle::Solid,
            ));
        }
        let border_w = 2.0 * sel.max(hover) + 2.0 * sel;
        let border_alpha = (0.9 * hover).max(sel) * alpha;
        let light = if sel > 0.01 {
            accent_hover()
        } else {
            rgb(0xf4f6fa)
        };
        let outline: Hsla = with_alpha(light, border_alpha).into();
        window.paint_quad(quad(
            bounds,
            px(0.0),
            with_alpha(bg_chart(), 0.0),
            px(border_w),
            outline,
            BorderStyle::Solid,
        ));
        if sel > 0.01 {
            let inset = border_w + 0.5;
            if w > inset * 2.0 + 1.0 && h > inset * 2.0 + 1.0 {
                let inner_bounds = Bounds {
                    origin: point(origin.x + px(x + inset), origin.y + px(y + inset)),
                    size: size(px(w - inset * 2.0), px(h - inset * 2.0)),
                };
                let dark: Hsla = with_alpha(rgb(0x05070a), 0.75 * sel * alpha).into();
                window.paint_quad(quad(
                    inner_bounds,
                    px(0.0),
                    with_alpha(bg_chart(), 0.0),
                    px(1.0),
                    dark,
                    BorderStyle::Solid,
                ));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_sunburst(
    layout: &SunburstLayout,
    origin: Point<Pixels>,
    hovered: Option<NodeId>,
    selection: SelectionVisual,
    marked: Option<&HashSet<NodeId>>,
    hatch: Option<&[(NodeId, HatchPair)]>,
    paths: Option<&[Option<Path>]>,
    window: &mut Window,
) {
    if layout.sectors.is_empty() {
        return;
    }
    paint_sunburst_layer(
        layout,
        origin,
        layout.center_x,
        layout.center_y,
        hovered,
        selection,
        marked,
        hatch,
        paths,
        1.0,
        0.0,
        1.0,
        window,
    );
}

/// Paint an expand (drill down) or collapse (go up) transition between two
/// sunburst layouts: the old ring scales and fades out while the new ring grows
/// or shrinks into place with a slight counter-rotation.
#[allow(clippy::too_many_arguments)]
fn paint_sunburst_transition(
    from: &SunburstLayout,
    to: &SunburstLayout,
    origin: Point<Pixels>,
    hovered: Option<NodeId>,
    selection: SelectionVisual,
    marked: Option<&HashSet<NodeId>>,
    t: f32,
    direction: f32,
    window: &mut Window,
) {
    let rotation = 0.20;
    // The details panel may open or close when drilling, changing the chart
    // width; keep both rings centered on the new layout and match radii.
    let radius_scale = if from.outer_radius > 0.0 {
        to.outer_radius / from.outer_radius
    } else {
        1.0
    };
    if direction >= 0.0 {
        // Drill down: old expands and fades out, new grows from small and fades in.
        paint_sunburst_layer(
            from,
            origin,
            to.center_x,
            to.center_y,
            None,
            SelectionVisual::none(),
            None,
            None,
            None,
            (1.0 + 0.35 * t) * radius_scale,
            -rotation * t,
            1.0 - t,
            window,
        );
        paint_sunburst_layer(
            to,
            origin,
            to.center_x,
            to.center_y,
            hovered,
            selection,
            marked,
            None,
            None,
            0.55 + 0.45 * t,
            rotation * (1.0 - t),
            t,
            window,
        );
    } else {
        // Go up: old shrinks and fades out, new contracts from large and fades in.
        paint_sunburst_layer(
            from,
            origin,
            to.center_x,
            to.center_y,
            None,
            SelectionVisual::none(),
            None,
            None,
            None,
            (1.0 - 0.45 * t) * radius_scale,
            rotation * t,
            1.0 - t,
            window,
        );
        paint_sunburst_layer(
            to,
            origin,
            to.center_x,
            to.center_y,
            hovered,
            selection,
            marked,
            None,
            None,
            1.35 - 0.35 * t,
            -rotation * (1.0 - t),
            t,
            window,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_sunburst_layer(
    layout: &SunburstLayout,
    origin: Point<Pixels>,
    center_x: f32,
    center_y: f32,
    hovered: Option<NodeId>,
    selection: SelectionVisual,
    marked: Option<&HashSet<NodeId>>,
    hatch: Option<&[(NodeId, HatchPair)]>,
    cached_paths: Option<&[Option<Path>]>,
    scale: f32,
    rotation: f32,
    alpha: f32,
    window: &mut Window,
) {
    if alpha <= 0.01 || scale <= 0.01 {
        return;
    }
    let ox = f32::from(origin.x);
    let oy = f32::from(origin.y);
    let cx = ox + center_x;
    let cy = oy + center_y;
    let cr = layout.center_radius * scale;

    let center_bounds = Bounds {
        origin: point(px(cx - cr), px(cy - cr)),
        size: size(px(cr * 2.0), px(cr * 2.0)),
    };
    let border_color: Hsla = with_alpha(bg_chart(), alpha).into();
    window.paint_quad(quad(
        center_bounds,
        Corners::all(px(cr)),
        with_alpha(bg_panel(), alpha),
        px(1.0),
        border_color,
        BorderStyle::Solid,
    ));

    for (index, sector) in layout.sectors.iter().enumerate() {
        let r0 = sector.r0 * scale;
        let r1 = sector.r1 * scale;
        let a0 = sector.a0 + rotation;
        let a1 = sector.a1 + rotation;
        let sel = selection.strength(sector.node_id);
        let hover = if hovered == Some(sector.node_id) {
            1.0
        } else {
            0.0
        };
        let boost = sel.max(hover);
        let mut color = sector.color;
        if boost > 0.0 {
            color = mix_color(color, palette::hover_color(color), boost);
        }
        let dim = selection.spotlight * (1.0 - boost) * SPOTLIGHT_DIM;
        if dim > 0.001 {
            color = mix_color(color, rgb(SPOTLIGHT_COLOR), dim);
        }
        let mid = (a0 + a1) * 0.5;
        let shift = SELECTION_SHIFT * sel;
        let sx = cx + mid.cos() * shift;
        let sy = cy + mid.sin() * shift;
        let path = if shift.abs() <= 0.001 {
            cached_paths
                .and_then(|paths| paths.get(index))
                .and_then(|path| path.clone())
                .or_else(|| sector_path(cx, cy, r0, r1, a0, a1))
        } else {
            sector_path(sx, sy, r0, r1, a0, a1)
        };
        let Some(path) = path else {
            continue;
        };
        window.paint_path(path.clone(), with_alpha(color, alpha));
        if marked.is_some_and(|set| set.contains(&sector.node_id)) {
            window.paint_path(path, with_alpha(danger(), 0.20 * alpha));
            let cached = if shift.abs() <= 0.001 {
                hatch.and_then(|paths| find_hatch(paths, sector.node_id))
            } else {
                None
            };
            if let Some(pair) = cached {
                paint_hatch_pair(window, pair, alpha);
            } else {
                paint_hatch_sector(window, sx, sy, r0, r1, a0, a1, alpha);
            }
            if let Some(outline) = sector_outline_path(sx, sy, r0, r1, a0, a1, 2.0) {
                window.paint_path(outline, with_alpha(danger(), 0.95 * alpha));
            }
        }
    }

    // Glow and border pass, drawn after all sectors so the halo stays visible.
    for sector in &layout.sectors {
        let sel = selection.strength(sector.node_id);
        let hover = if hovered == Some(sector.node_id) {
            1.0
        } else {
            0.0
        };
        if sel <= 0.001 && hover <= 0.0 {
            continue;
        }
        let r0 = sector.r0 * scale;
        let r1 = sector.r1 * scale;
        let a0 = sector.a0 + rotation;
        let a1 = sector.a1 + rotation;
        let sweep = (a1 - a0).max(0.0);
        let mid_r = ((r0 + r1) * 0.5).max(1.0);
        let mid = (a0 + a1) * 0.5;
        let shift = SELECTION_SHIFT * sel;
        let hx = cx + mid.cos() * shift;
        let hy = cy + mid.sin() * shift;
        let glow_strength = sel.max(hover * 0.65);
        let glow_color = if sel > 0.01 {
            accent_hover()
        } else {
            rgb(0xf4f6fa)
        };
        for (index, layer_alpha) in GLOW_LAYER_ALPHA.iter().enumerate() {
            let spread = (2.0 + index as f32 * 2.0) * (0.35 + 0.65 * glow_strength);
            let pad = ((spread + GLOW_LAYER_WIDTH * 0.5) / mid_r)
                .min(sweep * 0.25)
                .min(((TAU - sweep) * 0.5).max(0.0));
            let gr0 = (r0 - spread).max(layout.center_radius * scale);
            let gr1 = r1 + spread;
            let ring_alpha = layer_alpha * glow_strength * alpha;
            if let Some(ring) =
                sector_outline_path(hx, hy, gr0, gr1, a0 - pad, a1 + pad, GLOW_LAYER_WIDTH)
            {
                window.paint_path(ring, with_alpha(glow_color, ring_alpha));
            }
        }
        let border_w = 2.0 * sel.max(hover) + 2.0 * sel;
        let border_alpha = (0.9 * hover).max(sel) * alpha;
        let light = if sel > 0.01 {
            accent_hover()
        } else {
            rgb(0xf4f6fa)
        };
        if let Some(outline) = sector_outline_path(hx, hy, r0, r1, a0, a1, border_w) {
            window.paint_path(outline, with_alpha(light, border_alpha));
        }
        if sel > 0.01 {
            let inset = border_w * 0.5 + 1.0;
            let ir0 = r0 + inset;
            let ir1 = r1 - inset;
            if ir1 > ir0 + 1.0 {
                let pad_in = if sweep >= TAU - 1e-4 {
                    0.0
                } else {
                    (inset / mid_r).min(sweep * 0.25)
                };
                if let Some(inner) =
                    sector_outline_path(hx, hy, ir0, ir1, a0 + pad_in, a1 - pad_in, 1.0)
                {
                    window.paint_path(inner, with_alpha(rgb(0x05070a), 0.75 * sel * alpha));
                }
            }
        }
    }
}

fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    Rgba {
        a: color.a * alpha.clamp(0.0, 1.0),
        ..color
    }
}

/// Build a filled annular sector path in window coordinates.
fn sector_path(cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32) -> Option<Path> {
    let mut builder = PathBuilder::fill();
    if !build_sector_path(&mut builder, cx, cy, r0, r1, a0, a1) {
        return None;
    }
    builder.build().ok()
}

/// Build a stroked annular sector outline in window coordinates.
fn sector_outline_path(
    cx: f32,
    cy: f32,
    r0: f32,
    r1: f32,
    a0: f32,
    a1: f32,
    width: f32,
) -> Option<Path> {
    let mut builder = PathBuilder::stroke(px(width.max(0.5)));
    if !build_sector_path(&mut builder, cx, cy, r0, r1, a0, a1) {
        return None;
    }
    builder.build().ok()
}

fn build_sector_path(
    builder: &mut PathBuilder,
    cx: f32,
    cy: f32,
    r0: f32,
    r1: f32,
    a0: f32,
    a1: f32,
) -> bool {
    let sweep = a1 - a0;
    if sweep <= 1e-5 || r1 <= r0 {
        return false;
    }
    if sweep >= TAU - 1e-4 {
        // Full ring: outer circle clockwise, inner circle counter-clockwise.
        // The default EvenOdd fill rule leaves the inner disc as a hole.
        let outer_start = point(px(cx + r1), px(cy));
        builder.move_to(outer_start);
        builder.arc_to(
            point(px(r1), px(r1)),
            px(0.0),
            false,
            true,
            point(px(cx - r1), px(cy)),
        );
        builder.arc_to(point(px(r1), px(r1)), px(0.0), false, true, outer_start);
        builder.line_to(point(px(cx + r0), px(cy)));
        builder.arc_to(
            point(px(r0), px(r0)),
            px(0.0),
            false,
            false,
            point(px(cx - r0), px(cy)),
        );
        builder.arc_to(
            point(px(r0), px(r0)),
            px(0.0),
            false,
            false,
            point(px(cx + r0), px(cy)),
        );
    } else {
        let large_arc = sweep > PI;
        let p0_out = point(px(cx + r1 * a0.cos()), px(cy + r1 * a0.sin()));
        let p1_out = point(px(cx + r1 * a1.cos()), px(cy + r1 * a1.sin()));
        let p1_in = point(px(cx + r0 * a1.cos()), px(cy + r0 * a1.sin()));
        let p0_in = point(px(cx + r0 * a0.cos()), px(cy + r0 * a0.sin()));
        builder.move_to(p0_out);
        builder.arc_to(point(px(r1), px(r1)), px(0.0), large_arc, true, p1_out);
        builder.line_to(p1_in);
        builder.arc_to(point(px(r0), px(r0)), px(0.0), large_arc, false, p0_in);
    }
    builder.close();
    true
}
