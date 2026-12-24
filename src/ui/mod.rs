pub mod analysis;
pub mod basket;
pub mod chart;
pub mod details;
pub mod dialog;
pub mod icons;
pub mod sidebar;
pub mod status_bar;
pub mod titlebar;
pub mod toolbar;

use gpui::{Rgba, rgb};

pub const SIDEBAR_W: f32 = 236.0;
pub const SIDEBAR_COLLAPSED_W: f32 = 48.0;
pub const DETAILS_W: f32 = 300.0;
pub const TITLEBAR_H: f32 = 32.0;
pub const TOOLBAR_H: f32 = 48.0;
pub const STATUS_H: f32 = 36.0;
pub const BASKET_H: f32 = 210.0;
pub const BASKET_DOCK_H: f32 = 40.0;
pub const BASKET_MIN_H: f32 = 120.0;
pub const CHART_MIN_H: f32 = 160.0;

pub fn bg_main() -> Rgba {
    rgb(0x0f1115)
}
pub fn bg_panel() -> Rgba {
    rgb(0x151920)
}
pub fn bg_panel_alt() -> Rgba {
    rgb(0x1b2029)
}
pub fn bg_hover() -> Rgba {
    rgb(0x252c38)
}
pub fn bg_chart() -> Rgba {
    rgb(0x0b0d11)
}
pub fn border() -> Rgba {
    rgb(0x262c36)
}
pub fn text_primary() -> Rgba {
    rgb(0xe7eaf0)
}
pub fn text_secondary() -> Rgba {
    rgb(0x9aa4b5)
}
pub fn text_muted() -> Rgba {
    rgb(0x6c7789)
}
pub fn accent() -> Rgba {
    rgb(0x4c8dff)
}
pub fn accent_hover() -> Rgba {
    rgb(0x6ea3ff)
}
pub fn danger() -> Rgba {
    rgb(0xe15759)
}
pub fn warning() -> Rgba {
    rgb(0xedc948)
}
pub fn success() -> Rgba {
    rgb(0x59a14f)
}
pub fn overlay() -> Rgba {
    gpui::rgba(0x000000a8)
}

use gpui::prelude::*;
use gpui::{Div, SharedString, Stateful, div, px};

/// A standard toolbar/action button. Attach `.on_click(...)` at the call site.
pub fn button_base(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(30.0))
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(border())
        .bg(bg_panel_alt())
        .text_sm()
        .text_color(if enabled {
            text_primary()
        } else {
            text_muted()
        })
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(bg_hover()).border_color(accent()))
        })
        .child(label)
}

/// A danger-styled action button (e.g. delete to recycle bin).
pub fn danger_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(30.0))
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(if enabled { danger() } else { border() })
        .bg(if enabled { danger() } else { bg_panel_alt() })
        .text_sm()
        .text_color(if enabled { rgb(0xffffff) } else { text_muted() })
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(rgb(0xf06b6d)).border_color(rgb(0xf06b6d)))
        })
        .child(label)
}

/// A toggle button used for view/mode switches.
pub fn toggle_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(30.0))
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(if active { accent() } else { border() })
        .bg(if active { accent() } else { bg_panel_alt() })
        .text_sm()
        .text_color(if active {
            rgb(0x0b1020)
        } else {
            text_secondary()
        })
        .cursor_pointer()
        .hover(|s| s.bg(if active { accent_hover() } else { bg_hover() }))
        .child(label)
}
