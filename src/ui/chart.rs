use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, BorderStyle, Bounds, Context, Corners, FontWeight, Hsla, IntoElement,
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, Path, PathBuilder, Pixels, Point,
    Rgba, Window, canvas, div, point, px, quad, rgb, rgba, size,
};

use crate::app::AppView;
use crate::scan::tree::NodeId;
use crate::ui::{TOOLBAR_H, bg_chart, bg_panel, border, text_muted, text_primary, text_secondary};
use crate::util::format::{format_bytes, format_percent};
use crate::viz::ViewMode;
use crate::viz::palette;
use crate::viz::sunburst::SunburstLayout;
use crate::viz::treemap::TreemapLayout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartKey {
    pub revision: u64,
    pub focus: NodeId,
    pub mode: ViewMode,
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
}

/// Recompute the chart layout if the tree, focus, view mode or chart size changed.
pub fn ensure_layout(view: &mut AppView, width: f32, height: f32) {
    let Some(tree) = view.tree.clone() else {
        let mut state = view.chart_state.borrow_mut();
        state.layout = None;
        state.key = None;
        return;
    };
    let key = ChartKey {
        revision: view.tree_revision,
        focus: view.focus,
        mode: view.view_mode,
        width_bits: width.to_bits(),
        height_bits: height.to_bits(),
    };
    {
        let state = view.chart_state.borrow();
        if state.key == Some(key) && state.layout.is_some() {
            return;
        }
    }
    let layout = match view.view_mode {
        ViewMode::Treemap => ChartLayout::Treemap(Rc::new(TreemapLayout::compute(
            &tree, view.focus, width, height,
        ))),
        ViewMode::Sunburst => ChartLayout::Sunburst(Rc::new(SunburstLayout::compute(
            &tree, view.focus, width, height,
        ))),
    };
    let mut state = view.chart_state.borrow_mut();
    state.layout = Some(layout);
    state.key = Some(key);
}

fn local_point(view: &AppView, position: Point<Pixels>) -> (f32, f32) {
    (
        f32::from(position.x) - view.sidebar_width(),
        f32::from(position.y) - TOOLBAR_H,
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

pub fn render_chart(
    view: &AppView,
    cx: &mut Context<AppView>,
    chart_w: f32,
    chart_h: f32,
) -> AnyElement {
    let layout = view.chart_state.borrow().layout.clone();
    let hovered = view.hovered;
    let selected = view.selected;
    let paint_layout = layout.clone();

    let paint = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _cx: &mut App| {
        let Some(layout) = &paint_layout else {
            return;
        };
        match layout {
            ChartLayout::Treemap(l) => paint_treemap(l, bounds.origin, hovered, selected, window),
            ChartLayout::Sunburst(l) => paint_sunburst(l, bounds.origin, hovered, selected, window),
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
            if view.hovered != hit || view.hover_pos != new_pos {
                view.hovered = hit;
                view.hover_pos = new_pos;
                cx.notify();
            }
        }))
        .on_mouse_exit(cx.listener(|view, _event: &MouseExitEvent, _window, cx| {
            if view.hovered.is_some() || view.hover_pos.is_some() {
                view.hovered = None;
                view.hover_pos = None;
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, _window, cx| {
                view.handle_chart_click(event, cx);
            }),
        )
        .child(canvas(move |_, _, _| {}, paint).size_full());

    // Labels for large treemap tiles, drawn as absolutely positioned divs over
    // the canvas. Labels use a fixed 14px line height and stay inside their tile:
    // directory names live in the header strip; a directory at the last displayed
    // level shows its size right below the header, and file names/sizes are only
    // drawn when the tile has room for them.
    if let (Some(tree), Some(ChartLayout::Treemap(l))) = (view.tree.as_ref(), layout.as_ref()) {
        for rect in l.label_candidates(80) {
            let node = tree.node(rect.node_id);
            let width = (rect.w - 8.0).max(0.0);
            if width < 24.0 {
                continue;
            }
            if rect.is_dir {
                let header = rect.header_height();
                if header <= 0.0 {
                    continue;
                }
                let color = label_color(palette::darken(rect.color, 0.6));
                container = container.child(
                    div()
                        .absolute()
                        .left(px(rect.x + 4.0))
                        .top(px(rect.y + 2.0))
                        .w(px(width))
                        .h(px(header - 3.0))
                        .overflow_hidden()
                        .child(
                            div()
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
                    let size_color = label_color(rect.color);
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
                let color = label_color(rect.color);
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
    if let (Some(tree), Some(ChartLayout::Sunburst(l))) = (view.tree.as_ref(), layout.as_ref()) {
        let focus_node = tree.node(view.focus);
        let r = l.center_radius;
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
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_primary())
                        .max_w(px(r * 1.6))
                        .whitespace_nowrap()
                        .truncate()
                        .child(focus_node.name.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(text_secondary())
                        .child(format_bytes(focus_node.size)),
                )
                .when(view.focus != tree.root, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(text_muted())
                            .child("点击中心返回上级"),
                    )
                }),
        );
    }

    // Hover tooltip, anchored to the cursor and flipped away from the chart
    // edges so it never covers a fixed corner of the chart.
    if let (Some(hid), Some(tree)) = (hovered, view.tree.as_ref())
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
        let est_w = (text_w(&name_line, 8.5, 14.0)
            .max(text_w(&size_line, 7.0, 12.0))
            .max(text_w(&path_line, 7.0, 12.0))
            + 28.0)
            .clamp(190.0, 420.0);
        let est_h = 78.0;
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
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgba(0x0c0f14f2))
                .border_1()
                .border_color(border())
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .line_height(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_primary())
                        .whitespace_nowrap()
                        .truncate()
                        .child(name_line),
                )
                .child(
                    div()
                        .text_xs()
                        .line_height(px(16.0))
                        .text_color(text_secondary())
                        .whitespace_nowrap()
                        .truncate()
                        .child(size_line),
                )
                .child(
                    div()
                        .text_xs()
                        .line_height(px(16.0))
                        .text_color(text_muted())
                        .whitespace_nowrap()
                        .truncate()
                        .child(path_line),
                ),
        );
    }

    // Hint when the tree is empty.
    if view.tree.is_some() && layout.is_some() {
        let empty = match layout.as_ref() {
            Some(ChartLayout::Treemap(l)) => l.rects.is_empty(),
            Some(ChartLayout::Sunburst(l)) => l.sectors.is_empty(),
            None => true,
        };
        if empty {
            container = container.child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_sm()
                            .text_color(text_secondary())
                            .child("此目录为空或没有可显示的内容"),
                    ),
            );
        }
    }

    container.into_any_element()
}

