use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, MouseButton, MouseDownEvent,
    Rgba, Stateful, div, px, relative,
};

use crate::analysis::duplicates::{DuplicateFile, DuplicateGroup};
use crate::analysis::large_files::{LargeFileEntry, LargeSort};
use crate::app::{AppView, DuplicateState};
use crate::i18n;
use crate::ui::{
    accent, bg_chart, bg_hover, bg_panel, bg_panel_alt, border, button_base, danger, danger_button,
    text_muted, text_primary, text_secondary, toggle_button,
};
use crate::util::format::{format_bytes, format_count, format_time};

const MIN_SIZES_LARGE: [(u64, &str); 5] = [
    (0, "全部"),
    (1024 * 1024, "1 MB"),
    (10 * 1024 * 1024, "10 MB"),
    (100 * 1024 * 1024, "100 MB"),
    (1024 * 1024 * 1024, "1 GB"),
];

const MIN_SIZES_DUPLICATE: [(u64, &str); 4] = [
    (1024, "1 KB"),
    (1024 * 1024, "1 MB"),
    (10 * 1024 * 1024, "10 MB"),
    (100 * 1024 * 1024, "100 MB"),
];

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

fn click_count(event: &ClickEvent) -> usize {
    match event {
        ClickEvent::Mouse(event) => event.down.click_count,
        _ => 1,
    }
}

fn search_box(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let focused = view.analysis_search_focus;
    let has_query = !view.analysis_query.is_empty();
    let text = if has_query {
        if focused {
            format!("{}|", view.analysis_query)
        } else {
            view.analysis_query.clone()
        }
    } else if focused {
        "|".to_string()
    } else {
        i18n::tr("搜索文件名或路径", "Search name or path").to_string()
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
                .id("analysis-search")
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
                .on_click(cx.listener(|view, _, _, cx| view.set_analysis_search_focus(true, cx)))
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
                action_link("analysis-search-clear", i18n::tr("清除", "Clear"), text_secondary())
                    .on_click(cx.listener(|view, _, _, cx| view.clear_analysis_query(cx))),
            )
        })
        .into_any_element()
}

fn view_header(
    title: &'static str,
    summary: String,
    search: AnyElement,
    controls: AnyElement,
    action: Option<AnyElement>,
) -> AnyElement {
    let mut title_row = div().flex().flex_row().items_center().gap_2().child(
        div()
            .text_lg()
            .font_weight(FontWeight::BOLD)
            .text_color(text_primary())
            .child(title),
    );
    if let Some(action) = action {
        title_row = title_row.child(action);
    }
    div()
        .flex()
        .flex_col()
        .gap_2()
        .px_4()
        .py_3()
        .flex_none()
        .bg(bg_panel())
        .border_b_1()
        .border_color(border())
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .child(title_row)
                        .child(
                            div()
                                .text_xs()
                                .text_color(text_secondary())
                                .whitespace_nowrap()
                                .truncate()
                                .child(summary),
                        ),
                )
                .child(search),
        )
        .child(controls)
        .into_any_element()
}

fn placeholder(message: &'static str) -> AnyElement {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .child(div().text_sm().text_color(text_secondary()).child(message))
        .into_any_element()
}

