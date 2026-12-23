use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, BorderStyle, Bounds, Context, Corners, FontWeight, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, canvas, div, point, px, quad, rgb, size,
};

use crate::app::AppView;
use crate::scan::ScanMode;
use crate::ui::{
    TOOLBAR_H, accent, bg_hover, bg_panel, bg_panel_alt, border, button_base, danger_button,
    text_muted, text_primary, text_secondary, toggle_button,
};
use crate::viz::ViewMode;
use crate::viz::sunburst::{MAX_RINGS, MIN_RINGS};

const RING_SLIDER_W: f32 = 92.0;
const RING_SLIDER_H: f32 = 24.0;
const RING_SLIDER_PAD: f32 = 7.0;

fn ring_slider_x(rings: u32) -> f32 {
    let t = (rings.clamp(MIN_RINGS, MAX_RINGS) - MIN_RINGS) as f32 / (MAX_RINGS - MIN_RINGS) as f32;
    RING_SLIDER_PAD + t * (RING_SLIDER_W - RING_SLIDER_PAD * 2.0)
}

fn ring_slider_value(local_x: f32) -> u32 {
    let usable = RING_SLIDER_W - RING_SLIDER_PAD * 2.0;
    let t = ((local_x - RING_SLIDER_PAD) / usable).clamp(0.0, 1.0);
    let steps = (MAX_RINGS - MIN_RINGS) as f32;
    MIN_RINGS + (t * steps).round() as u32
}

fn render_rings_slider(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let rings = view.sunburst_rings.clamp(MIN_RINGS, MAX_RINGS);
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
            let mid_y = RING_SLIDER_H * 0.5;
            let usable = RING_SLIDER_W - RING_SLIDER_PAD * 2.0;
            let track_left = RING_SLIDER_PAD - 1.5;
            let knob_x = ring_slider_x(rings);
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
            let fill_w = (knob_x - RING_SLIDER_PAD).max(0.0);
            if fill_w > 0.0 {
                window.paint_quad(quad(
                    Bounds {
                        origin: point(ox + px(RING_SLIDER_PAD), oy + px(mid_y - 2.0)),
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
                let dot_x = f32::from(ox) + ring_slider_x(step);
                let color = if step <= rings {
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
        if let Some(bounds) = *down_cell.borrow() {
            let local_x = f32::from(event.position.x - bounds.origin.x);
            view.set_sunburst_rings(ring_slider_value(local_x), cx);
        }
    });
    let on_move = cx.listener(move |view, event: &MouseMoveEvent, _window, cx| {
        if event.pressed_button == Some(MouseButton::Left)
            && let Some(bounds) = *move_cell.borrow()
        {
            let local_x = f32::from(event.position.x - bounds.origin.x);
            view.set_sunburst_rings(ring_slider_value(local_x), cx);
        }
    });

    div()
        .id("rings-control")
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(30.0))
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(border())
        .bg(bg_panel_alt())
        .child(div().text_xs().text_color(text_secondary()).child("圈数"))
        .child(
            div()
                .id("rings-slider")
                .w(px(RING_SLIDER_W))
                .h(px(RING_SLIDER_H))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, on_down)
                .on_mouse_move(on_move)
                .child(track.size_full()),
        )
        .child(
            div()
                .text_xs()
                .text_color(text_primary())
                .w(px(26.0))
                .child(format!("{rings} 圈")),
        )
        .into_any_element()
}

pub fn render_toolbar(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let scanning = view.is_scanning();

    let mut crumbs = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .flex_1()
        .min_w_0()
        .overflow_hidden();

    if let Some(tree) = &view.tree {
        let chain = tree.ancestors(view.focus);
        let len = chain.len();
        for (i, &id) in chain.iter().enumerate() {
            let node = tree.node(id);
            let is_last = i + 1 == len;
            let crumb = div()
                .id(("crumb", id))
                .flex()
                .items_center()
                .h(px(28.0))
                .px_2()
                .rounded_md()
                .text_sm()
                .text_color(if is_last {
                    text_primary()
                } else {
                    text_secondary()
                })
                .whitespace_nowrap()
                .max_w(px(200.0))
                .overflow_hidden()
                .truncate()
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(move |view, _, _, cx| view.focus_node(id, cx)))
                .child(node.name.to_string());
            crumbs = crumbs.child(crumb);
            if !is_last {
                crumbs = crumbs.child(
                    div()
                        .text_sm()
                        .text_color(text_muted())
                        .flex_none()
                        .child("›"),
                );
            }
        }
    } else {
        crumbs = crumbs.child(
            div()
                .text_sm()
                .text_color(text_muted())
                .whitespace_nowrap()
                .truncate()
                .child("选择一个磁盘或文件夹开始分析"),
        );
    }

    let rings_slider = render_rings_slider(view, cx);
    let mft_active = view.scan_mode != ScanMode::Standard;
    let can_rescan = view.last_scan_path.is_some() && !scanning;
    let scan_action = if scanning {
        danger_button("scan-action", "停止", true)
            .on_click(cx.listener(|view, _, _, cx| view.cancel_scan(cx)))
    } else {
        button_base("scan-action", "重新扫描", can_rescan).when(can_rescan, |el| {
            el.on_click(cx.listener(|view, _, _, cx| view.rescan(cx)))
        })
    };

    let right = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .flex_none()
        .child(
            button_base("pick-folder", "选择文件夹", true)
                .on_click(cx.listener(|view, _, _, cx| view.pick_folder(cx))),
        )
        .child(scan_action)
        .child(div().w(px(1.0)).h(px(22.0)).bg(border()).flex_none())
        .child(
            toggle_button(
                "view-sunburst",
                "圆环图",
                view.view_mode == ViewMode::Sunburst,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_view_mode(ViewMode::Sunburst, cx))),
        )
        .child(
            toggle_button(
                "view-treemap",
                "方块图",
                view.view_mode == ViewMode::Treemap,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_view_mode(ViewMode::Treemap, cx))),
        )
        .when(view.view_mode == ViewMode::Sunburst, |el| {
            el.child(rings_slider)
        })
        .child(div().w(px(1.0)).h(px(22.0)).bg(border()).flex_none())
        .child(
            toggle_button(
                "mode-mft",
                if mft_active {
                    "快速扫描: 开"
                } else {
                    "快速扫描: 关"
                },
                mft_active,
            )
            .on_click(cx.listener(|view, _, _, cx| view.toggle_mft_mode(cx))),
        );

    div()
        .h(px(TOOLBAR_H))
        .w_full()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .bg(bg_panel())
        .border_b_1()
        .border_color(border())
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_none()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .text_color(accent())
                        .child("ZDisk"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .child("磁盘空间分析"),
                ),
        )
        .child(crumbs)
        .child(right)
        .into_any_element()
}
