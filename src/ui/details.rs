use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, IntoElement, Rgba, div, px, relative};

use crate::app::{AppView, DetailChildSort};
use crate::scan::tree::{FileAttributes, NodeId, NodeKind, Tree};
use crate::ui::{
    DETAILS_W, accent, accent_hover, bg_hover, bg_panel, bg_panel_alt, border, button_base, danger,
    danger_button, text_muted, text_primary, text_secondary, warning,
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

fn attribute_badges(attributes: FileAttributes) -> Vec<(&'static str, Rgba)> {
    let mut badges = Vec::new();
    if attributes.readonly {
        badges.push(("只读", text_secondary()));
    }
    if attributes.hidden {
        badges.push(("隐藏", warning()));
    }
    if attributes.system {
        badges.push(("系统", danger()));
    }
    if attributes.archive {
        badges.push(("归档", text_muted()));
    }
    if attributes.compressed {
        badges.push(("压缩", accent()));
    }
    if attributes.sparse {
        badges.push(("稀疏", accent_hover()));
    }
    if attributes.encrypted {
        badges.push(("加密", crate::ui::success()));
    }
    if attributes.offline {
        badges.push(("脱机", text_secondary()));
    }
    if attributes.temporary {
        badges.push(("临时", warning()));
    }
    if attributes.reparse_point {
        badges.push(("重解析点", text_secondary()));
    }
    badges
}

fn attributes_row(attributes: FileAttributes) -> impl IntoElement {
    let empty = attributes.is_empty();
    let badges = attribute_badges(attributes);
    div()
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(text_muted())
                .flex_none()
                .child("属性"),
        )
        .when(empty, |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(text_secondary())
                    .flex_none()
                    .child("普通"),
            )
        })
        .when(!empty, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_end()
                    .gap_1()
                    .max_w(px(190.0))
                    .children(badges.into_iter().map(|(label, color)| {
                        div()
                            .px_1()
                            .rounded_sm()
                            .bg(color.opacity(0.18))
                            .text_xs()
                            .text_color(color)
                            .child(label)
                    })),
            )
        })
}

fn rank_in_parent(tree: &Tree, parent_id: NodeId, node_id: NodeId) -> usize {
    tree.node(parent_id)
        .children
        .iter()
        .position(|&id| id == node_id)
        .map_or(1, |index| index + 1)
}

#[derive(Clone, Default)]
pub struct DirectoryInsights {
    /// (extension label, total bytes, file count), largest first.
    extensions: Vec<(String, u64, u32)>,
    /// Largest files inside the directory subtree, largest first.
    largest_files: Vec<(NodeId, u64)>,
    /// (node id, size, modified unix seconds), most recently modified first.
    recent_files: Vec<(NodeId, u64, u64)>,
}

pub struct InsightsCache {
    revision: u64,
    node_id: NodeId,
    insights: DirectoryInsights,
}

impl InsightsCache {
    pub fn new(revision: u64, node_id: NodeId, insights: DirectoryInsights) -> Self {
        Self {
            revision,
            node_id,
            insights,
        }
    }

    pub fn matches(&self, revision: u64, node_id: NodeId) -> bool {
        self.revision == revision && self.node_id == node_id
    }
}

pub const INSIGHTS_CACHE_CAPACITY: usize = 4;

/// Small most-recently-used cache of directory insights. Entries from older
/// tree revisions are dropped when a new result is inserted.
#[derive(Default)]
pub struct InsightsStore {
    entries: Vec<InsightsCache>,
}

impl InsightsStore {
    pub fn get(&self, revision: u64, node_id: NodeId) -> Option<&InsightsCache> {
        self.entries.iter().find(|c| c.matches(revision, node_id))
    }

    pub fn touch(&mut self, revision: u64, node_id: NodeId) {
        if let Some(index) = self
            .entries
            .iter()
            .position(|c| c.matches(revision, node_id))
        {
            let entry = self.entries.remove(index);
            self.entries.insert(0, entry);
        }
    }

