use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    Context, ExternalPaths, FocusHandle, KeyDownEvent, MouseDownEvent, Render, Window, div,
};

use crate::platform;
use crate::scan::drives::{DriveInfo, list_drives};
use crate::scan::tree::{NodeId, Tree};
use crate::scan::{ScanEvent, ScanHandle, ScanMode};
use crate::ui::chart::{self, ChartState};
use crate::ui::{
    DETAILS_W, SIDEBAR_COLLAPSED_W, SIDEBAR_W, STATUS_H, TOOLBAR_H, bg_main, details, dialog,
    sidebar, status_bar, text_primary, toolbar,
};
use crate::util::format::format_bytes;
use crate::viz::ViewMode;

#[derive(Clone, Debug)]
pub enum ScanState {
    Idle,
    Scanning {
        root: PathBuf,
        mode: ScanMode,
        files: u64,
        dirs: u64,
        bytes: u64,
        errors: u64,
        current: String,
        started: Instant,
    },
    Finished {
        mode: ScanMode,
        elapsed: Duration,
    },
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub is_error: bool,
}

pub struct AppView {
    pub drives: Vec<DriveInfo>,
    pub is_admin: bool,
    pub tree: Option<Arc<Tree>>,
    pub tree_revision: u64,
    pub focus: NodeId,
    pub hovered: Option<NodeId>,
    /// Cursor position in chart-local coordinates while hovering a tile.
    pub hover_pos: Option<(f32, f32)>,
    pub selected: Option<NodeId>,
    pub view_mode: ViewMode,
    pub scan_mode: ScanMode,
    pub scan_state: ScanState,
    pub scan_cancel: Option<Arc<AtomicBool>>,
    pub confirm_delete: Option<NodeId>,
    pub deleting: bool,
    pub toast: Option<Toast>,
    next_toast_id: u64,
    scan_id: u64,
    pub chart_state: Rc<RefCell<ChartState>>,
    pub sunburst_anim: Option<chart::SunburstAnim>,
    pub treemap_anim: Option<chart::TreemapAnim>,
    pub next_anim_id: u64,
    pub last_scan_path: Option<PathBuf>,
    pub sidebar_expanded: bool,
    pub focus_handle: FocusHandle,
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, initial_path: Option<PathBuf>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let is_admin = platform::is_admin();
        let mut view = Self {
            drives: list_drives(),
            is_admin,
            tree: None,
            tree_revision: 0,
            focus: 0,
            hovered: None,
            hover_pos: None,
            selected: None,
            view_mode: ViewMode::Treemap,
            scan_mode: if is_admin {
                ScanMode::Auto
            } else {
                ScanMode::Standard
            },
            scan_state: ScanState::Idle,
            scan_cancel: None,
            confirm_delete: None,
            deleting: false,
            toast: None,
            next_toast_id: 1,
            scan_id: 0,
            chart_state: Rc::new(RefCell::new(ChartState::default())),
            sunburst_anim: None,
            treemap_anim: None,
            next_anim_id: 0,
            last_scan_path: None,
            // Expanded by default takes too much space; start as a compact rail.
            sidebar_expanded: false,
            focus_handle,
        };
        if let Some(path) = initial_path
            && path.is_dir()
        {
            view.start_scan(path, cx);
        }
        view
    }

    pub fn is_scanning(&self) -> bool {
        matches!(self.scan_state, ScanState::Scanning { .. })
    }

    pub fn show_toast(&mut self, text: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toast = Some(Toast {
            id,
            text: text.into(),
            is_error,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = this.update(cx, |view, cx| {
                if view.toast.as_ref().is_some_and(|t| t.id == id) {
                    view.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        if self.toast.take().is_some() {
            cx.notify();
        }
    }

    pub fn refresh_drives(&mut self, cx: &mut Context<Self>) {
        self.drives = list_drives();
        cx.notify();
    }

    pub fn sidebar_width(&self) -> f32 {
        if self.sidebar_expanded {
            SIDEBAR_W
        } else {
            SIDEBAR_COLLAPSED_W
        }
    }

    pub fn set_sidebar_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if self.sidebar_expanded != expanded {
            self.sidebar_expanded = expanded;
            cx.notify();
        }
    }

    pub fn start_scan(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !path.is_dir() {
            self.show_toast(format!("{} 不是文件夹", path.display()), true, cx);
            return;
        }
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.last_scan_path = Some(path.clone());
        self.hovered = None;
        self.hover_pos = None;
        self.selected = None;
        self.confirm_delete = None;
        self.scan_state = ScanState::Scanning {
            root: path.clone(),
            mode: self.scan_mode,
            files: 0,
            dirs: 0,
            bytes: 0,
            errors: 0,
            current: String::new(),
            started: Instant::now(),
        };
        let handle = ScanHandle::spawn(path, self.scan_mode);
        self.scan_cancel = Some(handle.cancel);
        self.scan_id += 1;
        let scan_id = self.scan_id;
        let rx = handle.rx;
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv_async().await {
                let done = matches!(
                    event,
                    ScanEvent::Finished { .. } | ScanEvent::Failed(_) | ScanEvent::Cancelled
                );
                let _ = this.update(cx, |view, cx| {
                    // Ignore events from a superseded scan.
                    if view.scan_id == scan_id {
                        view.handle_scan_event(event, cx);
                    }
                });
                if done {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        if self.is_scanning() {
            return;
        }
        if let Some(path) = self.last_scan_path.clone() {
            self.start_scan(path, cx);
        }
    }

    pub fn cancel_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.scan_cancel {
            cancel.store(true, Ordering::Relaxed);
            self.show_toast("正在取消扫描…", false, cx);
        }
    }

    pub fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = flume::bounded(1);
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title("选择要分析的文件夹")
                .pick_folder();
            let _ = tx.send(picked);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(path)) = rx.recv_async().await {
                let _ = this.update(cx, |view, cx| view.start_scan(path, cx));
            }
        })
        .detach();
    }

    pub fn handle_scan_event(&mut self, event: ScanEvent, cx: &mut Context<Self>) {
        match event {
            ScanEvent::Started { mode, root } => {
                self.scan_state = ScanState::Scanning {
                    root,
                    mode,
                    files: 0,
                    dirs: 0,
                    bytes: 0,
                    errors: 0,
                    current: String::new(),
                    started: Instant::now(),
                };
                cx.notify();
            }
            ScanEvent::Progress {
                files,
                dirs,
                bytes,
                errors,
                current,
            } => {
                if let ScanState::Scanning {
                    files: f,
                    dirs: d,
                    bytes: b,
                    errors: e,
                    current: c,
                    ..
                } = &mut self.scan_state
                {
                    *f = files;
                    *d = dirs;
                    *b = bytes;
                    *e = errors;
                    *c = current;
                    cx.notify();
                }
            }
            ScanEvent::Notice(text) => {
                self.show_toast(text, false, cx);
            }
            ScanEvent::Finished {
                tree,
                mode,
                elapsed,
            } => {
                self.tree = Some(Arc::new(tree));
                self.tree_revision += 1;
                self.focus = 0;
                self.hovered = None;
                self.hover_pos = None;
                self.selected = None;
                self.scan_cancel = None;
                self.scan_state = ScanState::Finished { mode, elapsed };
                *self.chart_state.borrow_mut() = ChartState::default();
                self.sunburst_anim = None;
                self.treemap_anim = None;
                cx.notify();
            }
            ScanEvent::Failed(message) => {
                self.scan_cancel = None;
                self.scan_state = ScanState::Failed(message.clone());
                self.show_toast(format!("扫描失败：{message}"), true, cx);
            }
            ScanEvent::Cancelled => {
                self.scan_cancel = None;
                self.scan_state = ScanState::Cancelled;
                self.show_toast("已取消扫描", false, cx);
            }
        }
    }

    pub fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if self.view_mode != mode {
            self.view_mode = mode;
            cx.notify();
        }
    }

    pub fn toggle_mft_mode(&mut self, cx: &mut Context<Self>) {
        self.scan_mode = if self.scan_mode == ScanMode::Standard {
            ScanMode::MftFast
        } else {
            ScanMode::Standard
        };
        let mut warning = None;
        if self.scan_mode == ScanMode::MftFast {
            let check_path = self
                .last_scan_path
                .clone()
                .or_else(|| self.drives.first().map(|d| d.root.clone()));
            if let Some(path) = check_path
                && let Err(reason) = crate::scan::mft::can_use_mft(&path)
            {
                warning = Some(format!(
                    "快速扫描不可用：{reason}（扫描时将自动回退标准模式）"
                ));
            }
        }
        if let Some(text) = warning {
            self.show_toast(text, false, cx);
        } else {
            cx.notify();
        }
    }

    /// Drill into a directory node (breadcrumb, details list, chart click).
    pub fn focus_node(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        if tree.nodes.get(node_id as usize).is_some_and(|n| n.is_dir()) {
            self.focus = node_id;
            self.selected = Some(node_id);
            self.hovered = None;
            cx.notify();
        }
    }

    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        if self.focus == tree.root {
            return;
        }
        if let Some(parent) = tree.node(self.focus).parent {
            self.focus = parent;
            self.selected = Some(parent);
            self.hovered = None;
            cx.notify();
        }
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.selected.take().is_some() {
            cx.notify();
        }
    }

    pub fn handle_chart_click(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if self.confirm_delete.is_some() {
            return;
        }
        if chart::in_sunburst_center(self, event.position) {
            self.go_up(cx);
            return;
        }
        if let Some(node_id) = chart::node_at(self, event.position) {
            self.click_node(node_id, event.click_count, cx);
        }
    }

    pub fn click_node(&mut self, node_id: NodeId, click_count: usize, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        let Some(node) = tree.nodes.get(node_id as usize) else {
            return;
        };
        let is_dir = node.is_dir();
        if !is_dir && click_count >= 2 {
            let path = tree.path_of(node_id);
            platform::reveal_in_explorer(&path, false);
            self.selected = Some(node_id);
            cx.notify();
            return;
        }
        self.selected = Some(node_id);
        if is_dir {
            self.focus = node_id;
            self.hovered = None;
        }
        cx.notify();
    }

    pub fn reveal_selected(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let Some(node_id) = self.selected else {
            return;
        };
        let path = tree.path_of(node_id);
        platform::reveal_in_explorer(&path, tree.node(node_id).is_dir());
        cx.notify();
    }

    pub fn request_delete_selected(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let Some(node_id) = self.selected else {
            return;
        };
        if node_id == tree.root {
            return;
        }
        self.confirm_delete = Some(node_id);
        cx.notify();
    }

    pub fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        if !self.deleting && self.confirm_delete.take().is_some() {
            cx.notify();
        }
    }

    pub fn execute_delete(&mut self, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        let Some(node_id) = self.confirm_delete.take() else {
            return;
        };
        let Some(tree) = self.tree.clone() else {
            return;
        };
        if node_id == tree.root || tree.nodes.get(node_id as usize).is_none() {
            return;
        }
        let parent_before = tree.node(node_id).parent;
        let path = tree.path_of(node_id);
        self.deleting = true;
        cx.notify();
        let (tx, rx) = flume::bounded(1);
        std::thread::spawn(move || {
            let result = platform::delete_to_recycle_bin(&path);
            let _ = tx.send(result);
        });
        cx.spawn(async move |this, cx| {
            let result = rx.recv_async().await;
            let _ = this.update(cx, |view, cx| {
                view.deleting = false;
                match result {
                    Ok(Ok(())) => view.after_deleted(node_id, parent_before, cx),
                    Ok(Err(err)) => view.show_toast(format!("删除失败：{err}"), true, cx),
                    Err(_) => cx.notify(),
                }
            });
        })
        .detach();
    }

    fn after_deleted(
        &mut self,
        node_id: NodeId,
        parent_before: Option<NodeId>,
        cx: &mut Context<Self>,
    ) {
        let Some(tree_arc) = self.tree.as_mut() else {
            return;
        };
        let tree = Arc::make_mut(tree_arc);
        let name = tree.node(node_id).name.to_string();
        let Some(info) = tree.remove_subtree(node_id) else {
            cx.notify();
            return;
        };
        if !tree.is_ancestor(tree.root, self.focus) {
            self.focus = parent_before.unwrap_or(tree.root);
        }
        if self
            .selected
            .is_some_and(|s| !tree.is_ancestor(tree.root, s))
        {
            self.selected = None;
        }
        if self
            .hovered
            .is_some_and(|h| !tree.is_ancestor(tree.root, h))
        {
            self.hovered = None;
            self.hover_pos = None;
        }
        self.tree_revision += 1;
        *self.chart_state.borrow_mut() = ChartState::default();
        self.sunburst_anim = None;
        self.treemap_anim = None;
        self.show_toast(
            format!("已移入回收站：{name}（{}）", format_bytes(info.size)),
            false,
            cx,
        );
    }

    pub fn relaunch_as_admin(&mut self, cx: &mut Context<Self>) {
        match platform::relaunch_as_admin() {
            Ok(()) => cx.quit(),
            Err(err) => self.show_toast(err, true, cx),
        }
    }

    pub fn handle_drop(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let Some(path) = paths.0.first().cloned() else {
            return;
        };
        let path = if path.is_file() {
            path.parent().map(|p| p.to_path_buf()).unwrap_or(path)
        } else {
            path
        };
        self.start_scan(path, cx);
    }

    pub fn handle_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "backspace" | "left" => {
                if self.confirm_delete.is_none() {
                    self.go_up(cx);
                }
            }
            "escape" => {
                if self.confirm_delete.is_some() {
                    self.cancel_delete(cx);
                } else if self.is_scanning() {
                    self.cancel_scan(cx);
                } else if self.selected.is_some() {
                    self.clear_selection(cx);
                }
            }
            _ => {}
        }
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let show_details = self.selected.is_some() && self.tree.is_some();
        let chart_w = (f32::from(viewport.width)
            - self.sidebar_width()
            - if show_details { DETAILS_W } else { 0.0 })
        .max(1.0);
        let chart_h = (f32::from(viewport.height) - TOOLBAR_H - STATUS_H).max(1.0);
        if let Some(anim_id) = chart::ensure_layout(self, chart_w, chart_h) {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    let done = this
                        .update(cx, |view, cx| {
                            let sunburst =
                                view.sunburst_anim.as_ref().is_some_and(|a| a.id == anim_id);
                            let treemap =
                                view.treemap_anim.as_ref().is_some_and(|a| a.id == anim_id);
                            if !sunburst && !treemap {
                                return true;
                            }
                            let finished = (sunburst
                                && view.sunburst_anim.as_ref().is_some_and(|a| {
                                    a.start.elapsed() >= chart::SUNBURST_ANIM_DURATION
                                }))
                                || (treemap
                                    && view.treemap_anim.as_ref().is_some_and(|a| {
                                        a.start.elapsed() >= chart::TREEMAP_ANIM_DURATION
                                    }));
                            if finished {
                                if sunburst {
                                    view.sunburst_anim = None;
                                }
                                if treemap {
                                    view.treemap_anim = None;
                                }
                                cx.notify();
                                true
                            } else {
                                cx.notify();
                                false
                            }
                        })
                        .unwrap_or(true);
                    if done {
                        break;
                    }
                }
            })
            .detach();
        }

        let toolbar_el = toolbar::render_toolbar(self, cx);
        let sidebar_el = sidebar::render_sidebar(self, cx);
        let chart_el = chart::render_chart(self, cx, chart_w, chart_h);
        let status_el = status_bar::render_status_bar(self, cx);

        let mut root = div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(bg_main())
            .text_color(text_primary())
            .font_family("Microsoft YaHei UI")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _window, cx| {
                view.handle_key_down(event, cx);
            }))
            .on_drop(cx.listener(|view, paths: &ExternalPaths, _window, cx| {
                view.handle_drop(paths, cx);
            }))
            .child(toolbar_el)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(sidebar_el)
                    .child(chart_el)
                    .when(show_details, |el| {
                        el.child(details::render_details(self, cx))
                    }),
            )
            .child(status_el);

        if self.confirm_delete.is_some() {
            root = root.child(dialog::render_confirm_delete(self, cx));
        }
        if self.toast.is_some() {
            root = root.child(dialog::render_toast(self, cx));
        }
        root
    }
}
