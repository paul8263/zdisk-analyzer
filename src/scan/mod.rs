pub mod basket;
pub mod drives;
pub mod mft;
pub mod tree;
pub mod walk;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flume::{Receiver, Sender};

use crate::scan::tree::Tree;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanMode {
    Auto,
    Standard,
    MftFast,
}

impl ScanMode {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            ScanMode::Auto => crate::i18n::tr("自动", "Auto"),
            ScanMode::Standard => crate::i18n::tr("标准扫描", "Standard scan"),
            ScanMode::MftFast => crate::i18n::tr("快速扫描 (MFT)", "Fast scan (MFT)"),
        }
    }
}

#[derive(Clone, Debug)]
pub enum ScanEvent {
    Started {
        mode: ScanMode,
        root: PathBuf,
    },
    Progress {
        files: u64,
        dirs: u64,
        bytes: u64,
        errors: u64,
        current: String,
    },
    Notice(String),
    Finished {
        tree: Tree,
        mode: ScanMode,
        elapsed: Duration,
    },
    Failed(String),
    Cancelled,
}

pub enum ScanOutcome {
    Done(Tree),
    Cancelled,
    Failed(String),
}

/// Shared, lock-free progress counters plus the event channel.
pub struct ScanContext {
    pub cancel: Arc<AtomicBool>,
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub errors: AtomicU64,
    pub current: Mutex<String>,
    pub tx: Sender<ScanEvent>,
}

impl ScanContext {
    pub fn new(cancel: Arc<AtomicBool>, tx: Sender<ScanEvent>) -> Self {
        Self {
            cancel,
            files: AtomicU64::new(0),
            dirs: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            current: Mutex::new(String::new()),
            tx,
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Best-effort current path update; never blocks the scan.
    pub fn set_current(&self, path: &std::path::Path) {
        if let Ok(mut current) = self.current.try_lock() {
            *current = path.to_string_lossy().into_owned();
        }
    }

    pub fn reset_progress(&self) {
        self.files.store(0, Ordering::Relaxed);
        self.dirs.store(0, Ordering::Relaxed);
        self.bytes.store(0, Ordering::Relaxed);
        self.errors.store(0, Ordering::Relaxed);
    }

    fn progress_event(&self) -> ScanEvent {
        ScanEvent::Progress {
            files: self.files.load(Ordering::Relaxed),
            dirs: self.dirs.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            current: self
                .current
                .try_lock()
                .map(|s| s.clone())
                .unwrap_or_default(),
        }
    }
}

pub struct ScanHandle {
    pub cancel: Arc<AtomicBool>,
    pub rx: Receiver<ScanEvent>,
}

impl ScanHandle {
    pub fn spawn(path: PathBuf, mode: ScanMode) -> Self {
        let (tx, rx) = flume::unbounded();
        let cancel = Arc::new(AtomicBool::new(false));
        let ctx = Arc::new(ScanContext::new(cancel.clone(), tx));

        std::thread::spawn(move || {
            let start = Instant::now();
            let mut effective = resolve_mode(&path, mode, &ctx);
            let _ = ctx.tx.send(ScanEvent::Started {
                mode: effective,
                root: path.clone(),
            });

            let done = Arc::new(AtomicBool::new(false));
            let ticker = {
                let ctx = ctx.clone();
                let done = done.clone();
                std::thread::spawn(move || {
                    while !done.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(120));
                        if done.load(Ordering::Relaxed) {
                            break;
                        }
                        let _ = ctx.tx.send(ctx.progress_event());
                    }
                })
            };

            let outcome = if effective == ScanMode::MftFast {
                match mft::scan(&path, &ctx) {
                    ScanOutcome::Failed(reason) => {
                        let _ = ctx.tx.send(ScanEvent::Notice(crate::i18n::tr_string(
                            format!("快速扫描失败：{reason}，已改用标准扫描"),
                            format!("Fast scan failed: {reason}; fell back to standard scan"),
                        )));
                        ctx.reset_progress();
                        effective = ScanMode::Standard;
                        let _ = ctx.tx.send(ScanEvent::Started {
                            mode: effective,
                            root: path.clone(),
                        });
                        walk::scan(&path, &ctx)
                    }
                    other => other,
                }
            } else {
                walk::scan(&path, &ctx)
            };

            done.store(true, Ordering::Relaxed);
            let elapsed = start.elapsed();
            let event = match outcome {
                ScanOutcome::Done(tree) => ScanEvent::Finished {
                    tree,
                    mode: effective,
                    elapsed,
                },
                ScanOutcome::Cancelled => ScanEvent::Cancelled,
                ScanOutcome::Failed(message) => ScanEvent::Failed(message),
            };
            let _ = ctx.tx.send(event);
            let _ = ticker.join();
        });

        ScanHandle { cancel, rx }
    }
}

fn resolve_mode(path: &std::path::Path, requested: ScanMode, ctx: &ScanContext) -> ScanMode {
    match requested {
        ScanMode::Standard => ScanMode::Standard,
        ScanMode::Auto => match mft::can_use_mft(path) {
            Ok(()) => ScanMode::MftFast,
            Err(reason) => {
                if drives::drive_letter_of_root(path).is_some() {
                    let _ = ctx.tx.send(ScanEvent::Notice(crate::i18n::tr_string(
                        format!("快速扫描不可用：{reason}，已改用标准扫描"),
                        format!("Fast scan unavailable: {reason}; using standard scan"),
                    )));
                }
                ScanMode::Standard
            }
        },
        ScanMode::MftFast => match mft::can_use_mft(path) {
            Ok(()) => ScanMode::MftFast,
            Err(reason) => {
                let _ = ctx.tx.send(ScanEvent::Notice(crate::i18n::tr_string(
                    format!("快速扫描不可用：{reason}，已改用标准扫描"),
                    format!("Fast scan unavailable: {reason}; using standard scan"),
                )));
                ScanMode::Standard
            }
        },
    }
}