    pub fn insert(&mut self, cache: InsightsCache) {
        self.entries
            .retain(|c| !c.matches(cache.revision, cache.node_id));
        self.entries.retain(|c| c.revision == cache.revision);
        self.entries.insert(0, cache);
        self.entries.truncate(INSIGHTS_CACHE_CAPACITY);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

pub fn compute_insights(tree: &Tree, root: NodeId) -> DirectoryInsights {
    let mut by_ext: HashMap<String, (u64, u32)> = HashMap::new();
    let mut largest: Vec<(NodeId, u64)> = Vec::new();
    let mut recent: Vec<(NodeId, u64, u64)> = Vec::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let node = tree.node(id);
        if node.is_dir() {
            stack.extend(node.children.iter().copied());
            continue;
        }
        let label = match &node.kind {
            NodeKind::File { ext: Some(ext) } => format!(".{ext}"),
            _ => "无扩展名".to_string(),
        };
        let entry = by_ext.entry(label).or_insert((0, 0));
        entry.0 += node.size;
        entry.1 += 1;
        if largest.len() < 5 || largest.last().is_some_and(|&(_, size)| node.size > size) {
            largest.push((id, node.size));
            largest.sort_by_key(|b| std::cmp::Reverse(b.1));
            largest.truncate(5);
        }
        if let Some(modified) = node.modified
            && (recent.len() < 5 || recent.last().is_some_and(|&(_, _, time)| modified > time))
        {
            recent.push((id, node.size, modified));
            recent.sort_by_key(|b| std::cmp::Reverse(b.2));
            recent.truncate(5);
        }
    }
    let mut extensions: Vec<(String, u64, u32)> = by_ext
        .into_iter()
        .map(|(label, (size, count))| (label, size, count))
        .collect();
    extensions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    extensions.truncate(5);
    DirectoryInsights {
        extensions,
        largest_files: largest,
        recent_files: recent,
    }
}

fn format_relative_time(modified: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(modified);
    let diff = now.saturating_sub(modified);
    if diff < 60 {
        "刚刚".to_string()
    } else if diff < 3600 {
        format!("{} 分钟前", diff / 60)
    } else if diff < 86_400 {
        format!("{} 小时前", diff / 3600)
    } else if diff < 86_400 * 7 {
        format!("{} 天前", diff / 86_400)
    } else {
        format_time(modified)
    }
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

    let insights = if node.is_dir() && !node.children.is_empty() {
        let mut store = view.details_insights.borrow_mut();
        store.touch(view.tree_revision, node_id);
        store
            .get(view.tree_revision, node_id)
            .map(|c| c.insights.clone())
    } else {
        None
    };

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
                .text_xs()
                .text_color(text_secondary())
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()).text_color(text_primary()))
                .on_click(cx.listener(|view, _, _, cx| view.clear_selection(cx)))
                .child("取消选中"),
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
    if let Some(parent_id) = node.parent {
        let parent = tree.node(parent_id);
        stats = stats.child(
            div()
                .id("detail-parent")
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(move |view, _, _, cx| view.focus_node(parent_id, cx)))
                .child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .flex_none()
                        .child("所在目录"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .text_color(text_primary())
                                .whitespace_nowrap()
                                .truncate()
                                .child(parent.name.to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(text_muted())
                                .flex_none()
                                .whitespace_nowrap()
                                .child(format!("· {}", format_bytes(parent.size))),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(text_muted())
                                .flex_none()
                                .child("›"),
                        ),
                ),
        );
        stats = stats
            .child(stat_row(
                "占父目录",
                format_percent(node.size, parent.size.max(1)),
            ))
            .child(stat_row(
                "同级排名",
                format!(
                    "第 {} 大 / 共 {} 项",
                    rank_in_parent(tree, parent_id, node_id),
                    parent.children.len()
                ),
            ));
    }
    if node.is_dir() {
        stats = stats
            .child(stat_row("包含文件", format_count(node.file_count as u64)))
            .child(stat_row(
                "包含文件夹",
                format_count(node.dir_count.saturating_sub(1) as u64),
            ));
        if node.file_count > 0 {
            stats = stats.child(stat_row(
                "平均文件大小",
                format_bytes(node.size / node.file_count as u64),
            ));
        }
        if let Some(&largest_id) = node.children.iter().max_by_key(|&&id| tree.node(id).size) {
            let largest = tree.node(largest_id);
            stats = stats.child(
                div()
                    .id(("detail-largest-child", largest_id))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(bg_hover()))
                    .on_hover(cx.listener(move |view, hovered: &bool, _window, cx| {
                        if *hovered {
                            view.set_detail_hover(Some(largest_id), cx);
                        } else {
                            view.clear_detail_hover_if(largest_id, cx);
                        }
                    }))
                    .on_click(cx.listener(move |view, _, _, cx| view.click_node(largest_id, 1, cx)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(text_muted())
                            .flex_none()
                            .child("最大子项"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(text_secondary())
                            .whitespace_nowrap()
                            .truncate()
                            .child(format!("{} · {}", largest.name, format_bytes(largest.size))),
                    ),
            );
        }
    } else {
        if let Some(modified) = node.modified {
            stats = stats.child(stat_row("修改时间", format_time(modified)));
        }
        if let NodeKind::File { ext: Some(ext) } = &node.kind {
            stats = stats.child(stat_row("扩展名", format!(".{ext}")));
        }
    }
    stats = stats
        .child(stat_row(
            "创建时间",
            node.metadata
                .created
                .map(format_time)
                .unwrap_or_else(|| "—".to_string()),
        ))
        .child(stat_row(
            "访问时间",
            node.metadata
                .accessed
                .map(format_time)
                .unwrap_or_else(|| "—".to_string()),
        ))
        .child(attributes_row(node.metadata.attributes));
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
        let mark_children_action = if marked_here || marked_parent.is_some() {
            Some(("已包含在待删除目录中".to_string(), false))
        } else if node
            .children
            .iter()
            .all(|id| view.marked_nodes.contains(id))
        {
            Some(("子项已全部标记".to_string(), false))
        } else {
            Some((format!("全部标记 ({})", node.children.len()), true))
        };
        let mut children_header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .flex_none()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text_muted())
                    .flex_none()
                    .child("主要子项"),
            );
        if let Some((label, enabled)) = mark_children_action {
            children_header = children_header.child(
                div()
                    .id("mark-children-all")
                    .text_xs()
                    .text_color(if enabled { accent() } else { text_muted() })
                    .flex_none()
                    .when(enabled, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.text_color(accent_hover()))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.request_mark_children(node_id, cx)
                            }))
                    })
                    .child(label),
            );
        }
        body = body
            .child(div().h(px(1.0)).w_full().bg(border()).flex_none())
            .child(children_header);

        let total_children = node.children.len();
        let mut ordered: Vec<NodeId> = node.children.clone();
        match view.detail_children_sort {
            DetailChildSort::Size => {}
            DetailChildSort::Name => ordered.sort_by(|&a, &b| {
                tree.node(a)
                    .name
                    .to_lowercase()
                    .cmp(&tree.node(b).name.to_lowercase())
                    .then_with(|| tree.node(b).size.cmp(&tree.node(a).size))
            }),
            DetailChildSort::Modified => ordered.sort_by(|&a, &b| {
                tree.node(b)
                    .modified
                    .unwrap_or(0)
                    .cmp(&tree.node(a).modified.unwrap_or(0))
                    .then_with(|| tree.node(b).size.cmp(&tree.node(a).size))
            }),
        }
        let max_shown = if view.detail_children_expanded {
            total_children.min(500)
        } else {
            total_children.min(10)
        };

        let mut sort_links = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .flex_none()
            .child(div().text_xs().text_color(text_muted()).child("排序"));
        for (index, (sort, label)) in [
            (DetailChildSort::Size, "大小"),
            (DetailChildSort::Name, "名称"),
            (DetailChildSort::Modified, "时间"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = view.detail_children_sort == sort;
            sort_links = sort_links.child(
                div()
                    .id(("detail-child-sort", index))
                    .px_1()
                    .rounded_md()
                    .text_xs()
                    .text_color(if active { accent() } else { text_muted() })
                    .cursor_pointer()
                    .hover(|s| {
                        s.bg(bg_hover()).text_color(if active {
                            accent_hover()
                        } else {
                            text_secondary()
                        })
                    })
                    .on_click(
                        cx.listener(move |view, _, _, cx| view.set_detail_children_sort(sort, cx)),
                    )
                    .child(label),
            );
        }
        let mut children_controls = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .flex_none()
            .child(sort_links);
        if total_children > 10 {
            let toggle_label = if view.detail_children_expanded {
                "收起".to_string()
            } else {
                format!("展开全部 ({total_children})")
            };
            children_controls = children_controls.child(
                div()
                    .id("detail-children-toggle")
                    .text_xs()
                    .text_color(accent())
                    .flex_none()
                    .cursor_pointer()
                    .hover(|s| s.text_color(accent_hover()))
                    .on_click(
                        cx.listener(|view, _, _, cx| view.toggle_detail_children_expanded(cx)),
                    )
                    .child(toggle_label),
            );
        }
        body = body.child(children_controls);

        let mut list = div().flex().flex_col().gap_2().flex_none();
        for &child_id in ordered.iter().take(max_shown) {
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
                .on_hover(cx.listener(move |view, hovered: &bool, _window, cx| {
                    if *hovered {
                        view.set_detail_hover(Some(child_id), cx);
                    } else {
                        view.clear_detail_hover_if(child_id, cx);
                    }
                }))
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
                                .child(format!(
                                    "{} · {}",
                                    format_bytes(child.size),
                                    format_percent(child.size, node.size.max(1))
                                )),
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
        if total_children > max_shown {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(text_muted())
                    .flex_none()
                    .child(format!("仅显示前 {max_shown} 项，共 {total_children} 项")),
            );
        }
    }

    if node.is_dir() && !node.children.is_empty() && insights.is_none() {
        body = body
            .child(div().h(px(1.0)).w_full().bg(border()).flex_none())
            .child(
                div()
                    .text_xs()
                    .text_color(text_muted())
                    .flex_none()
                    .child("正在统计文件类型与最大文件…"),
            );
    }

    if let Some(insights) = &insights {
        if !insights.extensions.is_empty() {
            body = body
                .child(div().h(px(1.0)).w_full().bg(border()).flex_none())
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_muted())
                        .flex_none()
                        .child("文件类型 Top 5"),
                );
            let mut list = div().flex().flex_col().gap_2().flex_none();
            for (index, (label, size, count)) in insights.extensions.iter().enumerate() {
                let fraction = if node.size > 0 {
                    (*size as f64 / node.size as f64) as f32
                } else {
                    0.0
                };
                let item = div()
                    .id(("detail-ext", index))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_2()
                    .py_1()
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
                                    .child(label.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(text_secondary())
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .child(format!(
                                        "{} · {} · {} 个",
                                        format_bytes(*size),
                                        format_percent(*size, node.size.max(1)),
                                        format_count(*count as u64)
                                    )),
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
                                    .bg(accent()),
                            ),
                    );
                list = list.child(item);
            }
            body = body.child(list);
        }
        if !insights.largest_files.is_empty() {
            body = body
                .child(div().h(px(1.0)).w_full().bg(border()).flex_none())
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_muted())
                        .flex_none()
                        .child("最大文件 Top 5"),
                );
            let mut list = div().flex().flex_col().gap_2().flex_none();
            for (file_id, size) in &insights.largest_files {
                let file_id = *file_id;
                let file = tree.node(file_id);
                let fraction = if node.size > 0 {
                    (*size as f64 / node.size as f64) as f32
                } else {
                    0.0
                };
                let item = div()
                    .id(("detail-largest-file", file_id))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(bg_hover()))
                    .on_hover(cx.listener(move |view, hovered: &bool, _window, cx| {
                        if *hovered {
                            view.set_detail_hover(Some(file_id), cx);
                        } else {
                            view.clear_detail_hover_if(file_id, cx);
                        }
                    }))
                    .on_click(
                        cx.listener(move |view, _, _, cx| view.locate_node_in_chart(file_id, cx)),
                    )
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
                                    .child(file.name.to_string()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(text_secondary())
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .child(format!(
                                        "{} · {}",
                                        format_bytes(*size),
                                        format_percent(*size, node.size.max(1))
                                    )),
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
        if !insights.recent_files.is_empty() {
            body = body
                .child(div().h(px(1.0)).w_full().bg(border()).flex_none())
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_muted())
                        .flex_none()
                        .child("最近修改 Top 5"),
                );
            let mut list = div().flex().flex_col().gap_2().flex_none();
            for (file_id, size, modified) in &insights.recent_files {
                let file_id = *file_id;
                let file = tree.node(file_id);
                let item = div()
                    .id(("detail-recent-file", file_id))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(bg_hover()))
                    .on_hover(cx.listener(move |view, hovered: &bool, _window, cx| {
                        if *hovered {
                            view.set_detail_hover(Some(file_id), cx);
                        } else {
                            view.clear_detail_hover_if(file_id, cx);
                        }
                    }))
                    .on_click(
                        cx.listener(move |view, _, _, cx| view.locate_node_in_chart(file_id, cx)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(text_primary())
                            .whitespace_nowrap()
                            .truncate()
                            .child(file.name.to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(text_muted())
                            .whitespace_nowrap()
                            .truncate()
                            .child(format!(
                                "{} · {}",
                                format_bytes(*size),
                                format_relative_time(*modified)
                            )),
                    );
                list = list.child(item);
            }
            body = body.child(list);
        }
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
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(text_muted())
                        .whitespace_nowrap()
                        .truncate()
                        .child(path.display().to_string()),
                )
                .child(
                    div()
                        .id("copy-path")
                        .text_xs()
                        .text_color(accent())
                        .flex_none()
                        .cursor_pointer()
                        .hover(|s| s.text_color(accent_hover()))
                        .on_click(cx.listener(|view, _, _, cx| view.copy_selected_path(cx)))
                        .child("复制路径"),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insights_store_is_bounded_and_drops_old_revisions() {
        let mut store = InsightsStore::default();
        for node in 0..6 {
            store.insert(InsightsCache::new(1, node, DirectoryInsights::default()));
        }
        assert_eq!(store.entries.len(), INSIGHTS_CACHE_CAPACITY);
        assert!(store.get(1, 5).is_some());
        assert!(store.get(1, 0).is_none());

        store.touch(1, 2);
        assert!(store.entries.first().is_some_and(|c| c.matches(1, 2)));

        store.insert(InsightsCache::new(2, 7, DirectoryInsights::default()));
        assert!(store.get(2, 7).is_some());
        assert!(store.get(1, 5).is_none());
        assert_eq!(store.entries.len(), 1);
    }
}
