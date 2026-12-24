use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, IntoElement, Render, Stateful, Window, div, px, rgb, svg,
};

use crate::app::AppView;
use crate::i18n;
use crate::ui::icons;
use crate::ui::{
    TOOLBAR_H, accent, accent_hover, bg_hover, bg_panel, bg_panel_alt, border, button_base,
    danger_button, text_muted, text_primary, text_secondary,
};
use crate::viz::ViewMode;

struct TooltipText {
    label: &'static str,
}

impl Render for TooltipText {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(bg_panel_alt())
            .border_1()
            .border_color(border())
            .text_xs()
            .text_color(text_primary())
            .whitespace_nowrap()
            .child(self.label)
    }
}

fn icon_button(
    id: &'static str,
    icon: &'static [u8],
    label: &'static str,
    active: bool,
) -> Stateful<Div> {
    let color = if active {
        rgb(0x0b1020)
    } else {
        text_secondary()
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(30.0))
        .w(px(32.0))
        .rounded_md()
        .border_1()
        .border_color(if active { accent() } else { border() })
        .bg(if active { accent() } else { bg_panel_alt() })
        .cursor_pointer()
        .hover(|s| s.bg(if active { accent_hover() } else { bg_hover() }))
        .tooltip(move |_: &mut Window, cx: &mut App| cx.new(|_| TooltipText { label }).into())
        .child(svg().data(icon).size(px(17.0)).text_color(color))
}

fn nav_button(id: &'static str, icon: &'static [u8], enabled: bool) -> Stateful<Div> {
    let color = if enabled {
        text_primary()
    } else {
        text_muted()
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(30.0))
        .w(px(32.0))
        .rounded_md()
        .border_1()
        .border_color(border())
        .bg(bg_panel_alt())
        .text_color(color)
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(bg_hover()).border_color(accent()))
        })
        .child(svg().data(icon).size(px(17.0)).text_color(color))
}

pub fn render_toolbar(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let scanning = view.is_scanning();

    let mut crumbs = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .flex_1()
        .min_w_0()
        .overflow_hidden();

    if let Some(tree) = &view.tree {
        let chain = tree.ancestors(view.focus);
        let len = chain.len();
        for (i, &id) in chain.iter().enumerate() {
            let node = tree.node(id);
            let is_last = i + 1 == len;
            let crumb = div()
                .id(("crumb", id))
                .flex()
                .items_center()
                .h(px(28.0))
                .px_2()
                .rounded_md()
                .text_sm()
                .text_color(if is_last {
                    text_primary()
                } else {
                    text_secondary()
                })
                .whitespace_nowrap()
                .max_w(px(200.0))
                .overflow_hidden()
                .truncate()
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(move |view, _, _, cx| view.focus_node(id, cx)))
                .child(node.name.to_string());
            crumbs = crumbs.child(crumb);
            if !is_last {
                crumbs = crumbs.child(
                    div()
                        .text_sm()
                        .text_color(text_muted())
                        .flex_none()
                        .child("›"),
                );
            }
        }
    } else {
        crumbs = crumbs.child(
            div()
                .text_sm()
                .text_color(text_muted())
                .whitespace_nowrap()
                .truncate()
                .child(i18n::tr(
                    "选择一个磁盘或文件夹开始分析",
                    "Select a drive or folder to analyze",
                )),
        );
    }

    let can_back = view.can_go_back();
    let can_forward = view.can_go_forward();
    let nav_buttons = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .flex_none()
        .child(
            nav_button("nav-back", icons::CHEVRON_LEFT, can_back).when(can_back, |el| {
                el.on_click(cx.listener(|view, _, _, cx| view.go_back(cx)))
            }),
        )
        .child(
            nav_button("nav-forward", icons::CHEVRON_RIGHT, can_forward).when(can_forward, |el| {
                el.on_click(cx.listener(|view, _, _, cx| view.go_forward(cx)))
            }),
        );

    let can_rescan = view.last_scan_path.is_some() && !scanning;
    let scan_action = if scanning {
        danger_button("scan-action", i18n::tr("停止", "Stop"), true)
            .on_click(cx.listener(|view, _, _, cx| view.cancel_scan(cx)))
    } else {
        button_base("scan-action", i18n::tr("重新扫描", "Rescan"), can_rescan).when(
            can_rescan,
            |el| el.on_click(cx.listener(|view, _, _, cx| view.rescan(cx))),
        )
    };

    let view_buttons = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .flex_none()
        .child(
            icon_button(
                "view-sunburst",
                icons::VIEW_SUNBURST,
                i18n::tr("圆环图", "Sunburst"),
                view.view_mode == ViewMode::Sunburst,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_view_mode(ViewMode::Sunburst, cx))),
        )
        .child(
            icon_button(
                "view-treemap",
                icons::VIEW_TREEMAP,
                i18n::tr("方块图", "Treemap"),
                view.view_mode == ViewMode::Treemap,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_view_mode(ViewMode::Treemap, cx))),
        )
        .child(
            icon_button(
                "view-large-files",
                icons::VIEW_LARGE_FILES,
                i18n::tr("大文件", "Large Files"),
                view.view_mode == ViewMode::LargeFiles,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_view_mode(ViewMode::LargeFiles, cx))),
        )
        .child(
            icon_button(
                "view-duplicates",
                icons::VIEW_DUPLICATES,
                i18n::tr("重复文件", "Duplicate Files"),
                view.view_mode == ViewMode::Duplicates,
            )
            .on_click(cx.listener(|view, _, _, cx| view.set_view_mode(ViewMode::Duplicates, cx))),
        );

    let right = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .flex_none()
        .child(
            button_base("pick-folder", i18n::tr("选择文件夹", "Select Folder"), true)
                .on_click(cx.listener(|view, _, _, cx| view.pick_folder(cx))),
        )
        .child(scan_action)
        .child(div().w(px(1.0)).h(px(22.0)).bg(border()).flex_none())
        .child(view_buttons)
        .child(div().w(px(1.0)).h(px(22.0)).bg(border()).flex_none())
        .child(
            icon_button(
                "more-menu",
                icons::MORE,
                i18n::tr("更多", "More"),
                view.more_menu_open,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                let open = !view.more_menu_open;
                view.set_more_menu_open(open, cx);
            })),
        );

    div()
        .h(px(TOOLBAR_H))
        .w_full()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .bg(bg_panel())
        .border_b_1()
        .border_color(border())
        .child(crumbs)
        .child(nav_buttons)
        .child(right)
        .into_any_element()
}
