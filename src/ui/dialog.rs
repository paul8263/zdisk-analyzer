use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, IntoElement, div, px};

use crate::app::AppView;
use crate::ui::{
    STATUS_H, accent, bg_panel, bg_panel_alt, border, button_base, danger, danger_button, overlay,
    text_muted, text_primary, text_secondary,
};
use crate::util::format::format_bytes;

pub fn render_confirm_delete(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let Some(node_id) = view.confirm_delete else {
        return div().into_any_element();
    };
    let Some(tree) = view.tree.as_ref() else {
        return div().into_any_element();
    };
    let Some(node) = tree.nodes.get(node_id as usize) else {
        return div().into_any_element();
    };
    let path = tree.path_of(node_id);
    let deleting = view.deleting;

    div()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(overlay())
        .occlude()
        .child(
            div()
                .w(px(520.0))
                .p_5()
                .rounded_lg()
                .bg(bg_panel())
                .border_1()
                .border_color(border())
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_primary())
                        .child("删除到回收站？"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(text_primary())
                        .line_clamp(3)
                        .child(node.name.to_string()),
                )
                .child(div().text_xs().text_color(text_secondary()).child(format!(
                    "{} · {}",
                    format_bytes(node.size),
                    path.display()
                )))
                .child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .child("该项目将被移入回收站。清空回收站后，磁盘空间才会真正释放。"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(
                            button_base("dialog-cancel", "取消", !deleting).when(!deleting, |el| {
                                el.on_click(cx.listener(|view, _, _, cx| view.cancel_delete(cx)))
                            }),
                        )
                        .child(
                            danger_button(
                                "dialog-confirm",
                                if deleting {
                                    "正在删除…"
                                } else {
                                    "删除到回收站"
                                },
                                !deleting,
                            )
                            .when(!deleting, |el| {
                                el.on_click(cx.listener(|view, _, _, cx| view.execute_delete(cx)))
                            }),
                        ),
                ),
        )
        .into_any_element()
}

pub fn render_toast(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let Some(toast) = &view.toast else {
        return div().into_any_element();
    };
    div()
        .id("toast")
        .absolute()
        .right(px(16.0))
        .bottom(px(STATUS_H + 12.0))
        .max_w(px(560.0))
        .px_4()
        .py_3()
        .rounded_md()
        .bg(bg_panel_alt())
        .border_1()
        .border_color(if toast.is_error { danger() } else { accent() })
        .text_sm()
        .text_color(text_primary())
        .cursor_pointer()
        .on_click(cx.listener(|view, _, _, cx| view.dismiss_toast(cx)))
        .child(toast.text.clone())
        .into_any_element()
}
