use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, Image, ImageFormat, ImageSource, IntoElement,
    MouseButton, MouseDownEvent, Rgba, Stateful, Window, div, img, px,
};

use crate::app::{AppView, ChartContextMenu};
use crate::i18n::{self, LanguagePref};
use crate::ui::{
    STATUS_H, TITLEBAR_H, TOOLBAR_H, accent, bg_hover, bg_panel, bg_panel_alt, border, button_base,
    danger, danger_button, overlay, text_muted, text_primary, text_secondary,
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
                .child(i18n::tr_string(
                    format!("… 还有 {} 项", count - 5),
                    format!("… and {} more", count - 5),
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
                        .child(i18n::tr(
                            "全部删除到回收站？",
                            "Move all items to the Recycle Bin?",
                        )),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(text_secondary())
                        .child(i18n::tr_string(
                            format!("共 {count} 项 · {}", format_bytes(total)),
                            format!("{count} items · {}", format_bytes(total)),
                        )),
                )
                .child(preview)
                .child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .child(i18n::tr(
                            "这些项目将被移入回收站。清空回收站后，磁盘空间才会真正释放。",
                            "These items will be moved to the Recycle Bin. Space is freed only after emptying the Recycle Bin.",
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(
                            button_base("dialog-cancel", i18n::tr("取消", "Cancel"), !deleting).when(
                                !deleting,
                                |el| {
                                    el.on_click(
                                        cx.listener(|view, _, _, cx| view.cancel_delete(cx)),
                                    )
                                },
                            ),
                        )
                        .child(
                            danger_button(
                                "dialog-confirm",
                                if deleting {
                                    i18n::tr("正在删除…", "Deleting…")
                                } else {
                                    i18n::tr("全部删除", "Delete All")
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

pub fn render_confirm_mark_children(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let Some(parent_id) = view.confirm_mark_children else {
        return div().into_any_element();
    };
    let Some(tree) = view.tree.as_ref() else {
        return div().into_any_element();
    };
    let Some(parent) = tree.nodes.get(parent_id as usize) else {
        return div().into_any_element();
    };
    let children: Vec<_> = parent
        .children
        .iter()
        .copied()
        .filter(|id| !view.marked_nodes.contains(id))
        .collect();
    let count = children.len();
    let total: u64 = children.iter().map(|&id| tree.node(id).size).sum();
    let mut preview = div()
        .flex()
        .flex_col()
        .gap_1()
        .max_h(px(160.0))
        .overflow_hidden();
    for &child_id in children.iter().take(5) {
        let child = tree.node(child_id);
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
                        .child(child.name.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(text_secondary())
                        .flex_none()
                        .whitespace_nowrap()
                        .child(format_bytes(child.size)),
                ),
        );
    }
    if count > 5 {
        preview = preview.child(
            div()
                .text_xs()
                .text_color(text_muted())
                .child(i18n::tr_string(
                    format!("… 还有 {} 项", count - 5),
                    format!("… and {} more", count - 5),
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
        .bg(overlay())
        .occlude()
        .child(
            div()
                .w(px(480.0))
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
                        .child(i18n::tr("标记目录下的子项？", "Mark all items in this folder?"))
                )
                .child(div().text_sm().text_color(text_secondary()).child(i18n::tr_string(
                    format!(
                        "将标记「{}」下的 {count} 个未标记子项 · 共 {}",
                        parent.name,
                        format_bytes(total)
                    ),
                    format!(
                        "Mark {count} unmarked items inside \"{}\" · {} total",
                        parent.name,
                        format_bytes(total)
                    ),
                )))
                .child(preview)
                .child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .child(i18n::tr(
                            "这些子项只会加入待删除列表，不会立即删除。",
                            "These items are only added to the deletion list and are not deleted immediately.",
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(
                            button_base(
                                "mark-children-cancel",
                                i18n::tr("取消", "Cancel"),
                                true,
                            )
                            .on_click(cx.listener(|view, _, _, cx| view.cancel_mark_children(cx))),
                        )
                        .child(
                            danger_button(
                                "mark-children-confirm",
                                i18n::tr("全部标记", "Mark All"),
                                true,
                            )
                            .on_click(
                                cx.listener(|view, _, _, cx| view.execute_mark_children(cx)),
                            ),
                        ),
                ),
        )
        .into_any_element()
}

pub fn render_toast(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let Some(toast) = &view.toast else {
        return div().into_any_element();
    };
    let bottom = STATUS_H + view.basket_visible_height() + 12.0;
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

fn app_icon() -> ImageSource {
    ImageSource::Image(Arc::new(Image {
        format: ImageFormat::Png,
        bytes: include_bytes!("../../assets/icon-128.png").to_vec(),
        id: 0x5a44_4953_4b00_0001,
    }))
}

fn info_row(label: &'static str, value: &'static str) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .text_xs()
                .text_color(text_muted())
                .flex_none()
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .text_color(text_secondary())
                .whitespace_nowrap()
                .child(value),
        )
}

pub fn render_about(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    if !view.show_about {
        return div().into_any_element();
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
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _event: &MouseDownEvent, _window, cx| view.close_about(cx)),
        )
        .child(
            div()
                .w(px(420.0))
                .p_5()
                .rounded_lg()
                .bg(bg_panel())
                .border_1()
                .border_color(border())
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _event: &MouseDownEvent, _window, cx| cx.stop_propagation()),
                )
                .child(img(app_icon()).size(px(72.0)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(text_primary())
                                .child("ZDisk Analyzer"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(text_secondary())
                                .child(i18n::tr("ZDisk 磁盘空间分析", "ZDisk Disk Space Analyzer")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(text_muted())
                                .child(i18n::tr_string(
                                    format!("版本 {}", env!("CARGO_PKG_VERSION")),
                                    format!("Version {}", env!("CARGO_PKG_VERSION")),
                                )),
                        ),
                )
                .child(div().w_full().h(px(1.0)).bg(border()))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(info_row(
                            i18n::tr("简介", "About"),
                            i18n::tr("磁盘空间分析工具", "Disk space analysis tool"),
                        ))
                        .child(info_row(i18n::tr("作者", "Author"), "Yao Zhang"))
                        .child(info_row(i18n::tr("邮箱", "Email"), "xzhangyao@126.com"))
                        .child(info_row(
                            i18n::tr("许可证", "License"),
                            "Apache License 2.0",
                        )),
                )
                .child(
                    div().w_full().flex().justify_end().child(
                        button_base("about-close", i18n::tr("关闭", "Close"), true)
                            .on_click(cx.listener(|view, _, _, cx| view.close_about(cx))),
                    ),
                ),
        )
        .into_any_element()
}

fn context_item(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    color: Rgba,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(30.0))
        .px_3()
        .rounded_md()
        .text_sm()
        .text_color(if enabled { color } else { text_muted() })
        .when(enabled, |el| {
            el.cursor_pointer().hover(|s| s.bg(bg_hover()))
        })
        .child(label)
}

pub fn render_context_menu(
    view: &AppView,
    menu: ChartContextMenu,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let Some(tree) = view.tree.as_ref() else {
        return div().into_any_element();
    };
    let Some(node) = tree.nodes.get(menu.node_id as usize) else {
        return div().into_any_element();
    };
    let node_id = menu.node_id;
    let is_dir = node.is_dir();
    let is_root = node_id == tree.root;
    let marked_here = view.marked_nodes.contains(&node_id);
    let marked_parent = view.marked_parent(node_id);
    let (mark_label, can_mark) = if marked_here {
        (i18n::tr("取消标记待删除", "Unmark deletion"), !view.deleting)
    } else if marked_parent.is_some() {
        (
            i18n::tr("取消标记父目录", "Unmark parent folder"),
            !view.deleting,
        )
    } else {
        (
            i18n::tr("标记待删除", "Mark for deletion"),
            !view.deleting && !is_root,
        )
    };
    let can_reveal = !view.deleting;
    let can_rescan = is_dir && !view.deleting && !view.is_scanning();

    let mut items = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            context_item("ctx-mark", mark_label, danger(), can_mark).when(can_mark, |el| {
                el.on_click(cx.listener(move |view, _, _, cx| view.context_mark_node(node_id, cx)))
            }),
        )
        .child(
            context_item(
                "ctx-reveal",
                i18n::tr("打开所在位置", "Show in Explorer"),
                text_primary(),
                can_reveal,
            )
            .when(can_reveal, |el| {
                el.on_click(cx.listener(move |view, _, _, cx| view.reveal_node(node_id, cx)))
            }),
        )
        .child(
            context_item(
                "ctx-copy",
                i18n::tr("复制路径", "Copy Path"),
                text_primary(),
                true,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.context_copy_node_path(node_id, cx))),
        )
        .child(
            context_item(
                "ctx-in-chart",
                i18n::tr("在图中查看", "Show in Chart"),
                text_primary(),
                !view.deleting,
            )
            .when(!view.deleting, |el| {
                el.on_click(
                    cx.listener(move |view, _, _, cx| view.show_node_in_chart(node_id, cx)),
                )
            }),
        );
    if is_dir {
        let all_children_marked = !node.children.is_empty()
            && node
                .children
                .iter()
                .all(|id| view.marked_nodes.contains(id));
        let can_mark_children = !node.children.is_empty()
            && !marked_here
            && marked_parent.is_none()
            && !all_children_marked
            && !view.deleting;
        let mark_children_label = if marked_here || marked_parent.is_some() {
            i18n::tr("已包含在待删除中", "Already in deletion list")
        } else if all_children_marked {
            i18n::tr("子项已全部标记", "All children marked")
        } else {
            i18n::tr("标记全部子项", "Mark All Children")
        };
        items =
            items
                .child(div().h(px(1.0)).w_full().bg(border()).my_1())
                .child(
                    context_item(
                        "ctx-rescan",
                        i18n::tr("以该目录为根重新分析", "Rescan from This Folder"),
                        text_primary(),
                        can_rescan,
                    )
                    .when(can_rescan, |el| {
                        el.on_click(cx.listener(move |view, _, _, cx| {
                            view.context_rescan_directory(node_id, cx)
                        }))
                    }),
                )
                .child(
                    context_item(
                        "ctx-mark-children",
                        mark_children_label,
                        danger(),
                        can_mark_children,
                    )
                    .when(can_mark_children, |el| {
                        el.on_click(cx.listener(move |view, _, _, cx| {
                            view.context_mark_children(node_id, cx)
                        }))
                    }),
                );
    }

    let viewport = window.viewport_size();
    let menu_w = 220.0;
    let item_count = if is_dir { 6.0 } else { 4.0 };
    let menu_h = item_count * 30.0 + 20.0 + if is_dir { 8.0 } else { 0.0 };
    let left = menu
        .x
        .min(f32::from(viewport.width) - menu_w - 8.0)
        .max(8.0);
    let top = menu
        .y
        .min(f32::from(viewport.height) - menu_h - 8.0)
        .max(8.0);

    div()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w_full()
        .h_full()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _, _, cx| view.close_context_menu(cx)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|view, _, _, cx| view.close_context_menu(cx)),
        )
        .child(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(menu_w))
                .p_1()
                .rounded_md()
                .bg(bg_panel())
                .border_1()
                .border_color(border())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                )
                .child(items),
        )
        .into_any_element()
}

