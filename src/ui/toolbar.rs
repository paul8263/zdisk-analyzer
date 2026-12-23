use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, IntoElement, Stateful, div, px, svg};

use crate::app::AppView;
use crate::scan::ScanMode;
use crate::ui::icons;
use crate::ui::{
    TOOLBAR_H, accent, bg_hover, bg_panel, bg_panel_alt, border, button_base, danger_button,
    text_muted, text_primary, text_secondary, toggle_button,
};
use crate::viz::ViewMode;

fn nav_button(id: &'static str, icon: &'static [u8], enabled: bool) -> Stateful<Div> {
    let color = if enabled {
        text_primary()
    } else {
        text_muted()
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(30.0))
        .w(px(32.0))
        .rounded_md()
        .border_1()
        .border_color(border())
        .bg(bg_panel_alt())
        .text_color(color)
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(bg_hover()).border_color(accent()))
        })
        .child(svg().data(icon).size(px(17.0)).text_color(color))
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

    let can_back = view.can_go_back();
    let can_forward = view.can_go_forward();
    let nav_buttons = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .flex_none()
        .child(
            nav_button("nav-back", icons::CHEVRON_LEFT, can_back).when(can_back, |el| {
                el.on_click(cx.listener(|view, _, _, cx| view.go_back(cx)))
            }),
        )
        .child(
            nav_button("nav-forward", icons::CHEVRON_RIGHT, can_forward).when(can_forward, |el| {
                el.on_click(cx.listener(|view, _, _, cx| view.go_forward(cx)))
            }),
        );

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
        .child(
            toggle_button(
                "view-large-files",
                "大文件",
                view.view_mode == ViewMode::LargeFiles,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_view_mode(ViewMode::LargeFiles, cx))),
        )
        .child(
            toggle_button(
                "view-duplicates",
                "重复文件",
                view.view_mode == ViewMode::Duplicates,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_view_mode(ViewMode::Duplicates, cx))),
        )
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
                .id("about-open")
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_none()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(|view, _, _, cx| view.open_about(cx)))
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
        .child(nav_buttons)
        .child(right)
        .into_any_element()
}
