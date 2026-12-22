use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, MouseDownEvent, div, px, svg,
};

use crate::app::AppView;
use crate::scan::basket::MarkState;
use crate::ui::icons;
use crate::ui::{
    bg_hover, bg_panel, border, button_base, danger, danger_button, text_muted, text_primary,
    text_secondary, warning,
};
use crate::util::format::format_bytes;

pub fn render_basket(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let items = view.basket.items();
    let count = items.len();
    let total = view.basket.total_size();
    let deleting = view.deleting;

    let resize_handle = div()
        .id("basket-resize-handle")
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .h(px(8.0))
        .flex_none()
        .cursor_row_resize()
        .hover(|s| s.bg(bg_hover()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, _window, cx| {
                view.start_basket_resize(event, cx)
            }),
        )
        .child(div().w(px(44.0)).h(px(3.0)).rounded_full().bg(text_muted()));

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .h(px(44.0))
        .flex_none()
        .border_b_1()
        .border_color(border())
        .child(
            svg()
                .data(icons::TRASH)
                .size(px(16.0))
                .flex_none()
                .text_color(danger()),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text_primary())
                .flex_none()
                .child("待删除"),
        )
        .child(
            div()
                .text_xs()
                .text_color(text_secondary())
                .flex_none()
                .whitespace_nowrap()
                .child(format!("{count} 项 · {}", format_bytes(total))),
        )
        .when(deleting, |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(warning())
                    .flex_none()
                    .whitespace_nowrap()
                    .child(format!(
                        "正在删除 {}/{}…",
                        view.delete_done, view.delete_total
                    )),
            )
        })
        .child(div().flex_1())
        .child(
            div()
                .text_xs()
                .text_color(text_muted())
                .flex_none()
                .whitespace_nowrap()
                .child("移入回收站后需清空回收站才会释放空间"),
        )
        .child(
            button_base("basket-clear", "清空列表", !deleting && count > 0)
                .when(!deleting && count > 0, |el| {
                    el.on_click(cx.listener(|view, _, _, cx| view.clear_basket(cx)))
                }),
        )
        .child(
            danger_button(
                "basket-delete-all",
                "全部删除到回收站",
                !deleting && count > 0,
            )
            .when(!deleting && count > 0, |el| {
                el.on_click(cx.listener(|view, _, _, cx| view.request_delete_all(cx)))
            }),
        )
        .child(
            div()
                .id("basket-close")
                .text_sm()
                .text_color(text_secondary())
                .cursor_pointer()
                .hover(|s| s.text_color(text_primary()))
                .on_click(cx.listener(|view, _, _, cx| view.set_basket_open(false, cx)))
                .child("×"),
        );

    let mut list = div()
        .id("basket-list")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll();

    if items.is_empty() {
        list = list.child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(text_muted())
                .child("在图中选中文件或目录后按 Space 或点击「标记待删除」"),
        );
    } else {
        for (index, item) in items.iter().enumerate() {
            let status = match &item.state {
                MarkState::Ready => None,
                MarkState::Missing => Some((false, "不在当前扫描中".to_string())),
                MarkState::Failed(message) => Some((true, format!("失败：{message}"))),
            };

            let locate = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(text_primary())
                                .whitespace_nowrap()
                                .truncate()
                                .child(item.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(text_muted())
                                .flex_none()
                                .child(if item.is_dir { "文件夹" } else { "文件" }),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .whitespace_nowrap()
                        .truncate()
                        .child(item.path.display().to_string()),
                );

            let mut main = div()
                .id(("basket-locate", index))
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .px_2()
                .py_1()
                .rounded_md()
                .when(!deleting, |el| {
                    el.cursor_pointer().hover(|s| s.bg(bg_hover())).on_click(
                        cx.listener(move |view, _, _, cx| view.locate_basket_item(index, cx)),
                    )
                })
                .child(
                    svg()
                        .data(icons::TRASH)
                        .size(px(14.0))
                        .flex_none()
                        .text_color(danger()),
                )
                .child(locate);

            if let Some((is_failed, text)) = status {
                main = main.child(
                    div()
                        .text_xs()
                        .text_color(if is_failed { danger() } else { warning() })
                        .flex_none()
                        .whitespace_nowrap()
                        .truncate()
                        .max_w(px(180.0))
                        .child(text),
                );
            }

            main = main.child(
                div()
                    .text_sm()
                    .text_color(text_secondary())
                    .flex_none()
                    .whitespace_nowrap()
                    .child(format_bytes(item.size)),
            );

            let row = div()
                .id(("basket-row", index))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .flex_none()
                .border_b_1()
                .border_color(border())
                .child(main)
                .child(
                    button_base(("basket-remove", index), "移除", !deleting).when(
                        !deleting,
                        |el| {
                            el.on_click(
                                cx.listener(move |view, _, _, cx| view.unmark_index(index, cx)),
                            )
                        },
                    ),
                );
            list = list.child(row);
        }
    }

    div()
        .h(px(view.basket_height))
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .bg(bg_panel())
        .border_t_1()
        .border_color(border())
        .child(resize_handle)
        .child(header)
        .child(list)
        .into_any_element()
}