pub fn render_more_menu(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let options = [
        (LanguagePref::ZhHans, "简体中文"),
        (LanguagePref::En, "English"),
        (LanguagePref::System, i18n::tr("跟随系统", "Follow System")),
    ];
    let mut menu = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .px_3()
                .pt_1()
                .text_xs()
                .text_color(text_muted())
                .child(i18n::tr("语言", "Language")),
        );
    for (index, (pref, label)) in options.into_iter().enumerate() {
        let selected = view.language_pref == pref;
        let text = if selected {
            format!("✓ {label}")
        } else {
            format!("   {label}")
        };
        menu = menu.child(
            div()
                .id(("language-option", index))
                .flex()
                .items_center()
                .h(px(30.0))
                .px_3()
                .rounded_md()
                .text_sm()
                .text_color(if selected {
                    accent()
                } else {
                    text_primary()
                })
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(move |view, _, _, cx| view.set_language_pref(pref, cx)))
                .child(text),
        );
    }
    menu = menu
        .child(div().h(px(1.0)).w_full().bg(border()).my_1())
        .child(
            div()
                .id("more-about")
                .flex()
                .items_center()
                .h(px(30.0))
                .px_3()
                .rounded_md()
                .text_sm()
                .text_color(text_primary())
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(|view, _, _, cx| {
                    view.set_more_menu_open(false, cx);
                    view.open_about(cx);
                }))
                .child(i18n::tr("关于", "About")),
        );

    div()
        .id("more-menu-overlay")
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .w_full()
        .h_full()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _, _, cx| view.set_more_menu_open(false, cx)),
        )
        .child(
            div()
                .absolute()
                .top(px(TITLEBAR_H + TOOLBAR_H - 4.0))
                .right(px(12.0))
                .w(px(190.0))
                .p_1()
                .rounded_md()
                .bg(bg_panel())
                .border_1()
                .border_color(border())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
                )
                .child(menu),
        )
        .into_any_element()
}