fn paint_treemap(
    layout: &TreemapLayout,
    origin: Point<Pixels>,
    hovered: Option<NodeId>,
    selected: Option<NodeId>,
    window: &mut Window,
) {
    let border_color: Hsla = bg_chart().into();
    for r in &layout.rects {
        let bounds = Bounds {
            origin: point(origin.x + px(r.x), origin.y + px(r.y)),
            size: size(px(r.w), px(r.h)),
        };
        let mut color = r.color;
        if hovered == Some(r.node_id) || selected == Some(r.node_id) {
            color = palette::hover_color(color);
        }
        window.paint_quad(quad(
            bounds,
            px(0.0),
            color,
            px(1.0),
            border_color,
            BorderStyle::Solid,
        ));
        let header = r.header_height();
        if header > 0.0 {
            let header_bounds = Bounds {
                origin: bounds.origin,
                size: size(bounds.size.width, px(header)),
            };
            window.paint_quad(quad(
                header_bounds,
                px(0.0),
                palette::darken(color, 0.6),
                px(0.0),
                border_color,
                BorderStyle::Solid,
            ));
        }
    }
}

fn paint_sunburst(
    layout: &SunburstLayout,
    origin: Point<Pixels>,
    hovered: Option<NodeId>,
    selected: Option<NodeId>,
    window: &mut Window,
) {
    let ox = f32::from(origin.x);
    let oy = f32::from(origin.y);
    let cx = ox + layout.center_x;
    let cy = oy + layout.center_y;
    let cr = layout.center_radius;

    let center_bounds = Bounds {
        origin: point(px(cx - cr), px(cy - cr)),
        size: size(px(cr * 2.0), px(cr * 2.0)),
    };
    let border_color: Hsla = bg_chart().into();
    window.paint_quad(quad(
        center_bounds,
        Corners::all(px(cr)),
        bg_panel(),
        px(1.0),
        border_color,
        BorderStyle::Solid,
    ));

    for sector in &layout.sectors {
        let Some(path) = sector_path(cx, cy, sector.r0, sector.r1, sector.a0, sector.a1) else {
            continue;
        };
        let mut color = sector.color;
        if hovered == Some(sector.node_id) || selected == Some(sector.node_id) {
            color = palette::hover_color(color);
        }
        window.paint_path(path, color);
    }
}

/// Build a filled annular sector path in window coordinates.
fn sector_path(cx: f32, cy: f32, r0: f32, r1: f32, a0: f32, a1: f32) -> Option<Path> {
    let sweep = a1 - a0;
    if sweep <= 1e-5 || r1 <= r0 {
        return None;
    }
    let mut builder = PathBuilder::fill();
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
    builder.build().ok()
}