pub fn render_large_files(
    view: &AppView,
    cx: &mut Context<AppView>,
    _width: f32,
    _height: f32,
) -> AnyElement {
    let Some(tree) = view.tree.as_ref() else {
        return placeholder(i18n::tr(
            "选择一个磁盘或文件夹开始分析",
            "Select a drive or folder to analyze",
        ));
    };
    let scope = if view.large_files_scope_whole {
        tree.root
    } else {
        view.focus
    };
    let min_size = view.large_files_min_size;
    let query = view.analysis_query.trim().to_lowercase();

    let cache = view.large_files_cache.borrow();
    let result = cache.as_ref().filter(|result| {
        result.revision == view.tree_revision
            && result.scope == scope
            && result.min_size == min_size
    });

    let mut files: Vec<&LargeFileEntry> = Vec::new();
    let summary = if let Some(result) = result {
        files.extend(result.files.iter().filter(|entry| {
            query.is_empty()
                || entry.name.to_lowercase().contains(&query)
                || entry.path.to_string_lossy().to_lowercase().contains(&query)
        }));
        match view.large_files_sort {
            LargeSort::Size => files.sort_by_key(|a| std::cmp::Reverse(a.size)),
            LargeSort::Modified => {
                files.sort_by_key(|a| std::cmp::Reverse(a.modified.unwrap_or(0)))
            }
            LargeSort::Name => files.sort_by(|a, b| {
                a.name
                    .to_lowercase()
                    .cmp(&b.name.to_lowercase())
                    .then_with(|| a.path.cmp(&b.path))
            }),
        }
        i18n::tr_string(
            format!(
                "共 {} 个符合条件的文件 · 当前显示 {} 个",
                format_count(result.total_files),
                format_count(files.len() as u64)
            ),
            format!(
                "{} matching files · showing {}",
                format_count(result.total_files),
                format_count(files.len() as u64)
            ),
        )
    } else {
        i18n::tr("正在统计大文件…", "Scanning for large files…").to_string()
    };

    let scope_chips = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(div().text_xs().text_color(text_muted()).child(i18n::tr("范围", "Scope")))
        .child(
            toggle_button(
                "large-scope-current",
                i18n::tr("当前目录", "Current Folder"),
                !view.large_files_scope_whole,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_large_files_scope_whole(false, cx))),
        )
        .child(
            toggle_button(
                "large-scope-all",
                i18n::tr("整个扫描", "Whole Scan"),
                view.large_files_scope_whole,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_large_files_scope_whole(true, cx))),
        );

    let min_chips = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(div().text_xs().text_color(text_muted()).child(i18n::tr("最小大小", "Min Size")))
        .children(MIN_SIZES_LARGE.iter().map(|&(size, label)| {
            let label = if size == 0 {
                i18n::tr("全部", "All")
            } else {
                label
            };
            toggle_button(
                ("large-min", size as usize),
                label,
                view.large_files_min_size == size,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.set_large_files_min_size(size, cx)))
        }));

    let sort_chips = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(div().text_xs().text_color(text_muted()).child(i18n::tr("排序", "Sort")))
        .children(
            [
                (LargeSort::Size, i18n::tr("按大小", "By Size")),
                (LargeSort::Modified, i18n::tr("按时间", "By Time")),
                (LargeSort::Name, i18n::tr("按名称", "By Name")),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (sort, label))| {
                toggle_button(("large-sort", index), label, view.large_files_sort == sort).on_click(
                    cx.listener(move |view, _, _, cx| view.set_large_files_sort(sort, cx)),
                )
            }),
        );

    let controls = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .flex_wrap()
        .child(scope_chips)
        .child(min_chips)
        .child(sort_chips)
        .into_any_element();

    let header = view_header(
        i18n::tr("大文件", "Large Files"),
        summary,
        search_box(view, cx),
        controls,
        None,
    );

    let body = if result.is_none() {
        placeholder(i18n::tr("正在统计大文件…", "Scanning for large files…"))
    } else if files.is_empty() {
        placeholder(i18n::tr(
            "没有符合条件的大文件",
            "No matching large files",
        ))
    } else {
        let mut list = div()
            .id("large-files-list")
            .flex()
            .flex_col()
            .gap_1()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .py_2();
        for entry in files {
            let node_id = entry.node_id;
            let marked = view.marked_nodes.contains(&node_id);
            let selected = view.selected == Some(node_id);
            let path = entry.path.display().to_string();
            let modified = entry
                .modified
                .map(format_time)
                .unwrap_or_else(|| "—".to_string());
            let row = div()
                .id(("large-file-row", node_id))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_md()
                .when(selected, |el| el.bg(accent().opacity(0.16)))
                .when(marked, |el| el.bg(danger().opacity(0.12)))
                .hover(|s| s.bg(bg_hover()))
                .child(
                    div()
                        .id(("large-file-main", node_id))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .on_click(cx.listener(move |view, event: &ClickEvent, _window, cx| {
                            view.analysis_click_node(node_id, click_count(event), cx);
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |view, event: &MouseDownEvent, _window, cx| {
                                view.open_context_menu_for_node(
                                    node_id,
                                    f32::from(event.position.x),
                                    f32::from(event.position.y),
                                    cx,
                                );
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .flex_1()
                                .min_w_0()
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
                                                .child(entry.name.clone()),
                                        )
                                        .when(marked, |el| {
                                            el.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(danger())
                                                    .flex_none()
                                                    .child(i18n::tr("已标记", "Marked")),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(text_muted())
                                        .whitespace_nowrap()
                                        .truncate()
                                        .child(path),
                                ),
                        )
                        .child(
                            div()
                                .w(px(96.0))
                                .flex()
                                .justify_end()
                                .text_sm()
                                .text_color(text_secondary())
                                .whitespace_nowrap()
                                .child(format_bytes(entry.size)),
                        )
                        .child(
                            div()
                                .w(px(140.0))
                                .flex()
                                .justify_end()
                                .text_xs()
                                .text_color(text_muted())
                                .whitespace_nowrap()
                                .child(modified),
                        ),
                )
                .child(
                    action_link(
                        ("large-chart-btn", node_id),
                        i18n::tr("图中查看", "Show in Chart"),
                        accent(),
                    )
                    .on_click(
                        cx.listener(move |view, _, _, cx| view.show_node_in_chart(node_id, cx)),
                    ),
                );
            list = list.child(row);
        }
        list.into_any_element()
    };

    div()
        .id("large-files-view")
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .bg(bg_chart())
        .child(header)
        .child(body)
        .into_any_element()
}

fn duplicate_file_row(
    view: &AppView,
    file: &DuplicateFile,
    cx: &mut Context<AppView>,
) -> Stateful<Div> {
    let node_id = file.node_id;
    let marked = view.marked_nodes.contains(&node_id);
    let selected = view.selected == Some(node_id);
    let modified = file
        .modified
        .map(format_time)
        .unwrap_or_else(|| "—".to_string());
    let mark_label = if marked {
        i18n::tr("取消标记", "Unmark")
    } else {
        i18n::tr("标记", "Mark")
    };
    let mark_color = if marked { text_secondary() } else { danger() };
    let path = file.path.display().to_string();
    div()
        .id(("dup-file-row", node_id))
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .rounded_md()
        .when(selected, |el| el.bg(accent().opacity(0.16)))
        .when(marked, |el| el.bg(danger().opacity(0.12)))
        .hover(|s| s.bg(bg_hover()))
        .child(
            div()
                .id(("dup-file-main", node_id))
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .cursor_pointer()
                .on_click(cx.listener(move |view, event: &ClickEvent, _window, cx| {
                    view.analysis_click_node(node_id, click_count(event), cx);
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |view, event: &MouseDownEvent, _window, cx| {
                        view.open_context_menu_for_node(
                            node_id,
                            f32::from(event.position.x),
                            f32::from(event.position.y),
                            cx,
                        );
                    }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_1()
                        .min_w_0()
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
                                        .child(file.name.clone()),
                                )
                                .when(marked, |el| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .text_color(danger())
                                            .flex_none()
                                            .child(i18n::tr("已标记", "Marked")),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(text_muted())
                                .whitespace_nowrap()
                                .truncate()
                                .child(path),
                        ),
                )
                .child(
                    div()
                        .w(px(90.0))
                        .flex()
                        .justify_end()
                        .text_xs()
                        .text_color(text_secondary())
                        .whitespace_nowrap()
                        .child(format_bytes(file.size)),
                )
                .child(
                    div()
                        .w(px(140.0))
                        .flex()
                        .justify_end()
                        .text_xs()
                        .text_color(text_muted())
                        .whitespace_nowrap()
                        .child(modified),
                ),
        )
        .child(
            action_link(
                ("dup-in-chart", node_id),
                i18n::tr("图中查看", "Show in Chart"),
                accent(),
            )
            .on_click(cx.listener(move |view, _, _, cx| view.show_node_in_chart(node_id, cx))),
        )
        .child(
            action_link(
                ("dup-reveal", node_id),
                i18n::tr("打开位置", "Show in Explorer"),
                text_secondary(),
            )
            .on_click(cx.listener(move |view, _, _, cx| view.reveal_node(node_id, cx))),
        )
        .child(
            action_link(("dup-mark", node_id), mark_label, mark_color)
                .on_click(cx.listener(move |view, _, _, cx| view.toggle_mark_node(node_id, cx))),
        )
}

fn duplicate_group_card(
    view: &AppView,
    group_index: usize,
    group: &DuplicateGroup,
    expanded: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let header = div()
        .id(("dup-group-header", group_index))
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_md()
        .bg(bg_panel())
        .border_1()
        .border_color(border())
        .cursor_pointer()
        .hover(|s| s.bg(bg_hover()))
        .on_click(cx.listener(move |view, _, _, cx| view.toggle_duplicate_group(group_index, cx)))
        .child(
            div()
                .text_sm()
                .text_color(text_secondary())
                .flex_none()
                .child(if expanded { "▾" } else { "▸" }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_primary())
                        .child(i18n::tr_string(
                            format!(
                                "{} × {} 份",
                                format_bytes(group.size),
                                group.files.len()
                            ),
                            format!(
                                "{} × {} copies",
                                format_bytes(group.size),
                                group.files.len()
                            ),
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(danger())
                        .child(i18n::tr_string(
                            format!("可释放 {}", format_bytes(group.reclaimable)),
                            format!("{} reclaimable", format_bytes(group.reclaimable)),
                        )),
                ),
        );

    let mut card = div()
        .flex()
        .flex_col()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(border())
        .bg(bg_panel())
        .child(header);
    if expanded {
        let actions =
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_3()
                .child(
                    action_link(
                        ("dup-keep-earliest", group_index),
                        i18n::tr(
                            "保留最早修改的一份",
                            "Keep the Oldest Modified Copy",
                        ),
                        accent(),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.duplicate_keep_earliest(group_index, cx)
                    })),
                )
                .child(
                    action_link(
                        ("dup-keep-shortest", group_index),
                        i18n::tr("保留路径最短的一份", "Keep the Shortest Path Copy"),
                        accent(),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.duplicate_keep_shortest(group_index, cx)
                    })),
                );
        let mut files = div().flex().flex_col().gap_1().px_2().pb_2();
        for file in &group.files {
            files = files.child(duplicate_file_row(view, file, cx));
        }
        card = card.child(actions).child(files);
    }
    card.into_any_element()
}

