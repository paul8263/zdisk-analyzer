use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    Context, ExternalPaths, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Render, Window, div,
};

use crate::analysis::duplicates::{self, DuplicateEvent, DuplicateGroup, DuplicatePhase};
use crate::analysis::large_files::{self, LargeFilesResult, LargeSort};
use crate::i18n::{self, Lang, LanguagePref};
use crate::platform;
use crate::scan::basket::{DeleteBasket, MarkResult, MarkState, MarkedItem, normalize_key};
use crate::scan::drives::{DriveInfo, list_drives};
use crate::scan::tree::{NodeId, Tree};
use crate::scan::{ScanEvent, ScanHandle, ScanMode};
use crate::ui::chart::{self, ChartState};
use crate::ui::{
    BASKET_DOCK_H, BASKET_H, BASKET_MIN_H, CHART_MIN_H, DETAILS_W, SIDEBAR_COLLAPSED_W, SIDEBAR_W,
    STATUS_H, TITLEBAR_H, TOOLBAR_H, analysis, basket, bg_main, details, dialog, sidebar,
    status_bar, text_primary, titlebar, toolbar,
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
pub enum DuplicateState {
    Idle,
    Running {
        phase: DuplicatePhase,
        files_done: u64,
        files_total: u64,
        bytes_hashed: u64,
        current: String,
        started: Instant,
    },
    Ready {
        revision: u64,
        scope: NodeId,
        min_size: u64,
        groups: Vec<DuplicateGroup>,
        skipped: u64,
        elapsed: Duration,
    },
    Failed(String),
    Cancelled,
}

#[derive(Clone, Copy, Debug)]
pub struct ChartContextMenu {
    pub node_id: NodeId,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub is_error: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasketSort {
    Default,
    SizeDesc,
    SizeAsc,
    Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailChildSort {
    Size,
    Name,
    Modified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasketFilter {
    All,
    Failed,
    Missing,
    Ready,
}

#[derive(Clone, Copy, Debug)]
struct BasketResize {
    start_y: f32,
    start_height: f32,
}

pub struct AppView {
    pub drives: Vec<DriveInfo>,
    pub is_admin: bool,
    pub tree: Option<Arc<Tree>>,
    pub tree_revision: u64,
    pub focus: NodeId,
    focus_history: Vec<NodeId>,
    focus_history_index: usize,
    pub hovered: Option<NodeId>,
    /// Node highlighted from the details panel (no chart tooltip).
    pub detail_hovered: Option<NodeId>,
    /// Node highlighted from the delete basket list (no chart tooltip).
    pub basket_hovered: Option<NodeId>,
    pub detail_children_expanded: bool,
    pub detail_children_sort: DetailChildSort,
    detail_children_node: Option<NodeId>,
    /// Cursor position in chart-local coordinates while hovering a tile.
    pub hover_pos: Option<(f32, f32)>,
    pub selected: Option<NodeId>,
    pub view_mode: ViewMode,
    last_chart_mode: ViewMode,
    /// Maximum number of rings shown by the sunburst view (1..=5).
    pub sunburst_rings: u32,
    pub large_files_scope_whole: bool,
    pub large_files_min_size: u64,
    pub large_files_sort: LargeSort,
    pub(crate) large_files_cache: RefCell<Option<LargeFilesResult>>,
    large_files_pending: RefCell<Option<(u64, NodeId, u64)>>,
    pub duplicate_scope_whole: bool,
    pub duplicate_min_size: u64,
    pub duplicate_state: DuplicateState,
    duplicate_cancel: Option<Arc<AtomicBool>>,
    duplicate_scan_id: u64,
    pub duplicate_expanded: HashSet<usize>,
    pub analysis_query: String,
    pub analysis_search_focus: bool,
    pub scan_mode: ScanMode,
    pub scan_state: ScanState,
    pub scan_cancel: Option<Arc<AtomicBool>>,
    pub basket: DeleteBasket,
    pub basket_open: bool,
    pub basket_height: f32,
    pub basket_highlight: Option<String>,
    pub basket_query: String,
    pub basket_search_focus: bool,
    pub basket_sort: BasketSort,
    pub basket_filter: BasketFilter,
    basket_resize: Option<BasketResize>,
    pub marked_nodes: Rc<HashSet<NodeId>>,
    pub confirm_delete_all: bool,
    pub confirm_mark_children: Option<NodeId>,
    pub show_about: bool,
    pub language_pref: LanguagePref,
    pub lang: Lang,
    pub language_menu_open: bool,
    pub context_menu: Option<ChartContextMenu>,
    pub relaunching: bool,
    pub deleting: bool,
    pub delete_retry_mode: bool,
    pub delete_done: usize,
    pub delete_total: usize,
    pub delete_success: usize,
    pub delete_failure: usize,
    pub delete_bytes: u64,
    pub toast: Option<Toast>,
    next_toast_id: u64,
    next_highlight_id: u64,
    scan_id: u64,
    pub chart_state: Rc<RefCell<ChartState>>,
    pub details_insights: RefCell<details::InsightsStore>,
    details_pending: RefCell<Option<(u64, NodeId)>>,
    pub sunburst_anim: Option<chart::SunburstAnim>,
    pub treemap_anim: Option<chart::TreemapAnim>,
    pub selection_anim: Option<chart::SelectionAnim>,
    last_selected: Option<NodeId>,
    pub last_scan_path: Option<PathBuf>,
    pub sidebar_expanded: bool,
    pub focus_handle: FocusHandle,
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, initial_path: Option<PathBuf>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let is_admin = platform::is_admin();
        let language_pref = i18n::load_pref();
        let lang = i18n::resolve_pref(language_pref);
        i18n::set_lang(lang);
        let mut view = Self {
            drives: list_drives(),
            is_admin,
            tree: None,
            tree_revision: 0,
            focus: 0,
            focus_history: Vec::new(),
            focus_history_index: 0,
            hovered: None,
            detail_hovered: None,
            basket_hovered: None,
            detail_children_expanded: false,
            detail_children_sort: DetailChildSort::Size,
            detail_children_node: None,
            hover_pos: None,
            selected: None,
            view_mode: ViewMode::Sunburst,
            last_chart_mode: ViewMode::Sunburst,
            sunburst_rings: crate::viz::sunburst::DEFAULT_RINGS,
            large_files_scope_whole: false,
            large_files_min_size: 1024 * 1024,
            large_files_sort: LargeSort::Size,
            large_files_cache: RefCell::new(None),
            large_files_pending: RefCell::new(None),
            duplicate_scope_whole: true,
            duplicate_min_size: 1024 * 1024,
            duplicate_state: DuplicateState::Idle,
            duplicate_cancel: None,
            duplicate_scan_id: 0,
            duplicate_expanded: HashSet::new(),
            analysis_query: String::new(),
            analysis_search_focus: false,
            scan_mode: if is_admin {
                ScanMode::Auto
            } else {
                ScanMode::Standard
            },
            scan_state: ScanState::Idle,
            scan_cancel: None,
            basket: DeleteBasket::default(),
            basket_open: false,
            basket_height: BASKET_H,
            basket_highlight: None,
            basket_query: String::new(),
            basket_search_focus: false,
            basket_sort: BasketSort::Default,
            basket_filter: BasketFilter::All,
            basket_resize: None,
            marked_nodes: Rc::new(HashSet::new()),
            confirm_delete_all: false,
            confirm_mark_children: None,
            show_about: false,
            language_pref,
            lang,
            language_menu_open: false,
            context_menu: None,
            relaunching: false,
            deleting: false,
            delete_retry_mode: false,
            delete_done: 0,
            delete_total: 0,
            delete_success: 0,
            delete_failure: 0,
            delete_bytes: 0,
            toast: None,
            next_toast_id: 1,
            next_highlight_id: 0,
            scan_id: 0,
            chart_state: Rc::new(RefCell::new(ChartState::default())),
            details_insights: RefCell::new(details::InsightsStore::default()),
            details_pending: RefCell::new(None),
            sunburst_anim: None,
            treemap_anim: None,
            selection_anim: None,
            last_selected: None,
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
        if self.deleting {
            return;
        }
        if !path.is_dir() {
            self.show_toast(
                i18n::tr_string(
                    format!("{} 不是文件夹", path.display()),
                    format!("{} is not a folder", path.display()),
                ),
                true,
                cx,
            );
            return;
        }
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.last_scan_path = Some(path.clone());
        self.hovered = None;
        self.detail_hovered = None;
        self.basket_hovered = None;
        self.hover_pos = None;
        self.selected = None;
        self.context_menu = None;
        self.selection_anim = None;
        self.last_selected = None;
        self.analysis_search_focus = false;
        if let Some(cancel) = self.duplicate_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.duplicate_scan_id += 1;
        self.duplicate_state = DuplicateState::Idle;
        self.duplicate_expanded.clear();
        self.confirm_delete_all = false;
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
            self.show_toast(i18n::tr("正在取消扫描…", "Cancelling scan…"), false, cx);
        }
    }

    pub fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = flume::bounded(1);
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title(i18n::tr("选择要分析的文件夹", "Choose a folder to analyze"))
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
                self.focus_history.clear();
                self.focus_history.push(0);
                self.focus_history_index = 0;
                self.hovered = None;
                self.detail_hovered = None;
                self.basket_hovered = None;
                self.hover_pos = None;
                self.selected = None;
                self.scan_cancel = None;
                self.scan_state = ScanState::Finished { mode, elapsed };
                *self.chart_state.borrow_mut() = ChartState::default();
                self.sunburst_anim = None;
                self.treemap_anim = None;
                self.selection_anim = None;
                self.last_selected = None;
                if let Some(cancel) = self.duplicate_cancel.take() {
                    cancel.store(true, Ordering::Relaxed);
                }
                self.duplicate_scan_id += 1;
                self.duplicate_state = DuplicateState::Idle;
                self.duplicate_expanded.clear();
                self.analysis_search_focus = false;
                if let Some(tree) = self.tree.clone() {
                    self.basket.rematch(&tree);
                }
                self.rebuild_marked_nodes();
                if self.basket.is_empty() {
                    self.basket_open = false;
                }
                cx.notify();
            }
            ScanEvent::Failed(message) => {
                self.scan_cancel = None;
                self.scan_state = ScanState::Failed(message.clone());
                self.show_toast(
                    i18n::tr_string(
                        format!("扫描失败：{message}"),
                        format!("Scan failed: {message}"),
                    ),
                    true,
                    cx,
                );
            }
            ScanEvent::Cancelled => {
                self.scan_cancel = None;
                self.scan_state = ScanState::Cancelled;
                self.show_toast(i18n::tr("已取消扫描", "Scan cancelled"), false, cx);
            }
        }
    }

    pub fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if self.view_mode != mode {
            self.view_mode = mode;
            if mode.is_chart() {
                self.last_chart_mode = mode;
            }
            self.context_menu = None;
            self.analysis_search_focus = false;
            self.analysis_query.clear();
            self.hovered = None;
            self.hover_pos = None;
            if mode == ViewMode::Duplicates && self.tree.is_some() {
                let tree = self.tree.clone();
                let scope = if self.duplicate_scope_whole {
                    tree.as_ref().map(|tree| tree.root).unwrap_or(0)
                } else {
                    self.focus
                };
                let up_to_date = matches!(
                    &self.duplicate_state,
                    DuplicateState::Ready { revision, scope: ready_scope, min_size, .. }
                        if *revision == self.tree_revision
                            && *ready_scope == scope
                            && *min_size == self.duplicate_min_size
                );
                let running = matches!(self.duplicate_state, DuplicateState::Running { .. });
                if !up_to_date && !running {
                    self.start_duplicate_scan(cx);
                }
            }
            cx.notify();
        }
    }

    pub fn set_large_files_scope_whole(&mut self, whole: bool, cx: &mut Context<Self>) {
        if self.large_files_scope_whole != whole {
            self.large_files_scope_whole = whole;
            cx.notify();
        }
    }

    pub fn set_large_files_min_size(&mut self, min_size: u64, cx: &mut Context<Self>) {
        if self.large_files_min_size != min_size {
            self.large_files_min_size = min_size;
            cx.notify();
        }
    }

    pub fn set_large_files_sort(&mut self, sort: LargeSort, cx: &mut Context<Self>) {
        if self.large_files_sort != sort {
            self.large_files_sort = sort;
            cx.notify();
        }
    }

    pub fn set_duplicate_scope_whole(&mut self, whole: bool, cx: &mut Context<Self>) {
        if self.duplicate_scope_whole != whole {
            self.duplicate_scope_whole = whole;
            self.duplicate_expanded.clear();
            if self.view_mode == ViewMode::Duplicates {
                self.start_duplicate_scan(cx);
            } else {
                self.duplicate_state = DuplicateState::Idle;
                cx.notify();
            }
        }
    }

    pub fn set_duplicate_min_size(&mut self, min_size: u64, cx: &mut Context<Self>) {
        if self.duplicate_min_size != min_size {
            self.duplicate_min_size = min_size;
            self.duplicate_expanded.clear();
            if self.view_mode == ViewMode::Duplicates {
                self.start_duplicate_scan(cx);
            } else {
                self.duplicate_state = DuplicateState::Idle;
                cx.notify();
            }
        }
    }

    pub fn set_analysis_search_focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.analysis_search_focus != focused {
            self.analysis_search_focus = focused;
            cx.notify();
        }
    }

    pub fn clear_analysis_query(&mut self, cx: &mut Context<Self>) {
        if !self.analysis_query.is_empty() {
            self.analysis_query.clear();
            cx.notify();
        }
    }

    fn ensure_large_files(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            self.large_files_cache.borrow_mut().take();
            *self.large_files_pending.borrow_mut() = None;
            return;
        };
        let revision = self.tree_revision;
        let scope = if self.large_files_scope_whole {
            tree.root
        } else {
            self.focus
        };
        let min_size = self.large_files_min_size;
        if self
            .large_files_cache
            .borrow()
            .as_ref()
            .is_some_and(|result| {
                result.revision == revision && result.scope == scope && result.min_size == min_size
            })
        {
            *self.large_files_pending.borrow_mut() = None;
            return;
        }
        if *self.large_files_pending.borrow() == Some((revision, scope, min_size)) {
            return;
        }
        *self.large_files_pending.borrow_mut() = Some((revision, scope, min_size));
        let (tx, rx) = flume::bounded(1);
        std::thread::spawn(move || {
            let result = large_files::collect_large_files(&tree, revision, scope, min_size, 1000);
            let _ = tx.send(result);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(result) = rx.recv_async().await {
                let _ = this.update(cx, |view, cx| {
                    {
                        let mut pending = view.large_files_pending.borrow_mut();
                        if *pending == Some((revision, scope, min_size)) {
                            *pending = None;
                        }
                    }
                    if view.tree_revision == revision {
                        *view.large_files_cache.borrow_mut() = Some(result);
                        if view.view_mode == ViewMode::LargeFiles {
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub fn start_duplicate_scan(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        if let Some(cancel) = self.duplicate_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.duplicate_scan_id += 1;
        let scan_id = self.duplicate_scan_id;
        let revision = self.tree_revision;
        let scope = if self.duplicate_scope_whole {
            tree.root
        } else {
            self.focus
        };
        let min_size = self.duplicate_min_size;
        self.duplicate_expanded.clear();
        self.duplicate_state = DuplicateState::Running {
            phase: DuplicatePhase::Collecting,
            files_done: 0,
            files_total: 0,
            bytes_hashed: 0,
            current: String::new(),
            started: Instant::now(),
        };
        let handle = duplicates::spawn(tree, scope, min_size);
        self.duplicate_cancel = Some(handle.cancel);
        let rx = handle.rx;
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv_async().await {
                let done = matches!(
                    event,
                    DuplicateEvent::Finished { .. }
                        | DuplicateEvent::Failed(_)
                        | DuplicateEvent::Cancelled
                );
                let _ = this.update(cx, |view, cx| {
                    if view.duplicate_scan_id == scan_id {
                        view.handle_duplicate_event(revision, scope, min_size, event, cx);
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

    fn handle_duplicate_event(
        &mut self,
        revision: u64,
        scope: NodeId,
        min_size: u64,
        event: DuplicateEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            DuplicateEvent::Progress {
                phase,
                files_done,
                files_total,
                bytes_hashed,
                current,
            } => {
                if let DuplicateState::Running {
                    phase: state_phase,
                    files_done: state_done,
                    files_total: state_total,
                    bytes_hashed: state_bytes,
                    current: state_current,
                    ..
                } = &mut self.duplicate_state
                {
                    *state_phase = phase;
                    *state_done = files_done;
                    *state_total = files_total;
                    *state_bytes = bytes_hashed;
                    *state_current = current;
                    cx.notify();
                }
            }
            DuplicateEvent::Finished {
                groups,
                skipped,
                elapsed,
            } => {
                self.duplicate_cancel = None;
                self.duplicate_state = DuplicateState::Ready {
                    revision,
                    scope,
                    min_size,
                    groups,
                    skipped,
                    elapsed,
                };
                self.duplicate_expanded.clear();
                cx.notify();
            }
            DuplicateEvent::Failed(message) => {
                self.duplicate_cancel = None;
                self.duplicate_state = DuplicateState::Failed(message);
                cx.notify();
            }
            DuplicateEvent::Cancelled => {
                self.duplicate_cancel = None;
                self.duplicate_state = DuplicateState::Cancelled;
                cx.notify();
            }
        }
    }

    pub fn cancel_duplicate_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.duplicate_cancel {
            cancel.store(true, Ordering::Relaxed);
            self.show_toast(
                i18n::tr("正在取消重复文件检测…", "Cancelling duplicate scan…"),
                false,
                cx,
            );
        }
    }

    pub fn select_node(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        if node_id == self.focus {
            return;
        }
        self.analysis_search_focus = false;
        if self.selected != Some(node_id) {
            self.selected = Some(node_id);
            self.detail_hovered = None;
            self.basket_hovered = None;
            self.hovered = None;
            self.hover_pos = None;
            self.context_menu = None;
            cx.notify();
        }
    }

    pub fn analysis_click_node(
        &mut self,
        node_id: NodeId,
        click_count: usize,
        cx: &mut Context<Self>,
    ) {
        if click_count >= 2 {
            self.reveal_node(node_id, cx);
        } else {
            self.select_node(node_id, cx);
        }
    }

    pub fn open_context_menu_for_node(
        &mut self,
        node_id: NodeId,
        x: f32,
        y: f32,
        cx: &mut Context<Self>,
    ) {
        if self.confirm_delete_all || self.show_about || self.deleting {
            return;
        }
        self.analysis_search_focus = false;
        self.selected = Some(node_id);
        self.detail_hovered = None;
        self.basket_hovered = None;
        self.hovered = None;
        self.hover_pos = None;
        self.context_menu = Some(ChartContextMenu { node_id, x, y });
        cx.notify();
    }

    pub fn toggle_detail_children_expanded(&mut self, cx: &mut Context<Self>) {
        self.detail_children_expanded = !self.detail_children_expanded;
        cx.notify();
    }

    pub fn set_detail_children_sort(&mut self, sort: DetailChildSort, cx: &mut Context<Self>) {
        if self.detail_children_sort != sort {
            self.detail_children_sort = sort;
            cx.notify();
        }
    }

    /// Locate a node in the chart: keep the current focus when the node is
    /// already visible, otherwise switch to its parent directory. In list views
    /// this simply selects the node without switching views.
    pub fn locate_node_in_chart(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        if !self.view_mode.is_chart() {
            self.select_node(node_id, cx);
            return;
        }
        let Some(tree) = self.tree.clone() else {
            return;
        };
        if tree.nodes.get(node_id as usize).is_none() {
            return;
        }
        self.hovered = None;
        self.hover_pos = None;
        self.detail_hovered = None;
        self.basket_hovered = None;
        self.context_menu = None;
        if chart::is_node_visible(self, node_id) {
            self.selected = Some(node_id);
            cx.notify();
            return;
        }
        if node_id == tree.root {
            self.focus = tree.root;
            self.record_focus(tree.root);
            self.clear_selection_for_focus_change();
        } else {
            let parent = tree.node(node_id).parent.unwrap_or(tree.root);
            self.focus = parent;
            self.record_focus(parent);
            self.selected = Some(node_id);
            self.selection_anim = None;
            self.last_selected = None;
        }
        cx.notify();
    }

    pub fn show_node_in_chart(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        if tree.nodes.get(node_id as usize).is_none() {
            return;
        }
        self.view_mode = self.last_chart_mode;
        self.context_menu = None;
        self.analysis_search_focus = false;
        self.analysis_query.clear();
        self.hovered = None;
        self.hover_pos = None;
        self.detail_hovered = None;
        self.basket_hovered = None;
        if node_id == tree.root {
            self.focus = tree.root;
            self.record_focus(tree.root);
            self.clear_selection_for_focus_change();
        } else {
            let parent = tree.node(node_id).parent.unwrap_or(tree.root);
            self.focus = parent;
            self.record_focus(parent);
            self.selected = if node_id == parent {
                None
            } else {
                Some(node_id)
            };
            self.selection_anim = None;
            self.last_selected = None;
        }
        cx.notify();
    }

    pub fn toggle_duplicate_group(&mut self, group_index: usize, cx: &mut Context<Self>) {
        if !self.duplicate_expanded.remove(&group_index) {
            self.duplicate_expanded.insert(group_index);
        }
        cx.notify();
    }

    pub fn duplicate_keep_earliest(&mut self, group_index: usize, cx: &mut Context<Self>) {
        let keep = match &self.duplicate_state {
            DuplicateState::Ready { groups, .. } => groups.get(group_index).and_then(|group| {
                group
                    .files
                    .iter()
                    .min_by_key(|file| (file.modified.unwrap_or(u64::MAX), file.node_id))
                    .map(|file| file.node_id)
            }),
            _ => None,
        };
        if let Some(keep) = keep {
            self.duplicate_mark_others(group_index, keep, cx);
        }
    }

    pub fn duplicate_keep_shortest(&mut self, group_index: usize, cx: &mut Context<Self>) {
        let keep = match &self.duplicate_state {
            DuplicateState::Ready { groups, .. } => groups.get(group_index).and_then(|group| {
                group
                    .files
                    .iter()
                    .min_by_key(|file| (file.path.to_string_lossy().len(), file.node_id))
                    .map(|file| file.node_id)
            }),
            _ => None,
        };
        if let Some(keep) = keep {
            self.duplicate_mark_others(group_index, keep, cx);
        }
    }

    fn duplicate_mark_others(
        &mut self,
        group_index: usize,
        keep_node: NodeId,
        cx: &mut Context<Self>,
    ) {
        let files = match &self.duplicate_state {
            DuplicateState::Ready { groups, .. } => groups
                .get(group_index)
                .map(|group| {
                    group
                        .files
                        .iter()
                        .map(|file| file.node_id)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        for node_id in files {
            if node_id == keep_node || self.marked_nodes.contains(&node_id) {
                continue;
            }
            self.toggle_mark_node(node_id, cx);
        }
        cx.notify();
    }

    pub fn set_sunburst_rings(&mut self, rings: u32, cx: &mut Context<Self>) {
        let rings = rings.clamp(
            crate::viz::sunburst::MIN_RINGS,
            crate::viz::sunburst::MAX_RINGS,
        );
        if self.sunburst_rings != rings {
            self.sunburst_rings = rings;
            self.hovered = None;
            self.detail_hovered = None;
            self.hover_pos = None;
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
                warning = Some(i18n::tr_string(
                    format!("快速扫描不可用：{reason}（扫描时将自动回退标准模式）"),
                    format!("Fast scan unavailable: {reason} (falls back to standard mode when scanning)"),
                ));
            }
        }
        if let Some(text) = warning {
            self.show_toast(text, false, cx);
        } else {
            cx.notify();
        }
    }

    fn record_focus(&mut self, node_id: NodeId) {
        if self.focus_history.get(self.focus_history_index) == Some(&node_id) {
            return;
        }
        if let Some(pos) = self.focus_history[..=self.focus_history_index]
            .iter()
            .rposition(|&id| id == node_id)
        {
            self.focus_history.truncate(pos + 1);
            self.focus_history_index = pos;
            return;
        }
        self.focus_history.truncate(self.focus_history_index + 1);
        self.focus_history.push(node_id);
        self.focus_history_index = self.focus_history.len() - 1;
    }

    fn find_valid_history(&self, start: isize, step: isize) -> Option<usize> {
        let tree = self.tree.as_ref()?;
        let mut index = start;
        while index >= 0 && (index as usize) < self.focus_history.len() {
            let id = self.focus_history[index as usize];
            if tree.nodes.get(id as usize).is_some_and(|n| n.is_dir())
                && tree.is_ancestor(tree.root, id)
            {
                return Some(index as usize);
            }
            index += step;
        }
        None
    }

    fn prune_focus_history(&mut self) {
        let Some(tree) = self.tree.as_ref() else {
            self.focus_history.clear();
            self.focus_history_index = 0;
            return;
        };
        let old_index = self.focus_history_index;
        let mut history = Vec::with_capacity(self.focus_history.len());
        let mut mapped_index = None;
        for (i, id) in self.focus_history.iter().copied().enumerate() {
            let valid = tree.nodes.get(id as usize).is_some_and(|n| n.is_dir())
                && tree.is_ancestor(tree.root, id);
            if valid {
                if i == old_index {
                    mapped_index = Some(history.len());
                }
                history.push(id);
            }
        }
        if history.is_empty() {
            history.push(tree.root);
        }
        let index = mapped_index
            .or_else(|| history.iter().position(|&id| id == self.focus))
            .unwrap_or(history.len() - 1)
            .min(history.len() - 1);
        self.focus_history = history;
        self.focus_history_index = index;
    }

    fn prune_duplicate_state(&mut self) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        if let DuplicateState::Ready {
            revision, groups, ..
        } = &mut self.duplicate_state
        {
            for group in groups.iter_mut() {
                group.files.retain(|file| {
                    tree.nodes.get(file.node_id as usize).is_some()
                        && tree.is_ancestor(tree.root, file.node_id)
                });
                group.reclaimable = group
                    .size
                    .saturating_mul((group.files.len() as u64).saturating_sub(1));
            }
            groups.retain(|group| group.files.len() >= 2);
            *revision = self.tree_revision;
        }
    }

    pub fn can_go_back(&self) -> bool {
        self.focus_history_index > 0
            && self
                .find_valid_history(self.focus_history_index as isize - 1, -1)
                .is_some()
    }

    pub fn can_go_forward(&self) -> bool {
        self.find_valid_history(self.focus_history_index as isize + 1, 1)
            .is_some()
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        if self.focus_history_index == 0 {
            return;
        }
        let Some(index) = self.find_valid_history(self.focus_history_index as isize - 1, -1) else {
            return;
        };
        let id = self.focus_history[index];
        self.focus_history_index = index;
        self.focus = id;
        self.hovered = None;
        self.hover_pos = None;
        self.clear_selection_for_focus_change();
        cx.notify();
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.find_valid_history(self.focus_history_index as isize + 1, 1) else {
            return;
        };
        let id = self.focus_history[index];
        self.focus_history_index = index;
        self.focus = id;
        self.hovered = None;
        self.hover_pos = None;
        self.clear_selection_for_focus_change();
        cx.notify();
    }

    /// Drill into a directory node (breadcrumb, details list, chart click).
    pub fn focus_node(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        if tree.nodes.get(node_id as usize).is_some_and(|n| n.is_dir()) {
            self.focus = node_id;
            self.record_focus(node_id);
            self.hovered = None;
            self.clear_selection_for_focus_change();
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
            self.record_focus(parent);
            self.hovered = None;
            self.clear_selection_for_focus_change();
            cx.notify();
        }
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.detail_hovered = None;
        if self.selected.take().is_some() {
            cx.notify();
        }
    }

    /// After changing the focused directory, the focused node is no longer a
    /// selectable chart item, so drop any selection instantly without a fade.
    fn clear_selection_for_focus_change(&mut self) {
        self.selected = None;
        self.detail_hovered = None;
        self.selection_anim = None;
        self.last_selected = None;
    }

    pub fn set_detail_hover(&mut self, node_id: Option<NodeId>, cx: &mut Context<Self>) {
        if self.detail_hovered != node_id {
            self.detail_hovered = node_id;
            if node_id.is_some() {
                self.hovered = None;
                self.hover_pos = None;
            }
            cx.notify();
        }
    }

    pub fn clear_detail_hover_if(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        if self.detail_hovered == Some(node_id) {
            self.detail_hovered = None;
            cx.notify();
        }
    }

    pub fn set_basket_hover(&mut self, node_id: Option<NodeId>, cx: &mut Context<Self>) {
        if self.basket_hovered != node_id {
            self.basket_hovered = node_id;
            if node_id.is_some() {
                self.hovered = None;
                self.hover_pos = None;
            }
            cx.notify();
        }
    }

    pub fn clear_basket_hover_if(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        if self.basket_hovered == Some(node_id) {
            self.basket_hovered = None;
            cx.notify();
        }
    }

    pub fn handle_chart_click(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.detail_hovered = None;
        self.basket_hovered = None;
        self.context_menu = None;
        if self.confirm_delete_all || self.confirm_mark_children.is_some() || self.show_about {
            return;
        }
        if chart::in_sunburst_center(self, event.position) {
            self.go_up(cx);
            return;
        }
        let Some(hit) = chart::click_at(self, event.position) else {
            return;
        };
        let Some(tree) = self.tree.clone() else {
            return;
        };
        let Some(node) = tree.nodes.get(hit.node_id as usize) else {
            return;
        };
        if !node.is_dir() {
            if event.click_count >= 2 {
                let path = tree.path_of(hit.node_id);
                platform::reveal_in_explorer(&path, false);
            }
            self.selected = Some(hit.node_id);
            cx.notify();
            return;
        }
        let already_selected = self.selected == Some(hit.node_id);
        let drill = already_selected
            && (hit.kind == chart::ChartClickKind::SunburstSector
                || hit.kind == chart::ChartClickKind::TreemapHeader
                || event.click_count >= 2);
        if drill {
            self.focus = hit.node_id;
            self.record_focus(hit.node_id);
            self.hovered = None;
            self.clear_selection_for_focus_change();
        } else {
            self.selected = Some(hit.node_id);
        }
        cx.notify();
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
            self.detail_hovered = None;
            cx.notify();
            return;
        }
        if is_dir {
            self.focus = node_id;
            self.record_focus(node_id);
            self.hovered = None;
            self.clear_selection_for_focus_change();
        } else {
            self.selected = Some(node_id);
            self.detail_hovered = None;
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

    pub fn copy_selected_path(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let Some(node_id) = self.selected else {
            return;
        };
        let path = tree.path_of(node_id);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(path.display().to_string()));
        self.show_toast(i18n::tr("已复制路径", "Path copied"), false, cx);
    }

    fn ensure_details_insights(&mut self, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            self.details_insights.borrow_mut().clear();
            *self.details_pending.borrow_mut() = None;
            return;
        };
        let Some(node_id) = self.selected else {
            *self.details_pending.borrow_mut() = None;
            return;
        };
        let Some(node) = tree.nodes.get(node_id as usize) else {
            *self.details_pending.borrow_mut() = None;
            return;
        };
        if !node.is_dir() || node.children.is_empty() {
            *self.details_pending.borrow_mut() = None;
            return;
        }
        let revision = self.tree_revision;
        if self
            .details_insights
            .borrow()
            .get(revision, node_id)
            .is_some()
        {
            *self.details_pending.borrow_mut() = None;
            return;
        }
        if matches!(
            *self.details_pending.borrow(),
            Some((pending_revision, pending_node))
                if pending_revision == revision && pending_node == node_id
        ) {
            return;
        }
        *self.details_pending.borrow_mut() = Some((revision, node_id));
        let (tx, rx) = flume::bounded(1);
        std::thread::spawn(move || {
            let insights = details::compute_insights(&tree, node_id);
            let _ = tx.send(insights);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(insights) = rx.recv_async().await {
                let _ = this.update(cx, |view, cx| {
                    {
                        let mut pending = view.details_pending.borrow_mut();
                        if *pending == Some((revision, node_id)) {
                            *pending = None;
                        }
                    }
                    if view.tree_revision == revision {
                        view.details_insights
                            .borrow_mut()
                            .insert(details::InsightsCache::new(revision, node_id, insights));
                        if view.selected == Some(node_id) {
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub fn open_about(&mut self, cx: &mut Context<Self>) {
        if !self.show_about {
            self.show_about = true;
            self.context_menu = None;
            self.hovered = None;
            self.hover_pos = None;
            self.detail_hovered = None;
            self.basket_hovered = None;
            cx.notify();
        }
    }

    pub fn close_about(&mut self, cx: &mut Context<Self>) {
        if self.show_about {
            self.show_about = false;
            cx.notify();
        }
    }

    pub fn set_language_menu_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.language_menu_open != open {
            self.language_menu_open = open;
            cx.notify();
        }
    }

    pub fn set_language_pref(&mut self, pref: LanguagePref, cx: &mut Context<Self>) {
        self.language_menu_open = false;
        if self.language_pref != pref {
            self.language_pref = pref;
            let lang = i18n::resolve_pref(pref);
            i18n::set_lang(lang);
            self.lang = lang;
            i18n::save_pref(pref);
        }
        cx.notify();
    }

    pub fn set_basket_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.basket_open != open {
            self.basket_open = open;
            self.hovered = None;
            self.basket_hovered = None;
            self.hover_pos = None;
            if !open {
                self.basket_resize = None;
                self.basket_search_focus = false;
            }
            cx.notify();
        }
    }

    pub fn set_basket_search_focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.basket_search_focus != focused {
            self.basket_search_focus = focused;
            cx.notify();
        }
    }

    pub fn clear_basket_query(&mut self, cx: &mut Context<Self>) {
        if !self.basket_query.is_empty() {
            self.basket_query.clear();
            cx.notify();
        }
    }

    pub fn set_basket_sort(&mut self, sort: BasketSort, cx: &mut Context<Self>) {
        if self.basket_sort != sort {
            self.basket_sort = sort;
            cx.notify();
        }
    }

    pub fn set_basket_filter(&mut self, filter: BasketFilter, cx: &mut Context<Self>) {
        if self.basket_filter != filter {
            self.basket_filter = filter;
            cx.notify();
        }
    }

    fn reset_basket_controls(&mut self) {
        self.basket_query.clear();
        self.basket_search_focus = false;
        self.basket_sort = BasketSort::Default;
        self.basket_filter = BasketFilter::All;
    }

    /// Height currently reserved below the chart for the basket.
    pub fn basket_visible_height(&self) -> f32 {
        if self.basket.is_empty() {
            0.0
        } else if self.basket_open {
            self.basket_height
        } else {
            BASKET_DOCK_H
        }
    }

    pub fn start_basket_resize(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        self.basket_resize = Some(BasketResize {
            start_y: f32::from(event.position.y),
            start_height: self.basket_height,
        });
        cx.notify();
    }

    pub fn update_basket_resize(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.basket_resize else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.basket_resize = None;
            cx.notify();
            return;
        }
        let viewport_h = f32::from(window.viewport_size().height);
        let max_h = (viewport_h - TOOLBAR_H - STATUS_H - CHART_MIN_H).max(BASKET_MIN_H);
        let delta = drag.start_y - f32::from(event.position.y);
        let new_height = (drag.start_height + delta).clamp(BASKET_MIN_H, max_h);
        if (new_height - self.basket_height).abs() > 0.01 {
            self.basket_height = new_height;
            cx.notify();
        }
    }

    pub fn end_basket_resize(&mut self, cx: &mut Context<Self>) {
        if self.basket_resize.take().is_some() {
            cx.notify();
        }
    }

    fn rebuild_marked_nodes(&mut self) {
        self.marked_nodes = Rc::new(
            self.basket
                .items()
                .iter()
                .filter_map(|item| item.node_id)
                .collect(),
        );
    }

    /// Marked node at or above `node_id` (including itself).
    pub fn marked_ancestor(&self, node_id: NodeId) -> Option<NodeId> {
        let tree = self.tree.as_ref()?;
        let mut cur = Some(node_id);
        while let Some(nid) = cur {
            if self.marked_nodes.contains(&nid) {
                return Some(nid);
            }
            cur = tree.nodes.get(nid as usize).and_then(|node| node.parent);
        }
        None
    }

    /// Marked directory strictly above `node_id`.
    pub fn marked_parent(&self, node_id: NodeId) -> Option<NodeId> {
        let tree = self.tree.as_ref()?;
        let mut cur = tree
            .nodes
            .get(node_id as usize)
            .and_then(|node| node.parent);
        while let Some(nid) = cur {
            if self.marked_nodes.contains(&nid) {
                return Some(nid);
            }
            cur = tree.nodes.get(nid as usize).and_then(|node| node.parent);
        }
        None
    }

    pub fn toggle_mark_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(node_id) = self.selected {
            self.toggle_mark_node(node_id, cx);
        }
    }

    pub fn toggle_mark_node(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        if self.deleting || self.confirm_delete_all {
            return;
        }
        let Some(tree) = self.tree.clone() else {
            return;
        };
        let Some(node) = tree.nodes.get(node_id as usize) else {
            return;
        };
        if node_id == tree.root {
            self.show_toast(
                i18n::tr("不能标记扫描根目录", "Cannot mark the scan root"),
                true,
                cx,
            );
            return;
        }
        let path = tree.path_of(node_id);
        let key = normalize_key(&path);
        if self.basket.find_key(&key).is_some() {
            self.unmark_key(&key, cx);
            return;
        }
        let item = MarkedItem {
            path,
            key: key.clone(),
            name: node.name.to_string(),
            is_dir: node.is_dir(),
            size: node.size,
            node_id: Some(node_id),
            state: MarkState::Ready,
        };
        match self.basket.mark(item) {
            MarkResult::Added {
                removed_descendants,
            } => {
                for removed in &removed_descendants {
                    if let Some(nid) = removed.node_id {
                        Rc::make_mut(&mut self.marked_nodes).remove(&nid);
                    }
                }
                Rc::make_mut(&mut self.marked_nodes).insert(node_id);
                self.basket_open = true;
                self.hovered = None;
                self.hover_pos = None;
                self.next_highlight_id += 1;
                let highlight_id = self.next_highlight_id;
                self.basket_highlight = Some(key);
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(900))
                        .await;
                    let _ = this.update(cx, |view, cx| {
                        if view.next_highlight_id == highlight_id
                            && view.basket_highlight.take().is_some()
                        {
                            cx.notify();
                        }
                    });
                })
                .detach();
                let message = if removed_descendants.is_empty() {
                    i18n::tr_string(
                        format!("已标记待删除：{}（{}）", node.name, format_bytes(node.size)),
                        format!("Marked for deletion: {} ({})", node.name, format_bytes(node.size)),
                    )
                } else {
                    i18n::tr_string(
                        format!(
                            "已标记待删除：{}（{}），并合并了 {} 个已标记子项",
                            node.name,
                            format_bytes(node.size),
                            removed_descendants.len()
                        ),
                        format!(
                            "Marked for deletion: {} ({}) and merged {} marked children",
                            node.name,
                            format_bytes(node.size),
                            removed_descendants.len()
                        ),
                    )
                };
                self.show_toast(message, false, cx);
            }
            MarkResult::AlreadyMarked => {
                self.show_toast(
                    i18n::tr("该项目已在待删除列表中", "This item is already marked for deletion"),
                    false,
                    cx,
                );
            }
            MarkResult::InsideMarkedDir(ancestor) => {
                self.show_toast(
                    i18n::tr_string(
                        format!("已包含在待删除目录中：{}", ancestor.display()),
                        format!("Already inside a marked folder: {}", ancestor.display()),
                    ),
                    false,
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub fn unmark_node(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let path = tree.path_of(node_id);
        let key = normalize_key(&path);
        self.unmark_key(&key, cx);
    }

    pub fn unmark_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        if let Some(item) = self.basket.unmark_key(key) {
            if let Some(nid) = item.node_id {
                Rc::make_mut(&mut self.marked_nodes).remove(&nid);
                if self.basket_hovered == Some(nid) {
                    self.basket_hovered = None;
                }
            }
            if self.basket.is_empty() {
                self.basket_open = false;
                self.reset_basket_controls();
            }
            self.show_toast(
                i18n::tr_string(
                    format!("已取消标记：{}", item.name),
                    format!("Unmarked: {}", item.name),
                ),
                false,
                cx,
            );
        }
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn unmark_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        if let Some(item) = self.basket.remove_index(index) {
            if let Some(nid) = item.node_id {
                Rc::make_mut(&mut self.marked_nodes).remove(&nid);
                if self.basket_hovered == Some(nid) {
                    self.basket_hovered = None;
                }
            }
            if self.basket.is_empty() {
                self.basket_open = false;
                self.reset_basket_controls();
            }
            cx.notify();
        }
    }

    pub fn clear_basket(&mut self, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        self.basket.clear();
        Rc::make_mut(&mut self.marked_nodes).clear();
        self.basket_hovered = None;
        self.basket_open = false;
        self.reset_basket_controls();
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn locate_basket_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(key) = self.basket.items().get(index).map(|item| item.key.clone()) else {
            return;
        };
        self.locate_basket_key(&key, cx);
    }

    pub fn locate_basket_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        let Some(tree) = self.tree.clone() else {
            return;
        };
        let Some(item) = self.basket.find_key(key).cloned() else {
            return;
        };
        self.basket_search_focus = false;
        let item_key = item.key.clone();
        let path = item.path.clone();
        let mut node_id = item
            .node_id
            .filter(|&id| tree.nodes.get(id as usize).is_some() && tree.is_ancestor(tree.root, id));
        if node_id.is_none() {
            node_id = tree.find_by_path(&path);
            if let Some(id) = node_id {
                let size = tree.node(id).size;
                self.basket.update_node(&item_key, id, size);
                self.rebuild_marked_nodes();
            }
        }
        let Some(node_id) = node_id else {
            self.show_toast(
                i18n::tr("该路径不在当前扫描结果中", "This path is not in the current scan results"),
                false,
                cx,
            );
            return;
        };
        self.hovered = None;
        self.hover_pos = None;
        self.detail_hovered = None;
        self.basket_hovered = None;
        if chart::is_node_visible(self, node_id) {
            self.selected = Some(node_id);
            cx.notify();
            return;
        }
        match tree.node(node_id).parent {
            Some(parent_id) => {
                self.focus = parent_id;
                self.record_focus(parent_id);
                self.selected = Some(node_id);
                self.selection_anim = None;
                self.last_selected = None;
            }
            None => {
                self.focus = tree.root;
                self.record_focus(tree.root);
                self.clear_selection_for_focus_change();
            }
        }
        cx.notify();
    }

    pub fn handle_chart_right_click(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if self.confirm_delete_all
            || self.confirm_mark_children.is_some()
            || self.show_about
            || self.deleting
        {
            return;
        }
        match chart::node_at(self, event.position) {
            Some(node_id) => {
                self.selected = Some(node_id);
                self.detail_hovered = None;
                self.basket_hovered = None;
                self.hovered = None;
                self.hover_pos = None;
                self.context_menu = Some(ChartContextMenu {
                    node_id,
                    x: f32::from(event.position.x),
                    y: f32::from(event.position.y),
                });
            }
            None => self.context_menu = None,
        }
        cx.notify();
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        }
    }

    pub fn context_mark_node(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        self.context_menu = None;
        if self.marked_nodes.contains(&node_id) {
            self.unmark_node(node_id, cx);
        } else if let Some(ancestor) = self.marked_parent(node_id) {
            self.unmark_node(ancestor, cx);
        } else {
            self.toggle_mark_node(node_id, cx);
        }
        cx.notify();
    }

    pub fn context_copy_node_path(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        self.context_menu = None;
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        if tree.nodes.get(node_id as usize).is_none() {
            return;
        }
        let path = tree.path_of(node_id);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(path.display().to_string()));
        self.show_toast(i18n::tr("已复制路径", "Path copied"), false, cx);
    }

    pub fn context_rescan_directory(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        self.context_menu = None;
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let Some(node) = tree.nodes.get(node_id as usize) else {
            return;
        };
        if !node.is_dir() {
            return;
        }
        let path = tree.path_of(node_id);
        self.start_scan(path, cx);
    }

    pub fn reveal_node(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.as_ref() else {
            return;
        };
        let Some(node) = tree.nodes.get(node_id as usize) else {
            return;
        };
        let path = tree.path_of(node_id);
        platform::reveal_in_explorer(&path, node.is_dir());
        self.selected = if node_id == self.focus {
            None
        } else {
            Some(node_id)
        };
        self.detail_hovered = None;
        self.basket_hovered = None;
        self.context_menu = None;
        cx.notify();
    }

    pub fn context_mark_children(&mut self, node_id: NodeId, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.request_mark_children(node_id, cx);
    }

    pub fn request_mark_children(&mut self, parent_id: NodeId, cx: &mut Context<Self>) {
        if self.deleting || self.confirm_delete_all {
            return;
        }
        let Some(tree) = self.tree.clone() else {
            return;
        };
        let Some(parent) = tree.nodes.get(parent_id as usize) else {
            return;
        };
        if !parent.is_dir() || parent.children.is_empty() {
            return;
        }
        if self.marked_nodes.contains(&parent_id) || self.marked_parent(parent_id).is_some() {
            self.show_toast(
                i18n::tr("该目录已包含在待删除列表中", "This folder is already in the deletion list"),
                false,
                cx,
            );
            return;
        }
        let mut count = 0u64;
        let mut total = 0u64;
        for &child_id in &parent.children {
            if self.marked_nodes.contains(&child_id) {
                continue;
            }
            count += 1;
            total += tree.node(child_id).size;
        }
        if count == 0 {
            self.show_toast(i18n::tr("子项已全部标记", "All children are already marked"), false, cx);
            return;
        }
        if count > 100 || total > 10 * 1024 * 1024 * 1024 {
            self.confirm_mark_children = Some(parent_id);
            self.context_menu = None;
            cx.notify();
        } else {
            self.mark_children_now(parent_id, cx);
        }
    }

    pub fn cancel_mark_children(&mut self, cx: &mut Context<Self>) {
        if self.confirm_mark_children.take().is_some() {
            cx.notify();
        }
    }

    pub fn execute_mark_children(&mut self, cx: &mut Context<Self>) {
        let Some(parent_id) = self.confirm_mark_children.take() else {
            return;
        };
        self.mark_children_now(parent_id, cx);
    }

    fn mark_children_now(&mut self, parent_id: NodeId, cx: &mut Context<Self>) {
        let Some(tree) = self.tree.clone() else {
            return;
        };
        let Some(parent) = tree.nodes.get(parent_id as usize) else {
            return;
        };
        let child_ids = parent.children.clone();
        let mut added = 0u64;
        let mut added_bytes = 0u64;
        for child_id in child_ids {
            if child_id == tree.root || self.marked_nodes.contains(&child_id) {
                continue;
            }
            let child = tree.node(child_id);
            let path = tree.path_of(child_id);
            let key = normalize_key(&path);
            if self.basket.find_key(&key).is_some() {
                continue;
            }
            let item = MarkedItem {
                path,
                key,
                name: child.name.to_string(),
                is_dir: child.is_dir(),
                size: child.size,
                node_id: Some(child_id),
                state: MarkState::Ready,
            };
            if let MarkResult::Added {
                removed_descendants,
            } = self.basket.mark(item)
            {
                for removed in removed_descendants {
                    if let Some(nid) = removed.node_id {
                        Rc::make_mut(&mut self.marked_nodes).remove(&nid);
                    }
                }
                Rc::make_mut(&mut self.marked_nodes).insert(child_id);
                added += 1;
                added_bytes += child.size;
            }
        }
        if added > 0 {
            self.basket_open = true;
            self.basket_search_focus = false;
            self.rebuild_marked_nodes();
            self.show_toast(
                i18n::tr_string(
                    format!("已标记 {added} 项子项（{}）", format_bytes(added_bytes)),
                    format!("Marked {added} children ({})", format_bytes(added_bytes)),
                ),
                false,
                cx,
            );
        } else {
            self.show_toast(i18n::tr("子项已全部标记", "All children are already marked"), false, cx);
        }
        cx.notify();
    }

    pub fn request_delete_all(&mut self, cx: &mut Context<Self>) {
        if self.deleting || self.basket.is_empty() {
            return;
        }
        self.hovered = None;
        self.hover_pos = None;
        self.confirm_delete_all = true;
        cx.notify();
    }

    pub fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        if !self.deleting && self.confirm_delete_all {
            self.confirm_delete_all = false;
            cx.notify();
        }
    }

    pub fn execute_delete_all(&mut self, cx: &mut Context<Self>) {
        if self.deleting || self.basket.is_empty() {
            return;
        }
        self.confirm_delete_all = false;
        let keys: Vec<String> = self
            .basket
            .items()
            .iter()
            .map(|item| item.key.clone())
            .collect();
        self.start_basket_delete(keys, false, cx);
    }

    pub fn retry_basket_item(&mut self, key: String, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        let Some(item) = self.basket.find_key(&key) else {
            return;
        };
        if !matches!(item.state, MarkState::Failed(_)) {
            return;
        }
        self.start_basket_delete(vec![key], true, cx);
    }

    pub fn retry_failed_basket_items(&mut self, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        let keys = self.basket.failed_keys();
        if keys.is_empty() {
            return;
        }
        self.start_basket_delete(keys, true, cx);
    }

    fn start_basket_delete(&mut self, keys: Vec<String>, retry: bool, cx: &mut Context<Self>) {
        let items: Vec<(String, PathBuf)> = keys
            .iter()
            .filter_map(|key| {
                self.basket
                    .find_key(key)
                    .map(|item| (key.clone(), item.path.clone()))
            })
            .collect();
        if items.is_empty() {
            self.deleting = false;
            self.delete_retry_mode = false;
            cx.notify();
            return;
        }
        self.deleting = true;
        self.delete_retry_mode = retry;
        self.delete_done = 0;
        self.delete_total = items.len();
        self.delete_success = 0;
        self.delete_failure = 0;
        self.delete_bytes = 0;
        if retry {
            for (key, _) in &items {
                self.basket.set_deleting(key);
            }
        } else {
            self.basket.reset_states();
        }
        cx.notify();
        let (tx, rx) = flume::unbounded();
        std::thread::spawn(move || {
            for (key, path) in items {
                let result = platform::delete_to_recycle_bin(&path);
                let _ = tx.send((key, result));
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok((key, result)) = rx.recv_async().await {
                let _ = this.update(cx, |view, cx| view.handle_delete_result(key, result, cx));
            }
        })
        .detach();
    }

    fn handle_delete_result(
        &mut self,
        key: String,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        self.delete_done += 1;
        let item = self.basket.find_key(&key).cloned();
        match result {
            Ok(()) => {
                self.delete_success += 1;
                if let Some(item) = item {
                    self.delete_bytes += item.size;
                    self.basket.unmark_key(&key);
                    if let Some(nid) = item.node_id {
                        Rc::make_mut(&mut self.marked_nodes).remove(&nid);
                        self.remove_deleted_node(nid);
                    }
                } else {
                    self.basket.unmark_key(&key);
                }
                if self.basket.is_empty() {
                    self.basket_open = false;
                    self.basket_hovered = None;
                    self.reset_basket_controls();
                }
            }
            Err(message) => {
                self.delete_failure += 1;
                self.basket.set_failed(&key, message);
            }
        }
        if self.delete_done >= self.delete_total {
            self.deleting = false;
            let retry = self.delete_retry_mode;
            self.delete_retry_mode = false;
            let success = self.delete_success;
            let failure = self.delete_failure;
            let bytes = self.delete_bytes;
            let message = if retry {
                if failure == 0 {
                    i18n::tr_string(
                        format!("重试成功：{success} 项（{}）", format_bytes(bytes)),
                        format!("Retry succeeded: {success} items ({})", format_bytes(bytes)),
                    )
                } else {
                    i18n::tr_string(
                        format!(
                            "重试完成：成功 {success} 项（{}），{failure} 项仍失败",
                            format_bytes(bytes)
                        ),
                        format!(
                            "Retry finished: {success} succeeded ({}), {failure} still failed",
                            format_bytes(bytes)
                        ),
                    )
                }
            } else if failure == 0 {
                i18n::tr_string(
                    format!("已移入回收站：{success} 项（{}）", format_bytes(bytes)),
                    format!("Moved to Recycle Bin: {success} items ({})", format_bytes(bytes)),
                )
            } else {
                i18n::tr_string(
                    format!(
                        "已移入回收站：{success} 项（{}），{failure} 项失败",
                        format_bytes(bytes)
                    ),
                    format!(
                        "Moved to Recycle Bin: {success} items ({}), {failure} failed",
                        format_bytes(bytes)
                    ),
                )
            };
            self.show_toast(message, failure > 0, cx);
        }
        cx.notify();
    }

    fn remove_deleted_node(&mut self, node_id: NodeId) {
        let Some(tree_arc) = self.tree.as_mut() else {
            return;
        };
        let tree = Arc::make_mut(tree_arc);
        if node_id == tree.root || !tree.is_ancestor(tree.root, node_id) {
            return;
        }
        let parent_before = tree.node(node_id).parent;
        if tree.remove_subtree(node_id).is_none() {
            return;
        }
        let mut focus_fallback = None;
        if !tree.is_ancestor(tree.root, self.focus) {
            let fallback = parent_before.unwrap_or(tree.root);
            self.focus = fallback;
            focus_fallback = Some(fallback);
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
        if self
            .detail_hovered
            .is_some_and(|h| !tree.is_ancestor(tree.root, h))
        {
            self.detail_hovered = None;
        }
        if self
            .basket_hovered
            .is_some_and(|h| !tree.is_ancestor(tree.root, h))
        {
            self.basket_hovered = None;
        }
        if let Some(fallback) = focus_fallback {
            self.record_focus(fallback);
        }
        self.prune_focus_history();
        self.tree_revision += 1;
        self.prune_duplicate_state();
        *self.chart_state.borrow_mut() = ChartState::default();
        self.sunburst_anim = None;
        self.treemap_anim = None;
    }

    pub fn relaunch_as_admin(&mut self, cx: &mut Context<Self>) {
        if self.relaunching {
            return;
        }
        self.relaunching = true;
        let initial_path = self.last_scan_path.clone();
        let (tx, rx) = flume::bounded(1);
        std::thread::spawn(move || {
            let result = platform::relaunch_as_admin(initial_path.as_deref());
            let _ = tx.send(result);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(result) = rx.recv_async().await {
                let _ = this.update(cx, |view, cx| match result {
                    Ok(()) => {
                        if let Some(cancel) = view.scan_cancel.take() {
                            cancel.store(true, Ordering::Relaxed);
                        }
                        cx.quit();
                    }
                    Err(err) => {
                        view.relaunching = false;
                        view.show_toast(err, true, cx);
                    }
                });
            }
        })
        .detach();
        cx.notify();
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
        let key = event.keystroke.key.as_str();
        if self.show_about {
            if key == "escape" {
                self.close_about(cx);
            }
            return;
        }
        if self.language_menu_open {
            if key == "escape" {
                self.set_language_menu_open(false, cx);
            }
            return;
        }
        if self.context_menu.is_some() {
            if key == "escape" {
                self.close_context_menu(cx);
            }
            return;
        }
        if self.confirm_mark_children.is_some() {
            if key == "escape" {
                self.cancel_mark_children(cx);
            }
            return;
        }
        if self.basket_open && self.basket_search_focus {
            match key {
                "escape" => {
                    if self.basket_query.is_empty() {
                        self.basket_search_focus = false;
                    } else {
                        self.basket_query.clear();
                    }
                    cx.notify();
                }
                "enter" => {
                    self.basket_search_focus = false;
                    cx.notify();
                }
                "backspace" => {
                    self.basket_query.pop();
                    cx.notify();
                }
                _ => {
                    if let Some(text) = &event.keystroke.key_char
                        && !text.is_empty()
                        && text.chars().all(|ch| !ch.is_control())
                    {
                        self.basket_query.push_str(text);
                        cx.notify();
                    }
                }
            }
            return;
        }
        if self.analysis_search_focus && !self.view_mode.is_chart() {
            match key {
                "escape" | "enter" => {
                    self.analysis_search_focus = false;
                    cx.notify();
                }
                "backspace" => {
                    self.analysis_query.pop();
                    cx.notify();
                }
                _ => {
                    if let Some(text) = &event.keystroke.key_char
                        && !text.is_empty()
                        && text.chars().all(|ch| !ch.is_control())
                    {
                        self.analysis_query.push_str(text);
                        cx.notify();
                    }
                }
            }
            return;
        }
        match key {
            "backspace" => {
                if !self.confirm_delete_all {
                    self.go_up(cx);
                }
            }
            "left" | "right" | "up" | "down" => {
                if !self.confirm_delete_all && !self.deleting {
                    let direction = match key {
                        "left" => chart::NavDirection::Left,
                        "right" => chart::NavDirection::Right,
                        "up" => chart::NavDirection::Up,
                        _ => chart::NavDirection::Down,
                    };
                    if let Some(node_id) = chart::navigate_visible(self, self.selected, direction)
                        && self.selected != Some(node_id)
                    {
                        self.selected = Some(node_id);
                        self.detail_hovered = None;
                        self.basket_hovered = None;
                        self.hovered = None;
                        self.hover_pos = None;
                        cx.notify();
                    }
                }
            }
            "enter" => {
                if !self.confirm_delete_all
                    && !self.deleting
                    && let Some(node_id) = self.selected
                {
                    let is_dir = self
                        .tree
                        .as_ref()
                        .and_then(|tree| tree.nodes.get(node_id as usize))
                        .is_some_and(|node| node.is_dir());
                    if is_dir {
                        self.focus_node(node_id, cx);
                    } else {
                        self.reveal_node(node_id, cx);
                    }
                }
            }
            "space" => {
                if !self.confirm_delete_all && !self.deleting {
                    self.toggle_mark_selected(cx);
                }
            }
            "escape" => {
                if self.confirm_delete_all {
                    self.cancel_delete(cx);
                } else if self.is_scanning() {
                    self.cancel_scan(cx);
                } else if self.basket_open {
                    self.set_basket_open(false, cx);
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
        if self.selected == Some(self.focus) {
            self.clear_selection_for_focus_change();
        }
        if self.detail_children_node != self.selected {
            self.detail_children_node = self.selected;
            self.detail_children_expanded = false;
            self.detail_children_sort = DetailChildSort::Size;
        }
        let viewport = window.viewport_size();
        let show_details = self.selected.is_some() && self.tree.is_some();
        let show_basket = !self.basket.is_empty();
        if !self.basket_open {
            self.basket_resize = None;
        }
        let basket_height = self.basket_visible_height();
        let chart_w = (f32::from(viewport.width)
            - self.sidebar_width()
            - if show_details { DETAILS_W } else { 0.0 })
        .max(1.0);
        let chart_h =
            (f32::from(viewport.height) - TITLEBAR_H - TOOLBAR_H - STATUS_H - basket_height)
                .max(1.0);
        if let Some((x, y)) = self.hover_pos
            && (x < 0.0 || y < 0.0 || x > chart_w || y > chart_h)
        {
            self.hovered = None;
            self.hover_pos = None;
        }
        if self.last_selected != self.selected {
            self.selection_anim = Some(chart::SelectionAnim {
                from: self.last_selected,
                to: self.selected,
                start: Instant::now(),
            });
            self.last_selected = self.selected;
        }
        self.ensure_details_insights(cx);
        if self.view_mode == ViewMode::LargeFiles {
            self.ensure_large_files(cx);
        }
        chart::ensure_layout(self, chart_w, chart_h);
        // Drop finished transitions, then request the next frame from the display
        // loop so the animation stays locked to the refresh rate instead of a
        // background timer.
        if self
            .sunburst_anim
            .as_ref()
            .is_some_and(|a| a.start.elapsed() >= chart::SUNBURST_ANIM_DURATION)
        {
            self.sunburst_anim = None;
        }
        if self
            .treemap_anim
            .as_ref()
            .is_some_and(|a| a.start.elapsed() >= chart::TREEMAP_ANIM_DURATION)
        {
            self.treemap_anim = None;
        }
        if self
            .selection_anim
            .as_ref()
            .is_some_and(|a| a.start.elapsed() >= chart::SELECTION_ANIM_DURATION)
        {
            self.selection_anim = None;
        }
        if self.sunburst_anim.is_some()
            || self.treemap_anim.is_some()
            || self.selection_anim.is_some()
        {
            window.request_animation_frame();
        }

        let titlebar_el = titlebar::render_titlebar(window.is_maximized(), cx);
        let toolbar_el = toolbar::render_toolbar(self, cx);
        let sidebar_el = sidebar::render_sidebar(self, cx);
        let chart_el = match self.view_mode {
            ViewMode::LargeFiles => analysis::render_large_files(self, cx, chart_w, chart_h),
            ViewMode::Duplicates => analysis::render_duplicates(self, cx, chart_w, chart_h),
            _ => chart::render_chart(self, cx, chart_w, chart_h),
        };
        let basket_el = if show_basket {
            Some(basket::render_basket(self, cx))
        } else {
            None
        };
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
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, window, cx| {
                view.update_basket_resize(event, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _event: &MouseUpEvent, _window, cx| {
                    view.end_basket_resize(cx);
                }),
            )
            .on_drop(cx.listener(|view, paths: &ExternalPaths, _window, cx| {
                view.handle_drop(paths, cx);
            }))
            .child(titlebar_el)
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
            .when_some(basket_el, |el, basket_el| el.child(basket_el))
            .child(status_el);

        if self.confirm_delete_all {
            root = root.child(dialog::render_confirm_delete(self, cx));
        }
        if self.confirm_mark_children.is_some() {
            root = root.child(dialog::render_confirm_mark_children(self, cx));
        }
        if self.toast.is_some() {
            root = root.child(dialog::render_toast(self, cx));
        }
        if let Some(menu) = self.context_menu {
            root = root.child(dialog::render_context_menu(self, menu, window, cx));
        }
        if self.language_menu_open {
            root = root.child(dialog::render_language_menu(self, cx));
        }
        if self.show_about {
            root = root.child(dialog::render_about(self, cx));
        }
        root
    }
}
