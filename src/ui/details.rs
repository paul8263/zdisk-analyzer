use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, IntoElement, div, px, relative};

use crate::app::AppView;
use crate::scan::tree::NodeKind;
use crate::ui::{
    DETAILS_W, bg_hover, bg_panel, bg_panel_alt, border, button_base, danger, danger_button,
    text_muted, text_primary, text_secondary, warning,
};
use crate::util::format::{format_bytes, format_count, format_percent, format_time};

fn stat_row(label: &'static str, value: String) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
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
                .truncate()
                .child(value),
        )
}

pub fn render_details(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let (Some(tree), Some(node_id)) = (view.tree.as_ref(), view.selected) else {
        return div().into_any_element();
    };
    let Some(node) = tree.nodes.get(node_id as usize) else {
        return div().into_any_element();
    };
    let root = tree.root_node();
    let focus = tree.node(view.focus);
    let path = tree.path_of(node_id);
    let marked_here = view.marked_nodes.contains(&node_id);
    let marked_parent = view.marked_parent(node_id);

    let kind_label = match &node.kind {
        NodeKind::Dir => "文件夹".to_string(),
        NodeKind::File { ext: Some(ext) } => format!("文件 · .{ext}"),
        NodeKind::File { ext: None } => "文件".to_string(),
    };

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_none()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text_muted())
                .child("详情"),
        )
        .child(
            div()
                .id("close-details")
                .text_sm()
                .text_color(text_secondary())
                .cursor_pointer()
                .hover(|s| s.text_color(text_primary()))
                .on_click(cx.listener(|view, _, _, cx| view.clear_selection(cx)))
                .child("×"),
        );

    let mut body = div()
        .id("details-scroll")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap_3()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_none()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_primary())
                        .line_clamp(2)
                        .child(node.name.to_string()),
                )
                .child(div().text_xs().text_color(text_muted()).child(kind_label))
                .when(marked_here, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(danger())
                            .child("已标记待删除"),
                    )
                })
                .when(!marked_here && marked_parent.is_some(), |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(warning())
                            .child("已包含在待删除目录中"),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_none()
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(text_primary())
                        .child(format_bytes(node.size)),
                )
                .child(div().text_xs().text_color(text_secondary()).child(format!(
                    "占当前视图 {} · 占总扫描量 {}",
                    format_percent(node.size, focus.size.max(1)),
                    format_percent(node.size, root.size.max(1)),
                ))),
        )
        .child(div().h(px(1.0)).w_full().bg(border()).flex_none());

    let mut stats = div().flex().flex_col().gap_2().flex_none();
    if node.is_dir() {
        stats = stats
            .child(stat_row("包含文件", format_count(node.file_count as u64)))
            .child(stat_row(
                "包含文件夹",
                format_count(node.dir_count.saturating_sub(1) as u64),
            ));
    } else if let Some(modified) = node.modified {
        stats = stats.child(stat_row("修改时间", format_time(modified)));
    }
    if node.error_count > 0 {
        stats = stats.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(warning())
                        .child("无法读取的项目"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(warning())
                        .child(format_count(node.error_count as u64)),
                ),
        );
    }
    body = body.child(stats);

    if node.is_dir() && !node.children.is_empty() {
        body = body
            .child(div().h(px(1.0)).w_full().bg(border()).flex_none())
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text_muted())
                    .flex_none()
                    .child("主要子项"),
            );
        let mut list = div().flex().flex_col().gap_2().flex_none();
        for &child_id in node.children.iter().take(10) {
            let child = tree.node(child_id);
            let fraction = if node.size > 0 {
                (child.size as f64 / node.size as f64) as f32
            } else {
                0.0
            };
            let item = div()
                .id(("detail-child", child_id))
                .flex()
                .flex_col()
                .gap_1()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(move |view, _, _, cx| view.click_node(child_id, 1, cx)))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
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
                )
                .child(
                    div()
                        .w_full()
                        .h(px(3.0))
                        .rounded_full()
                        .bg(bg_panel_alt())
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(fraction.clamp(0.0, 1.0)))
                                .rounded_full()
                                .bg(text_muted()),
                        ),
                );
            list = list.child(item);
        }
        body = body.child(list);
    }

    let is_root = node_id == tree.root;
    let can_mark = !is_root && !view.deleting;
    let mark_button = if marked_here {
        button_base("mark-selected", "取消标记", !view.deleting).when(!view.deleting, |el| {
            el.on_click(cx.listener(move |view, _, _, cx| view.toggle_mark_node(node_id, cx)))
        })
    } else if let Some(ancestor) = marked_parent {
        button_base("mark-selected", "取消标记父目录", !view.deleting).when(!view.deleting, |el| {
            el.on_click(cx.listener(move |view, _, _, cx| view.unmark_node(ancestor, cx)))
        })
    } else {
        danger_button("mark-selected", "标记待删除", can_mark).when(can_mark, |el| {
            el.on_click(cx.listener(move |view, _, _, cx| view.toggle_mark_node(node_id, cx)))
        })
    };

    let mut footer = div().flex().flex_col().gap_3().flex_none();
    if view.deleting {
        footer = footer.child(
            div()
                .text_xs()
                .text_color(warning())
                .child("正在批量删除待删除项…"),
        );
    }

    div()
        .w(px(DETAILS_W))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .bg(bg_panel())
        .border_l_1()
        .border_color(border())
        .px_4()
        .py_4()
        .gap_3()
        .child(header)
        .child(body)
        .child(footer)
        .child(div().h(px(1.0)).w_full().bg(border()).flex_none())
        .child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(
                    button_base("reveal-selected", "打开所在位置", !view.deleting)
                        .flex_1()
                        .on_click(cx.listener(|view, _, _, cx| view.reveal_selected(cx))),
                )
                .child(mark_button.flex_1()),
        )
        .child(
            div()
                .text_xs()
                .text_color(text_muted())
                .whitespace_nowrap()
                .truncate()
                .child(path.display().to_string()),
        )
        .into_any_element()
}
