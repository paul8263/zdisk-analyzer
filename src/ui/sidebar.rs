use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, IntoElement, div, px, relative, svg};

use crate::app::AppView;
use crate::i18n;
use crate::ui::icons;
use crate::ui::{
    SIDEBAR_COLLAPSED_W, SIDEBAR_W, accent, bg_hover, bg_panel, bg_panel_alt, border, button_base,
    danger, text_muted, text_primary, text_secondary, warning,
};
use crate::util::format::format_bytes;

pub fn render_sidebar(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    if view.sidebar_expanded {
        render_expanded(view, cx)
    } else {
        render_collapsed(view, cx)
    }
}

fn render_expanded(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .pl(px(48.0))
        .pr(px(16.0))
        .pt_4()
        .pb_2()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(text_muted())
                .child(i18n::tr("磁盘", "Drives")),
        )
        .child(
            div().flex().flex_row().items_center().gap_3().child(
                div()
                    .id("refresh-drives")
                    .text_xs()
                    .text_color(text_secondary())
                    .cursor_pointer()
                    .hover(|s| s.text_color(text_primary()))
                    .on_click(cx.listener(|view, _, _, cx| view.refresh_drives(cx)))
                    .child(i18n::tr("刷新", "Refresh")),
            ),
        );

    // The collapse button sits where the expand button of the collapsed rail
    // appears, so toggling the sidebar keeps the button under the cursor.
    let collapse_button = div()
        .absolute()
        .left(px(8.0))
        .top(px(12.0))
        .id("sidebar-collapse")
        .flex()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded_md()
        .border_1()
        .border_color(border())
        .bg(bg_panel_alt())
        .text_sm()
        .text_color(text_secondary())
        .cursor_pointer()
        .hover(|s| s.bg(bg_hover()).text_color(text_primary()))
        .on_click(cx.listener(|view, _, _, cx| view.set_sidebar_expanded(false, cx)))
        .child("«");

    let mut list = div().flex().flex_col().gap_1().px_2();
    if view.drives.is_empty() {
        list = list.child(
            div()
                .px_2()
                .py_2()
                .text_xs()
                .text_color(text_muted())
                .child(i18n::tr("未检测到可用磁盘", "No drives detected")),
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
                            i18n::tr_string(
                                format!("{} · 可移动", drive.fs),
                                format!("{} · Removable", drive.fs),
                            )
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
                    .child(i18n::tr_string(
                        format!(
                            "已用 {} / 共 {}",
                            format_bytes(used),
                            format_bytes(drive.total)
                        ),
                        format!(
                            "Used {} / {} total",
                            format_bytes(used),
                            format_bytes(drive.total)
                        ),
                    )),
            );
        list = list.child(item);
    }

    let mut column = div()
        .relative()
        .w(px(SIDEBAR_W))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .bg(bg_panel())
        .border_r_1()
        .border_color(border())
        .child(collapse_button)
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
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap_2()
                        .child(
                            svg()
                                .data(icons::SHIELD_ALERT)
                                .size(px(16.0))
                                .flex_none()
                                .text_color(warning()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(text_secondary())
                                .child(i18n::tr(
                                    "当前未以管理员身份运行，NTFS 快速扫描（MFT）不可用。",
                                    "Not running as administrator; NTFS fast scan (MFT) is unavailable.",
                                )),
                        ),
                )
                .child(
                    button_base(
                        "relaunch-admin",
                        if view.relaunching {
                            i18n::tr("正在提权…", "Elevating…")
                        } else {
                            i18n::tr("以管理员身份重启", "Restart as Administrator")
                        },
                        !view.relaunching,
                    )
                    .when(!view.relaunching, |el| {
                        el.on_click(cx.listener(|view, _, _, cx| view.relaunch_as_admin(cx)))
                    }),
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
                .child(i18n::tr(
                    "提示：可将文件夹直接拖入窗口开始分析",
                    "Tip: drag a folder into the window to analyze it",
                )),
        )
        .into_any_element()
}

fn render_collapsed(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let mut rail = div()
        .w(px(SIDEBAR_COLLAPSED_W))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_3()
        .bg(bg_panel())
        .border_r_1()
        .border_color(border())
        .child(
            div()
                .id("sidebar-expand")
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.0))
                .rounded_md()
                .border_1()
                .border_color(border())
                .bg(bg_panel_alt())
                .text_sm()
                .text_color(text_secondary())
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()).text_color(text_primary()))
                .on_click(cx.listener(|view, _, _, cx| view.set_sidebar_expanded(true, cx)))
                .child("»"),
        );

    for drive in &view.drives {
        let used = drive.used();
        let fraction = if drive.total > 0 {
            (used as f64 / drive.total as f64) as f32
        } else {
            0.0
        };
        let bar_color = if fraction > 0.92 { danger() } else { accent() };
        let active = view
            .last_scan_path
            .as_ref()
            .is_some_and(|path| path.starts_with(&drive.root));
        let root = drive.root.clone();
        let chip = div()
            .id(("rail-drive", drive.letter as usize))
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .w(px(38.0))
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(if active { accent() } else { bg_panel() })
            .cursor_pointer()
            .hover(|s| s.bg(bg_hover()))
            .on_click(cx.listener(move |view, _, _, cx| view.start_scan(root.clone(), cx)))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text_primary())
                    .child(format!("{}:", drive.letter)),
            )
            .child(
                div()
                    .w(px(28.0))
                    .h(px(3.0))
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
            );
        rail = rail.child(chip);
    }

    rail = rail.child(div().flex_1());

    if !view.is_admin {
        rail = rail.child(
            div()
                .id("sidebar-admin-warning")
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.0))
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(|view, _, _, cx| view.set_sidebar_expanded(true, cx)))
                .child(
                    svg()
                        .data(icons::SHIELD_ALERT)
                        .size(px(20.0))
                        .text_color(warning()),
                ),
        );
    }

    rail.into_any_element()
}
