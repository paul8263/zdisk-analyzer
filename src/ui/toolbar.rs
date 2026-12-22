use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, IntoElement, div, px};

use crate::app::AppView;
use crate::scan::ScanMode;
use crate::ui::{
    TOOLBAR_H, accent, bg_hover, bg_panel, border, button_base, danger_button, text_muted,
    text_primary, text_secondary, toggle_button,
};
use crate::util::format::format_bytes;
use crate::viz::ViewMode;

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
    let basket_count = view.basket.len();
    let basket_button = if basket_count > 0 {
        toggle_button(
            "basket-toggle",
            format!(
                "待删除 {} · {}",
                basket_count,
                format_bytes(view.basket.total_size())
            ),
            view.basket_open,
        )
        .on_click(cx.listener(|view, _, _, cx| view.toggle_basket(cx)))
    } else {
        button_base("basket-toggle", "待删除", false)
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
        .child(basket_button)
        .child(div().w(px(1.0)).h(px(22.0)).bg(border()).flex_none())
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
                "view-sunburst",
                "圆环图",
                view.view_mode == ViewMode::Sunburst,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_view_mode(ViewMode::Sunburst, cx))),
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
