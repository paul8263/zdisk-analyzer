use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, Image, ImageFormat, ImageSource, IntoElement, Stateful,
    WindowControlArea, div, img, px, rgb, svg,
};

use crate::app::AppView;
use crate::i18n;
use crate::ui::icons;
use crate::ui::{TITLEBAR_H, bg_hover, bg_panel, text_muted, text_primary, text_secondary};

fn app_icon() -> ImageSource {
    ImageSource::Image(Arc::new(Image {
        format: ImageFormat::Png,
        bytes: include_bytes!("../../assets/icon-24.png").to_vec(),
        id: 0x5a44_4953_4b00_0002,
    }))
}

fn window_button(
    id: &'static str,
    icon: &'static [u8],
    area: WindowControlArea,
    close: bool,
) -> Stateful<Div> {
    let icon_color = text_secondary();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(46.0))
        .h_full()
        .window_control_area(area)
        .when(close, |el| el.hover(|s| s.bg(rgb(0xc42b1c))))
        .when(!close, |el| el.hover(|s| s.bg(bg_hover())))
        .child(svg().data(icon).size(px(14.0)).text_color(icon_color))
}

pub fn render_titlebar(maximized: bool, cx: &mut Context<AppView>) -> AnyElement {
    let maximize_icon = if maximized {
        icons::RESTORE
    } else {
        icons::SQUARE
    };
    div()
        .id("titlebar")
        .h(px(TITLEBAR_H))
        .w_full()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .bg(bg_panel())
        .child(
            div()
                .id("titlebar-about")
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .h_full()
                .pl(px(10.0))
                .pr(px(12.0))
                .flex_none()
                .cursor_pointer()
                .hover(|s| s.bg(bg_hover()))
                .on_click(cx.listener(|view, _, _, cx| view.open_about(cx)))
                .child(img(app_icon()).size(px(18.0)))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text_primary())
                        .whitespace_nowrap()
                        .child("ZDisk Analyzer"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(text_muted())
                        .whitespace_nowrap()
                        .child(i18n::tr("磁盘空间分析", "Disk Space Analyzer")),
                ),
        )
        .child(
            div()
                .id("titlebar-drag")
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .h_full()
                .flex_none()
                .child(window_button(
                    "titlebar-min",
                    icons::MINUS,
                    WindowControlArea::Min,
                    false,
                ))
                .child(window_button(
                    "titlebar-max",
                    maximize_icon,
                    WindowControlArea::Max,
                    false,
                ))
                .child(window_button(
                    "titlebar-close",
                    icons::CLOSE,
                    WindowControlArea::Close,
                    true,
                )),
        )
        .into_any_element()
}
