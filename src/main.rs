// Release builds use the Windows GUI subsystem so double-clicking the exe does
// not open an extra console window. Debug builds keep the console for logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod app;
mod i18n;
mod platform;
mod scan;
mod ui;
mod util;
mod viz;

use gpui::prelude::*;
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;

fn main() {
    let initial_path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        let initial_path = initial_path.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("ZDisk Analyzer".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| app::AppView::new(window, cx, initial_path)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
