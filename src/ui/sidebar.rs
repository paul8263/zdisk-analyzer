use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, IntoElement, div, px, relative};

use crate::app::AppView;
use crate::ui::{
    SIDEBAR_W, accent, bg_hover, bg_panel, bg_panel_alt, border, button_base, danger, text_muted,
    text_primary, text_secondary,
};
use crate::util::format::format_bytes;

pub fn render_sidebar(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px_4()
        .pt_4()
        .pb_2()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text_muted())
                .child("磁盘"),
        )
        .child(
            div()
                .id("refresh-drives")
                .text_xs()
                .text_color(text_secondary())
                .cursor_pointer()
                .hover(|s| s.text_color(text_primary()))
                .on_click(cx.listener(|view, _, _, cx| view.refresh_drives(cx)))
                .child("刷新"),
        );

    let mut list = div().flex().flex_col().gap_1().px_2();
    if view.drives.is_empty() {
        list = list.child(
            div()
                .px_2()
                .py_2()
                .text_xs()
                .text_color(text_muted())
                .child("未检测到可用磁盘"),
        );
    }
    for drive in &view.drives {
        let used = drive.used();
        let fraction = if drive.total > 0 {
            (used as f64 / drive.total as f64) as f32
        } else {
            0.0
        };
        let bar_color = if fraction > 0.92 { danger() } else { accent() };
        let root = drive.root.clone();
        let item = div()
            .id(("drive", drive.letter as usize))
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|s| s.bg(bg_hover()))
            .on_click(cx.listener(move |view, _, _, cx| view.start_scan(root.clone(), cx)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(text_primary())
                            .whitespace_nowrap()
                            .truncate()
                            .child(drive.display_name()),
                    )
                    .child(div().text_xs().text_color(text_muted()).flex_none().child(
                        if drive.removable {
                            format!("{} · 可移动", drive.fs)
                        } else {
                            drive.fs.clone()
                        },
                    )),
            )
            .child(
                div()
                    .w_full()
                    .h(px(5.0))
                    .rounded_full()
                    .bg(bg_panel_alt())
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction.clamp(0.0, 1.0)))
                            .rounded_full()
                            .bg(bar_color),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(text_secondary())
                    .whitespace_nowrap()
                    .truncate()
                    .child(format!(
                        "已用 {} / 共 {}",
                        format_bytes(used),
                        format_bytes(drive.total)
                    )),
            );
        list = list.child(item);
    }

    let mut column = div()
        .w(px(SIDEBAR_W))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .bg(bg_panel())
        .border_r_1()
        .border_color(border())
        .child(header)
        .child(list);

    if !view.is_admin {
        column = column.child(
            div()
                .mx_3()
                .mt_4()
                .p_3()
                .rounded_md()
                .bg(bg_panel_alt())
                .border_1()
                .border_color(border())
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(text_secondary())
                        .child("当前未以管理员身份运行，NTFS 快速扫描（MFT）不可用。"),
                )
                .child(
                    button_base("relaunch-admin", "以管理员身份重启", true)
                        .on_click(cx.listener(|view, _, _, cx| view.relaunch_as_admin(cx))),
                ),
        );
    }

    column
        .child(div().flex_1())
        .child(
            div()
                .px_4()
                .pb_4()
                .text_xs()
                .text_color(text_muted())
                .child("提示：可将文件夹直接拖入窗口开始分析"),
        )
        .into_any_element()
}
