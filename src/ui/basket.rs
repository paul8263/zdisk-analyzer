use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, IntoElement, MouseButton, MouseDownEvent, Rgba, Stateful,
    div, px, svg,
};

use crate::app::{AppView, BasketFilter, BasketSort};
use crate::i18n;
use crate::scan::basket::MarkState;
use crate::ui::icons;
use crate::ui::{
    BASKET_DOCK_H, accent, bg_hover, bg_panel, bg_panel_alt, border, button_base, danger,
    danger_button, text_muted, text_primary, text_secondary, toggle_button, warning,
};
use crate::util::format::format_bytes;

fn action_link(id: impl Into<gpui::ElementId>, label: &'static str, color: Rgba) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_md()
        .text_xs()
        .text_color(color)
        .flex_none()
        .cursor_pointer()
        .hover(|s| s.bg(bg_hover()))
        .child(label)
}

fn basket_search_box(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let focused = view.basket_search_focus;
    let has_query = !view.basket_query.is_empty();
    let text = if has_query {
        if focused {
            format!("{}|", view.basket_query)
        } else {
            view.basket_query.clone()
        }
    } else if focused {
        "|".to_string()
    } else {
        i18n::tr("搜索名称", "Search name").to_string()
    };
    let color = if has_query || focused {
        text_primary()
    } else {
        text_muted()
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .flex_none()
        .child(
            div()
                .id("basket-search")
                .flex()
                .flex_row()
                .items_center()
                .w(px(220.0))
                .h(px(28.0))
                .px_2()
                .rounded_md()
                .border_1()
                .border_color(if focused { accent() } else { border() })
                .bg(bg_panel_alt())
                .cursor_pointer()
                .on_click(cx.listener(|view, _, _, cx| view.set_basket_search_focus(true, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(color)
                        .whitespace_nowrap()
                        .truncate()
                        .child(text),
                ),
        )
        .when(has_query, |el| {
            el.child(
                action_link("basket-search-clear", i18n::tr("清除", "Clear"), text_secondary())
                    .on_click(cx.listener(|view, _, _, cx| view.clear_basket_query(cx))),
            )
        })
        .into_any_element()
}

pub fn render_basket(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let items = view.basket.items();
    let count = items.len();
    let total = view.basket.total_size();
    let reclaimable = view.basket.reclaimable_size();
    let failed_count = view.basket.failed_count();
    let missing_count = view.basket.missing_count();
    let deleting = view.deleting;

    if !view.basket_open {
        return render_dock_bar(view, cx);
    }

    let query = view.basket_query.trim().to_lowercase();
    let mut visible: Vec<(&crate::scan::basket::MarkedItem, usize)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| match view.basket_filter {
            BasketFilter::All => true,
            BasketFilter::Failed => matches!(item.state, MarkState::Failed(_)),
            BasketFilter::Missing => matches!(item.state, MarkState::Missing),
            BasketFilter::Ready => matches!(item.state, MarkState::Ready),
        })
        .filter(|(_, item)| query.is_empty() || item.name.to_lowercase().contains(&query))
        .map(|(index, item)| (item, index))
        .collect();
    match view.basket_sort {
        BasketSort::Default => visible.sort_by_key(|(_, index)| *index),
        BasketSort::SizeDesc => {
            visible.sort_by(|a, b| b.0.size.cmp(&a.0.size).then_with(|| a.1.cmp(&b.1)))
        }
        BasketSort::SizeAsc => {
            visible.sort_by(|a, b| a.0.size.cmp(&b.0.size).then_with(|| a.1.cmp(&b.1)))
        }
        BasketSort::Name => visible.sort_by(|a, b| {
            a.0.name
                .to_lowercase()
                .cmp(&b.0.name.to_lowercase())
                .then_with(|| a.1.cmp(&b.1))
        }),
    }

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

    let header_left = div()
        .id("basket-collapse")
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .flex_none()
        .cursor_pointer()
        .on_click(cx.listener(|view, _, _, cx| view.set_basket_open(false, cx)))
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
                .child(i18n::tr("待删除", "To Delete")),
        )
        .child(
            div()
                .text_xs()
                .text_color(text_secondary())
                .flex_none()
                .whitespace_nowrap()
                .child(i18n::tr_string(
                    format!(
                        "{count} 项 · 总大小 {} · 预计释放 {}",
                        format_bytes(total),
                        format_bytes(reclaimable)
                    ),
                    format!(
                        "{count} items · {} total · {} to free",
                        format_bytes(total),
                        format_bytes(reclaimable)
                    ),
                )),
        )
        .when(failed_count > 0, |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(danger())
                    .flex_none()
                    .whitespace_nowrap()
                    .child(i18n::tr_string(
                        format!("{failed_count} 项失败"),
                        format!("{failed_count} failed"),
                    )),
            )
        })
        .when(missing_count > 0, |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(warning())
                    .flex_none()
                    .whitespace_nowrap()
                    .child(i18n::tr_string(
                        format!("{missing_count} 项不可用"),
                        format!("{missing_count} unavailable"),
                    )),
            )
        })
        .when(deleting, |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(warning())
                    .flex_none()
                    .whitespace_nowrap()
                    .child(i18n::tr_string(
                        format!(
                            "{} {}/{}…",
                            if view.delete_retry_mode {
                                "正在重试"
                            } else {
                                "正在删除"
                            },
                            view.delete_done,
                            view.delete_total
                        ),
                        format!(
                            "{} {}/{}…",
                            if view.delete_retry_mode {
                                "Retrying"
                            } else {
                                "Deleting"
                            },
                            view.delete_done,
                            view.delete_total
                        ),
                    )),
            )
        });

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
        .child(header_left)
        .child(div().flex_1())
        .child(
            div()
                .text_xs()
                .text_color(text_muted())
                .flex_none()
                .whitespace_nowrap()
                .child(i18n::tr(
                    "移入回收站后需清空回收站才会释放空间",
                    "Space is freed only after emptying the Recycle Bin",
                )),
        )
        .child(
            button_base(
                "basket-clear",
                i18n::tr("清空列表", "Clear List"),
                !deleting && count > 0,
            )
                .when(!deleting && count > 0, |el| {
                    el.on_click(cx.listener(|view, _, _, cx| view.clear_basket(cx)))
                }),
        )
        .child(
            danger_button(
                "basket-delete-all",
                i18n::tr("全部删除到回收站", "Delete All to Recycle Bin"),
                !deleting && count > 0,
            )
            .when(!deleting && count > 0, |el| {
                el.on_click(cx.listener(|view, _, _, cx| view.request_delete_all(cx)))
            }),
        )
        .child(
            div()
                .id("basket-collapse-btn")
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .flex_none()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(|view, _, _, cx| view.set_basket_open(false, cx)))
                .child(div().text_xs().text_color(text_secondary()).child(i18n::tr("收起", "Collapse")))
                .child(div().text_xs().text_color(text_secondary()).child("▼")),
        );

    let sort_controls = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(div().text_xs().text_color(text_muted()).child(i18n::tr("排序", "Sort")))
        .children(
            [
                (BasketSort::Default, i18n::tr("加入顺序", "Added")),
                (BasketSort::SizeDesc, i18n::tr("大小↓", "Size ↓")),
                (BasketSort::SizeAsc, i18n::tr("大小↑", "Size ↑")),
                (BasketSort::Name, i18n::tr("名称", "Name")),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (sort, label))| {
                toggle_button(("basket-sort", index), label, view.basket_sort == sort)
                    .on_click(cx.listener(move |view, _, _, cx| view.set_basket_sort(sort, cx)))
            }),
        );

    let filter_controls = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(div().text_xs().text_color(text_muted()).child(i18n::tr("筛选", "Filter")))
        .children(
            [
                (BasketFilter::All, i18n::tr("全部", "All")),
                (BasketFilter::Failed, i18n::tr("失败", "Failed")),
                (BasketFilter::Missing, i18n::tr("缺失", "Missing")),
                (BasketFilter::Ready, i18n::tr("正常", "Ready")),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (filter, label))| {
                toggle_button(
                    ("basket-filter", index),
                    label,
                    view.basket_filter == filter,
                )
                .on_click(cx.listener(move |view, _, _, cx| view.set_basket_filter(filter, cx)))
            }),
        );

    let toolbar = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_4()
        .h(px(42.0))
        .flex_none()
        .border_b_1()
        .border_color(border())
        .child(basket_search_box(view, cx))
        .child(
            div()
                .text_xs()
                .text_color(text_secondary())
                .flex_none()
                .whitespace_nowrap()
                .child(i18n::tr_string(
                    format!("显示 {} / {} 项", visible.len(), count),
                    format!("Showing {} / {}", visible.len(), count),
                )),
        )
        .child(div().flex_1())
        .child(sort_controls)
        .child(filter_controls)
        .when(failed_count > 0, |el| {
            el.child(
                button_base(
                    "basket-retry-failed",
                    i18n::tr_string(
                        format!("重试失败项 ({failed_count})"),
                        format!("Retry Failed ({failed_count})"),
                    ),
                    !deleting,
                )
                .when(!deleting, |el| {
                    el.on_click(cx.listener(|view, _, _, cx| view.retry_failed_basket_items(cx)))
                }),
            )
        });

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
                .child(i18n::tr(
                    "在图中选中文件或目录后按 Space 或点击「标记待删除」",
                    "Select a file or folder in the chart and press Space or click \"Mark for Deletion\"",
                )),
        );
    } else if visible.is_empty() {
        list = list.child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(text_muted())
                .child(i18n::tr("没有匹配的待删除项", "No matching items")),
        );
    } else {
        for (item, index) in visible {
            let status = match &item.state {
                MarkState::Ready => None,
                MarkState::Missing => Some((
                    warning(),
                    i18n::tr("不在当前扫描中", "Not in current scan").to_string(),
                )),
                MarkState::Failed(message) => Some((
                    danger(),
                    i18n::tr_string(format!("失败：{message}"), format!("Failed: {message}")),
                )),
                MarkState::Deleting => Some((
                    accent(),
                    i18n::tr("正在删除…", "Deleting…").to_string(),
                )),
            };
            let highlighted = view.basket_highlight.as_deref() == Some(item.key.as_str());
            let key = item.key.clone();
            let row_deleting = matches!(item.state, MarkState::Deleting);
            let is_failed = matches!(item.state, MarkState::Failed(_));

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
                                .child(if item.is_dir {
                                    i18n::tr("文件夹", "Folder")
                                } else {
                                    i18n::tr("文件", "File")
                                }),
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

            let locate_key = key.clone();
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
                .when(highlighted, |el| el.bg(accent().opacity(0.16)))
                .when(!deleting, |el| {
                    el.cursor_pointer().hover(|s| s.bg(bg_hover())).on_click(
                        cx.listener(move |view, _, _, cx| view.locate_basket_key(&locate_key, cx)),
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

            if let Some((color, text)) = status {
                main = main.child(
                    div()
                        .text_xs()
                        .text_color(color)
                        .flex_none()
                        .whitespace_nowrap()
                        .truncate()
                        .max_w(px(220.0))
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

            let hover_node = item.node_id;
            let remove_key = key.clone();
            let retry_key = key.clone();
            let can_remove = !deleting && !row_deleting;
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
                .on_hover(cx.listener(move |view, hovered: &bool, _window, cx| {
                    if *hovered {
                        view.set_basket_hover(hover_node, cx);
                    } else if let Some(id) = hover_node {
                        view.clear_basket_hover_if(id, cx);
                    }
                }))
                .child(main)
                .when(is_failed, |el| {
                    el.child(
                        button_base(("basket-retry", index), i18n::tr("重试", "Retry"), !deleting).when(
                            !deleting,
                            |el| {
                                el.on_click(cx.listener(move |view, _, _, cx| {
                                    view.retry_basket_item(retry_key.clone(), cx)
                                }))
                            },
                        ),
                    )
                })
                .child(
                    button_base(("basket-remove", index), i18n::tr("移除", "Remove"), can_remove).when(
                        can_remove,
                        |el| {
                            el.on_click(
                                cx.listener(move |view, _, _, cx| view.unmark_key(&remove_key, cx)),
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
        .child(toolbar)
        .child(list)
        .into_any_element()
}

fn render_dock_bar(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let count = view.basket.len();
    let total = view.basket.total_size();
    let failed_count = view.basket.failed_count();
    let missing_count = view.basket.missing_count();
    div()
        .id("basket-dock")
        .h(px(BASKET_DOCK_H))
        .w_full()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .px_4()
        .bg(bg_panel())
        .border_t_1()
        .border_color(border())
        .cursor_pointer()
        .hover(|s| s.bg(bg_hover()))
        .on_click(cx.listener(|view, _, _, cx| view.set_basket_open(true, cx)))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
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
                        .child(i18n::tr("待删除", "To Delete")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(text_secondary())
                        .whitespace_nowrap()
                        .child(i18n::tr_string(
                            format!("{count} 项 · {}", format_bytes(total)),
                            format!("{count} items · {}", format_bytes(total)),
                        )),
                )
                .when(failed_count > 0, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(danger())
                            .whitespace_nowrap()
                            .child(i18n::tr_string(
                        format!("{failed_count} 项失败"),
                        format!("{failed_count} failed"),
                    )),
                    )
                })
                .when(missing_count > 0, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(warning())
                            .whitespace_nowrap()
                            .child(i18n::tr_string(
                        format!("{missing_count} 项不可用"),
                        format!("{missing_count} unavailable"),
                    )),
                    )
                })
                .when(view.deleting, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(warning())
                            .whitespace_nowrap()
                            .child(format!(
                                "{} {}/{}…",
                                if view.delete_retry_mode {
                                    "正在重试"
                                } else {
                                    "正在删除"
                                },
                                view.delete_done,
                                view.delete_total
                            )),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .flex_none()
                .child(div().text_xs().text_color(accent()).child(i18n::tr("展开", "Expand")))
                .child(div().text_xs().text_color(accent()).child("▲")),
        )
        .into_any_element()
}
