use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, IntoElement, div, px};

use crate::app::AppView;
use crate::ui::{
    STATUS_H, accent, bg_panel, bg_panel_alt, border, button_base, danger, danger_button, overlay,
    text_muted, text_primary, text_secondary,
};
use crate::util::format::format_bytes;

pub fn render_confirm_delete(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    if !view.confirm_delete_all {
        return div().into_any_element();
    }
    let items = view.basket.items();
    let count = items.len();
    let total = view.basket.total_size();
    let deleting = view.deleting;

    let mut preview = div()
        .flex()
        .flex_col()
        .gap_1()
        .max_h(px(160.0))
        .overflow_hidden();
    for item in items.iter().take(5) {
        preview = preview.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .text_xs()
                        .text_color(text_primary())
                        .whitespace_nowrap()
                        .truncate()
                        .child(item.path.display().to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(text_secondary())
                        .flex_none()
                        .whitespace_nowrap()
                        .child(format_bytes(item.size)),
                ),
        );
    }
    if count > 5 {
        preview = preview.child(
            div()
                .text_xs()
                .text_color(text_muted())
                .child(format!("… 还有 {} 项", count - 5)),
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
        .bg(overlay())
        .occlude()
        .child(
            div()
                .w(px(560.0))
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
                        .child("全部删除到回收站？"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(text_secondary())
                        .child(format!("共 {count} 项 · {}", format_bytes(total))),
                )
                .child(preview)
                .child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .child("这些项目将被移入回收站。清空回收站后，磁盘空间才会真正释放。"),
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
                                    "全部删除"
                                },
                                !deleting,
                            )
                            .when(!deleting, |el| {
                                el.on_click(
                                    cx.listener(|view, _, _, cx| view.execute_delete_all(cx)),
                                )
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
    let bottom = STATUS_H
        + if view.basket_open {
            view.basket_height
        } else {
            0.0
        }
        + 12.0;
    div()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(bottom))
        .flex()
        .justify_center()
        .child(
            div()
                .id("toast")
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
                .child(toast.text.clone()),
        )
        .into_any_element()
}