pub fn render_duplicates(
    view: &AppView,
    cx: &mut Context<AppView>,
    _width: f32,
    _height: f32,
) -> AnyElement {
    let Some(tree) = view.tree.as_ref() else {
        return placeholder(i18n::tr(
            "选择一个磁盘或文件夹开始分析",
            "Select a drive or folder to analyze",
        ));
    };
    let scope = if view.duplicate_scope_whole {
        tree.root
    } else {
        view.focus
    };
    let min_size = view.duplicate_min_size;
    let query = view.analysis_query.trim().to_lowercase();
    let running = matches!(view.duplicate_state, DuplicateState::Running { .. });

    let summary = match &view.duplicate_state {
        DuplicateState::Running { phase, .. } => i18n::tr_string(
            format!("正在检测：{}", phase.label()),
            format!("Scanning: {}", phase.label()),
        ),
        DuplicateState::Ready {
            revision,
            scope: ready_scope,
            min_size: ready_min,
            groups,
            skipped,
            elapsed,
            ..
        } if *revision == view.tree_revision && *ready_scope == scope && *ready_min == min_size => {
            let reclaimable: u64 = groups.iter().map(|group| group.reclaimable).sum();
            i18n::tr_string(
                format!(
                    "{} 组重复 · 可释放 {} · 跳过 {} 个文件 · 用时 {:.2}s",
                    format_count(groups.len() as u64),
                    format_bytes(reclaimable),
                    format_count(*skipped),
                    elapsed.as_secs_f64()
                ),
                format!(
                    "{} duplicate groups · {} reclaimable · {} files skipped · {:.2}s",
                    format_count(groups.len() as u64),
                    format_bytes(reclaimable),
                    format_count(*skipped),
                    elapsed.as_secs_f64()
                ),
            )
        }
        DuplicateState::Ready { .. } => i18n::tr(
            "扫描结果已变化，请重新检测",
            "Scan results changed; please rescan",
        )
        .to_string(),
        DuplicateState::Failed(message) => i18n::tr_string(
            format!("检测失败：{message}"),
            format!("Detection failed: {message}"),
        ),
        DuplicateState::Cancelled => i18n::tr("检测已取消", "Detection cancelled").to_string(),
        DuplicateState::Idle => {
            i18n::tr("查找内容相同的重复文件", "Find duplicate files with identical content")
                .to_string()
        }
    };

    let action = if running {
        danger_button("dup-cancel", i18n::tr("取消检测", "Cancel Scan"), true)
            .on_click(cx.listener(|view, _, _, cx| view.cancel_duplicate_scan(cx)))
            .into_any_element()
    } else {
        button_base(
            "dup-start",
            i18n::tr("重新检测", "Rescan"),
            !view.deleting && view.tree.is_some(),
        )
        .when(!view.deleting && view.tree.is_some(), |el| {
            el.on_click(cx.listener(|view, _, _, cx| view.start_duplicate_scan(cx)))
        })
        .into_any_element()
    };

    let scope_chips = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(div().text_xs().text_color(text_muted()).child(i18n::tr("范围", "Scope")))
        .child(
            toggle_button(
                "dup-scope-current",
                i18n::tr("当前目录", "Current Folder"),
                !view.duplicate_scope_whole,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_duplicate_scope_whole(false, cx))),
        )
        .child(
            toggle_button(
                "dup-scope-all",
                i18n::tr("整个扫描", "Whole Scan"),
                view.duplicate_scope_whole,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_duplicate_scope_whole(true, cx))),
        );

    let min_chips = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(div().text_xs().text_color(text_muted()).child(i18n::tr("最小大小", "Min Size")))
        .children(MIN_SIZES_DUPLICATE.iter().map(|&(size, label)| {
            toggle_button(
                ("dup-min", size as usize),
                label,
                view.duplicate_min_size == size,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.set_duplicate_min_size(size, cx)))
        }));

    let controls = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .flex_wrap()
        .child(scope_chips)
        .child(min_chips)
        .into_any_element();

    let header = view_header(
        i18n::tr("重复文件", "Duplicate Files"),
        summary,
        search_box(view, cx),
        controls,
        Some(action),
    );

    let body = match &view.duplicate_state {
        DuplicateState::Idle => placeholder(i18n::tr(
            "点击「重新检测」查找重复文件",
            "Click \"Rescan\" to find duplicate files",
        )),
        DuplicateState::Failed(message) => div()
            .flex()
            .flex_1()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .text_color(danger())
                    .child(i18n::tr_string(
                        format!("检测失败：{message}"),
                        format!("Detection failed: {message}"),
                    )),
            )
            .into_any_element(),
        DuplicateState::Cancelled => placeholder(i18n::tr(
            "检测已取消，可以重新检测",
            "Detection cancelled; you can rescan",
        )),
        DuplicateState::Running {
            phase,
            files_done,
            files_total,
            bytes_hashed,
            current,
            started,
        } => {
            let fraction = if *files_total > 0 {
                (*files_done as f64 / *files_total as f64) as f32
            } else {
                0.0
            };
            let current_path = if current.is_empty() {
                i18n::tr("准备中…", "Preparing…").to_string()
            } else {
                current.clone()
            };
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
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
                                .child(i18n::tr_string(
                                    format!("正在检测重复文件：{}", phase.label()),
                                    format!("Finding duplicate files: {}", phase.label()),
                                )),
                        )
                        .child(div().text_sm().text_color(text_secondary()).child(
                            i18n::tr_string(
                                format!(
                                    "已处理 {} / {} 个文件 · 已哈希 {} · {:.1}s",
                                    format_count(*files_done),
                                    format_count(*files_total),
                                    format_bytes(*bytes_hashed),
                                    started.elapsed().as_secs_f32()
                                ),
                                format!(
                                    "{} / {} files processed · {} hashed · {:.1}s",
                                    format_count(*files_done),
                                    format_count(*files_total),
                                    format_bytes(*bytes_hashed),
                                    started.elapsed().as_secs_f32()
                                ),
                            ),
                        ))
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded_full()
                                .bg(bg_panel_alt())
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(fraction.clamp(0.0, 1.0)))
                                        .rounded_full()
                                        .bg(accent()),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(text_muted())
                                .whitespace_nowrap()
                                .truncate()
                                .child(current_path),
                        ),
                )
                .into_any_element()
        }
        DuplicateState::Ready {
            revision,
            scope: ready_scope,
            min_size: ready_min,
            groups,
            ..
        } => {
            if *revision != view.tree_revision || *ready_scope != scope || *ready_min != min_size {
                placeholder(i18n::tr(
                    "扫描结果已变化，请点击「重新检测」",
                    "Scan results changed; click \"Rescan\"",
                ))
                .into_any_element()
            } else {
                let visible: Vec<(usize, &DuplicateGroup)> = groups
                    .iter()
                    .enumerate()
                    .filter(|(_, group)| {
                        query.is_empty()
                            || group.files.iter().any(|file| {
                                file.name.to_lowercase().contains(&query)
                                    || file.path.to_string_lossy().to_lowercase().contains(&query)
                            })
                    })
                    .collect();
                if visible.is_empty() {
                    placeholder(i18n::tr("未发现重复文件", "No duplicate files found"))
                        .into_any_element()
                } else {
                    let mut list = div()
                        .id("duplicates-list")
                        .flex()
                        .flex_col()
                        .gap_2()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px_3()
                        .py_2();
                    for (group_index, group) in visible {
                        let expanded = view.duplicate_expanded.contains(&group_index);
                        list = list.child(duplicate_group_card(
                            view,
                            group_index,
                            group,
                            expanded,
                            cx,
                        ));
                    }
                    list.into_any_element()
                }
            }
        }
    };

    div()
        .id("duplicates-view")
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .bg(bg_chart())
        .child(header)
        .child(body)
        .into_any_element()
}
