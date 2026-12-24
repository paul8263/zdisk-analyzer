use gpui::prelude::*;
use gpui::{AnyElement, Context, IntoElement, div, px};

use crate::app::{AppView, ScanState};
use crate::i18n;
use crate::scan::ScanMode;
use crate::ui::{
    STATUS_H, accent, bg_panel, border, button_base, danger, success, text_muted, text_secondary,
    warning,
};
use crate::util::format::{format_bytes, format_count};

fn mode_label(mode: ScanMode) -> &'static str {
    match mode {
        ScanMode::MftFast => i18n::tr("MFT 快速扫描", "MFT fast scan"),
        ScanMode::Standard => i18n::tr("标准扫描", "Standard scan"),
        ScanMode::Auto => i18n::tr("自动", "Auto"),
    }
}

pub fn render_status_bar(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let mut left = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .flex_1()
        .min_w_0()
        .overflow_hidden();
    let mut right = div().flex().flex_row().items_center().gap_2().flex_none();

    match &view.scan_state {
        ScanState::Idle => {
            if let Some(tree) = &view.tree {
                let root = tree.root_node();
                left = left.child(
                    div()
                        .text_xs()
                        .text_color(text_secondary())
                        .child(i18n::tr("就绪", "Ready")),
                );
                left = left.child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .whitespace_nowrap()
                        .truncate()
                        .child(i18n::tr_string(
                            format!(
                                "{} · 文件 {} · 文件夹 {} · {}",
                                tree.root_path.display(),
                                format_count(root.file_count as u64),
                                format_count(root.dir_count.saturating_sub(1) as u64),
                                format_bytes(root.size)
                            ),
                            format!(
                                "{} · {} files · {} folders · {}",
                                tree.root_path.display(),
                                format_count(root.file_count as u64),
                                format_count(root.dir_count.saturating_sub(1) as u64),
                                format_bytes(root.size)
                            ),
                        )),
                );
            } else {
                left = left.child(
                    div()
                        .text_xs()
                        .text_color(text_secondary())
                        .child(i18n::tr(
                            "就绪 — 从左侧选择磁盘，或点击「选择文件夹」开始分析",
                            "Ready — choose a drive on the left or click \"Select Folder\" to analyze",
                        )),
                );
            }
        }
        ScanState::Scanning {
            root,
            mode,
            files,
            dirs,
            bytes,
            errors,
            current,
            started,
        } => {
            let elapsed = started.elapsed().as_secs_f32();
            left = left.child(
                div()
                    .text_xs()
                    .text_color(accent())
                    .flex_none()
                    .child(i18n::tr_string(
                        format!("正在扫描（{}）", mode_label(*mode)),
                        format!("Scanning ({})", mode_label(*mode)),
                    )),
            );
            left = left.child(
                div()
                    .text_xs()
                    .text_color(text_secondary())
                    .whitespace_nowrap()
                    .flex_none()
                    .child(i18n::tr_string(
                        format!(
                            "文件 {} · 文件夹 {} · 已扫描 {} · {:.1}s",
                            format_count(*files),
                            format_count(*dirs),
                            format_bytes(*bytes),
                            elapsed
                        ),
                        format!(
                            "{} files · {} folders · {} scanned · {:.1}s",
                            format_count(*files),
                            format_count(*dirs),
                            format_bytes(*bytes),
                            elapsed
                        ),
                    )),
            );
            if *errors > 0 {
                left = left.child(
                    div()
                        .text_xs()
                        .text_color(warning())
                        .flex_none()
                        .child(i18n::tr_string(
                            format!("{} 个错误", format_count(*errors)),
                            format!("{} errors", format_count(*errors)),
                        )),
                );
            }
            let path_text = if current.is_empty() {
                root.display().to_string()
            } else {
                current.clone()
            };
            left = left.child(
                div()
                    .text_xs()
                    .text_color(text_muted())
                    .whitespace_nowrap()
                    .truncate()
                    .child(path_text),
            );
            right = right.child(
                button_base("status-cancel", i18n::tr("取消", "Cancel"), true)
                    .on_click(cx.listener(|view, _, _, cx| view.cancel_scan(cx))),
            );
        }
        ScanState::Finished { mode, elapsed } => {
            if let Some(tree) = &view.tree {
                let root = tree.root_node();
                left = left.child(
                    div()
                        .text_xs()
                        .text_color(success())
                        .flex_none()
                        .child(i18n::tr("扫描完成", "Scan complete")),
                );
                left = left.child(
                    div()
                        .text_xs()
                        .text_color(text_secondary())
                        .whitespace_nowrap()
                        .truncate()
                        .child(i18n::tr_string(
                            format!(
                                "{} · 文件 {} · 文件夹 {} · {} · 用时 {:.2}s",
                                mode_label(*mode),
                                format_count(root.file_count as u64),
                                format_count(root.dir_count.saturating_sub(1) as u64),
                                format_bytes(root.size),
                                elapsed.as_secs_f64()
                            ),
                            format!(
                                "{} · {} files · {} folders · {} · {:.2}s elapsed",
                                mode_label(*mode),
                                format_count(root.file_count as u64),
                                format_count(root.dir_count.saturating_sub(1) as u64),
                                format_bytes(root.size),
                                elapsed.as_secs_f64()
                            ),
                        )),
                );
                if root.error_count > 0 {
                    left = left.child(div().text_xs().text_color(warning()).flex_none().child(
                        i18n::tr_string(
                            format!("{} 项无法读取", format_count(root.error_count as u64)),
                            format!("{} unreadable items", format_count(root.error_count as u64)),
                        ),
                    ));
                }
            }
        }
        ScanState::Failed(message) => {
            left = left.child(
                div()
                    .text_xs()
                    .text_color(danger())
                    .whitespace_nowrap()
                    .truncate()
                    .child(i18n::tr_string(
                        format!("扫描失败：{message}"),
                        format!("Scan failed: {message}"),
                    )),
            );
        }
        ScanState::Cancelled => {
            left = left.child(
                div()
                    .text_xs()
                    .text_color(text_secondary())
                    .child(i18n::tr("已取消扫描", "Scan cancelled")),
            );
        }
    }

    if !view.is_scanning()
        && let Some(tree) = &view.tree
    {
        if view.focus != tree.root {
            right = right.child(
                div()
                    .text_xs()
                    .text_color(text_muted())
                    .flex_none()
                    .child(i18n::tr("Backspace 返回上级", "Backspace: go up")),
            );
        }
        right = right.child(div().text_xs().text_color(text_muted()).flex_none().child(
            if view.view_mode.is_chart() {
                i18n::tr(
                    "方向键切换 · Enter 下钻/定位 · Space 标记待删除",
                    "Arrows: navigate · Enter: drill down / locate · Space: mark for deletion",
                )
            } else {
                i18n::tr(
                    "单击选中 · 双击打开位置 · Enter 打开 · Space 标记待删除",
                    "Click: select · Double-click: show in Explorer · Enter: open · Space: mark for deletion",
                )
            },
        ));
    }

    div()
        .h(px(STATUS_H))
        .w_full()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .px_4()
        .bg(bg_panel())
        .border_t_1()
        .border_color(border())
        .child(left)
        .child(right)
        .into_any_element()
}
