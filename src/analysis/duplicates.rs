use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use blake3::{Hash, Hasher};
use flume::Receiver;
use rayon::prelude::*;

use crate::scan::tree::{NodeId, Tree};

const QUICK_SAMPLE_BYTES: u64 = 64 * 1024;
const FULL_HASH_BUFFER: usize = 256 * 1024;
const HASH_THREADS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DuplicatePhase {
    Collecting = 0,
    QuickHashing = 1,
    FullHashing = 2,
    Finishing = 3,
}

impl DuplicatePhase {
    pub fn label(self) -> &'static str {
        match self {
            DuplicatePhase::Collecting => crate::i18n::tr("收集候选文件", "Collecting candidate files"),
            DuplicatePhase::QuickHashing => {
                crate::i18n::tr("快速指纹预筛选", "Quick fingerprint prefilter")
            }
            DuplicatePhase::FullHashing => crate::i18n::tr("完整内容哈希", "Full content hashing"),
            DuplicatePhase::Finishing => crate::i18n::tr("整理重复组", "Building duplicate groups"),
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            0 => DuplicatePhase::Collecting,
            1 => DuplicatePhase::QuickHashing,
            2 => DuplicatePhase::FullHashing,
            _ => DuplicatePhase::Finishing,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DuplicateFile {
    pub node_id: NodeId,
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct DuplicateGroup {
    pub size: u64,
    pub files: Vec<DuplicateFile>,
    pub reclaimable: u64,
}

#[derive(Clone, Debug)]
pub enum DuplicateEvent {
    Progress {
        phase: DuplicatePhase,
        files_done: u64,
        files_total: u64,
        bytes_hashed: u64,
        current: String,
    },
    Finished {
        groups: Vec<DuplicateGroup>,
        skipped: u64,
        elapsed: Duration,
    },
    Failed(String),
    Cancelled,
}

pub struct DuplicateHandle {
    pub cancel: Arc<AtomicBool>,
    pub rx: Receiver<DuplicateEvent>,
}

#[derive(Clone)]
struct Candidate {
    node_id: NodeId,
    name: String,
    path: PathBuf,
    size: u64,
    modified: Option<u64>,
}

enum HashOutcome {
    Hash(Hash),
    Skipped,
    Cancelled,
}

enum DetectionError {
    Cancelled,
    Failed(String),
}

struct ProgressCounters {
    phase: AtomicU8,
    files_done: AtomicU64,
    files_total: AtomicU64,
    bytes_hashed: AtomicU64,
    skipped: AtomicU64,
    current: Mutex<String>,
}

impl ProgressCounters {
    fn new() -> Self {
        Self {
            phase: AtomicU8::new(DuplicatePhase::Collecting as u8),
            files_done: AtomicU64::new(0),
            files_total: AtomicU64::new(0),
            bytes_hashed: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
            current: Mutex::new(String::new()),
        }
    }

    fn set_phase(&self, phase: DuplicatePhase) {
        self.phase.store(phase as u8, Ordering::Relaxed);
    }

    fn set_current(&self, path: &Path) {
        if let Ok(mut current) = self.current.try_lock() {
            *current = path.to_string_lossy().into_owned();
        }
    }

    fn progress_event(&self) -> DuplicateEvent {
        DuplicateEvent::Progress {
            phase: DuplicatePhase::from_u8(self.phase.load(Ordering::Relaxed)),
            files_done: self.files_done.load(Ordering::Relaxed),
            files_total: self.files_total.load(Ordering::Relaxed),
            bytes_hashed: self.bytes_hashed.load(Ordering::Relaxed),
            current: self
                .current
                .try_lock()
                .map(|path| path.clone())
                .unwrap_or_default(),
        }
    }
}

pub fn spawn(tree: Arc<Tree>, scope: NodeId, min_size: u64) -> DuplicateHandle {
    let (tx, rx) = flume::unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        let counters = Arc::new(ProgressCounters::new());
        let done = Arc::new(AtomicBool::new(false));
        let ticker = {
            let tx = tx.clone();
            let counters = counters.clone();
            let done = done.clone();
            std::thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(120));
                    if done.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = tx.send(counters.progress_event());
                }
            })
        };

        let result = run_detection(&tree, scope, min_size, &worker_cancel, &counters);
        done.store(true, Ordering::Relaxed);
        let _ = ticker.join();

        let event = match result {
            Ok(groups) => DuplicateEvent::Finished {
                groups,
                skipped: counters.skipped.load(Ordering::Relaxed),
                elapsed: start.elapsed(),
            },
            Err(DetectionError::Cancelled) => DuplicateEvent::Cancelled,
            Err(DetectionError::Failed(message)) => DuplicateEvent::Failed(message),
        };
        let _ = tx.send(event);
    });
    DuplicateHandle { cancel, rx }
}

fn run_detection(
    tree: &Tree,
    scope: NodeId,
    min_size: u64,
    cancel: &AtomicBool,
    counters: &Arc<ProgressCounters>,
) -> Result<Vec<DuplicateGroup>, DetectionError> {
    counters.set_phase(DuplicatePhase::Collecting);
    let mut by_size: HashMap<u64, Vec<NodeId>> = HashMap::new();
    let mut stack = vec![scope];
    while let Some(id) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(DetectionError::Cancelled);
        }
        let node = tree.node(id);
        if node.is_dir() {
            stack.extend(node.children.iter().copied());
            continue;
        }
        if node.size == 0 || node.size < min_size {
            continue;
        }
        by_size.entry(node.size).or_default().push(id);
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    for (size, ids) in by_size {
        if ids.len() < 2 {
            continue;
        }
        for id in ids {
            let node = tree.node(id);
            candidates.push(Candidate {
                node_id: id,
                name: node.name.to_string(),
                path: tree.path_of(id),
                size,
                modified: node.modified,
            });
        }
    }
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(HASH_THREADS)
        .build()
        .map_err(|err| DetectionError::Failed(err.to_string()))?;

    // Phase 2: quick fingerprints from the head and tail of each file.
    counters.set_phase(DuplicatePhase::QuickHashing);
    counters.files_done.store(0, Ordering::Relaxed);
    counters
        .files_total
        .store(candidates.len() as u64, Ordering::Relaxed);
    counters.bytes_hashed.store(0, Ordering::Relaxed);
    let quick_results: Vec<(Candidate, Option<Hash>)> = pool.install(|| {
        candidates
            .into_par_iter()
            .map(|candidate| {
                if cancel.load(Ordering::Relaxed) {
                    return (candidate, None);
                }
                counters.set_current(&candidate.path);
                let outcome = quick_hash_file(&candidate.path, candidate.size, cancel);
                counters.files_done.fetch_add(1, Ordering::Relaxed);
                match outcome {
                    HashOutcome::Hash(hash) => {
                        counters
                            .bytes_hashed
                            .fetch_add(quick_bytes(candidate.size), Ordering::Relaxed);
                        (candidate, Some(hash))
                    }
                    HashOutcome::Skipped => {
                        counters.skipped.fetch_add(1, Ordering::Relaxed);
                        (candidate, None)
                    }
                    HashOutcome::Cancelled => (candidate, None),
                }
            })
            .collect()
    });
    if cancel.load(Ordering::Relaxed) {
        return Err(DetectionError::Cancelled);
    }

    let mut quick_groups: HashMap<(u64, String), Vec<Candidate>> = HashMap::new();
    for (candidate, hash) in quick_results {
        if let Some(hash) = hash {
            quick_groups
                .entry((candidate.size, hash.to_hex().to_string()))
                .or_default()
                .push(candidate);
        }
    }
    let full_candidates: Vec<Candidate> = quick_groups
        .into_values()
        .filter(|group| group.len() >= 2)
        .flatten()
        .collect();
    if full_candidates.is_empty() {
        return Ok(Vec::new());
    }

    // Phase 3: full content hashes for files that passed the quick check.
    counters.set_phase(DuplicatePhase::FullHashing);
    counters.files_done.store(0, Ordering::Relaxed);
    counters
        .files_total
        .store(full_candidates.len() as u64, Ordering::Relaxed);
    counters.bytes_hashed.store(0, Ordering::Relaxed);
    let full_results: Vec<(Candidate, Option<Hash>)> = pool.install(|| {
        full_candidates
            .into_par_iter()
            .map(|candidate| {
                if cancel.load(Ordering::Relaxed) {
                    return (candidate, None);
                }
                counters.set_current(&candidate.path);
                let outcome = full_hash_file(&candidate, cancel, &counters.bytes_hashed);
                counters.files_done.fetch_add(1, Ordering::Relaxed);
                match outcome {
                    HashOutcome::Hash(hash) => (candidate, Some(hash)),
                    HashOutcome::Skipped => {
                        counters.skipped.fetch_add(1, Ordering::Relaxed);
                        (candidate, None)
                    }
                    HashOutcome::Cancelled => (candidate, None),
                }
            })
            .collect()
    });
    if cancel.load(Ordering::Relaxed) {
        return Err(DetectionError::Cancelled);
    }

    counters.set_phase(DuplicatePhase::Finishing);
    let mut full_groups: HashMap<(u64, String), Vec<Candidate>> = HashMap::new();
    for (candidate, hash) in full_results {
        if let Some(hash) = hash {
            full_groups
                .entry((candidate.size, hash.to_hex().to_string()))
                .or_default()
                .push(candidate);
        }
    }
    let mut groups: Vec<DuplicateGroup> = full_groups
        .into_values()
        .filter(|group| group.len() >= 2)
        .map(|mut group| {
            group.sort_by(|a, b| {
                a.modified
                    .unwrap_or(u64::MAX)
                    .cmp(&b.modified.unwrap_or(u64::MAX))
                    .then_with(|| a.path.cmp(&b.path))
            });
            let size = group[0].size;
            let files: Vec<DuplicateFile> = group
                .into_iter()
                .map(|candidate| DuplicateFile {
                    node_id: candidate.node_id,
                    name: candidate.name,
                    path: candidate.path,
                    size: candidate.size,
                    modified: candidate.modified,
                })
                .collect();
            let count = files.len() as u64;
            DuplicateGroup {
                size,
                files,
                reclaimable: size.saturating_mul(count.saturating_sub(1)),
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        b.size
            .cmp(&a.size)
            .then_with(|| b.reclaimable.cmp(&a.reclaimable))
            .then_with(|| a.files[0].path.cmp(&b.files[0].path))
    });
    Ok(groups)
}

fn quick_bytes(size: u64) -> u64 {
    if size <= QUICK_SAMPLE_BYTES * 2 {
        size
    } else {
        QUICK_SAMPLE_BYTES * 2
    }
}

fn quick_hash_file(path: &Path, size: u64, cancel: &AtomicBool) -> HashOutcome {
    if cancel.load(Ordering::Relaxed) {
        return HashOutcome::Cancelled;
    }
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return HashOutcome::Skipped,
    };
    let mut hasher = Hasher::new();
    if size <= QUICK_SAMPLE_BYTES * 2 {
        let mut buf = vec![0u8; size as usize];
        if file.read_exact(&mut buf).is_err() {
            return HashOutcome::Skipped;
        }
        hasher.update(&buf);
    } else {
        let mut buf = vec![0u8; QUICK_SAMPLE_BYTES as usize];
        if file.read_exact(&mut buf).is_err() {
            return HashOutcome::Skipped;
        }
        hasher.update(&buf);
        if file
            .seek(SeekFrom::Start(size - QUICK_SAMPLE_BYTES))
            .is_err()
        {
            return HashOutcome::Skipped;
        }
        if file.read_exact(&mut buf).is_err() {
            return HashOutcome::Skipped;
        }
        hasher.update(&buf);
    }
    HashOutcome::Hash(hasher.finalize())
}

fn full_hash_file(
    candidate: &Candidate,
    cancel: &AtomicBool,
    bytes_hashed: &AtomicU64,
) -> HashOutcome {
    let Ok(meta_before) = std::fs::metadata(&candidate.path) else {
        return HashOutcome::Skipped;
    };
    if meta_before.len() != candidate.size {
        return HashOutcome::Skipped;
    }
    let modified_before = meta_before.modified().ok();
    let Ok(mut file) = File::open(&candidate.path) else {
        return HashOutcome::Skipped;
    };
    let mut hasher = Hasher::new();
    let mut buf = vec![0u8; FULL_HASH_BUFFER];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return HashOutcome::Cancelled;
        }
        let read = match file.read(&mut buf) {
            Ok(read) => read,
            Err(_) => return HashOutcome::Skipped,
        };
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
        bytes_hashed.fetch_add(read as u64, Ordering::Relaxed);
    }
    let Ok(meta_after) = std::fs::metadata(&candidate.path) else {
        return HashOutcome::Skipped;
    };
    if meta_after.len() != candidate.size || meta_after.modified().ok() != modified_before {
        return HashOutcome::Skipped;
    }
    HashOutcome::Hash(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::tree::{FileMetadata, NodeKind, RawNode};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "zdisk-dup-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_duplicate_files_and_ignores_same_size_different_content() {
        let dir = temp_dir("basic");
        let content_a = vec![b'a'; 4096];
        let content_b = vec![b'b'; 4096];
        std::fs::write(dir.join("a1.bin"), &content_a).unwrap();
        std::fs::write(dir.join("a2.bin"), &content_a).unwrap();
        std::fs::write(dir.join("b1.bin"), &content_b).unwrap();
        std::fs::write(dir.join("b2.bin"), &content_b).unwrap();
        std::fs::write(dir.join("empty1.bin"), []).unwrap();
        std::fs::write(dir.join("empty2.bin"), []).unwrap();

        let children = [
            "a1.bin",
            "a2.bin",
            "b1.bin",
            "b2.bin",
            "empty1.bin",
            "empty2.bin",
        ]
        .iter()
        .map(|name| {
            RawNode::file(
                *name,
                std::fs::metadata(dir.join(name)).unwrap().len(),
                None,
            )
        })
        .collect();
        let root = RawNode {
            name: "root".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children,
        };
        let tree = Arc::new(Tree::from_raw(dir.clone(), "root".to_string(), root));
        let handle = spawn(tree, 0, 1);
        let mut groups = None;
        while let Ok(event) = handle.rx.recv() {
            if let DuplicateEvent::Finished { groups: result, .. } = event {
                groups = Some(result);
                break;
            }
        }
        let groups = groups.unwrap();
        assert_eq!(groups.len(), 2);
        for group in &groups {
            assert_eq!(group.files.len(), 2);
            assert_eq!(group.size, 4096);
            assert_eq!(group.reclaimable, 4096);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sorts_duplicate_groups_by_size_descending() {
        let dir = temp_dir("sort");
        let small = vec![b's'; 4096];
        let large = vec![b'l'; 8192];
        for name in ["s1.bin", "s2.bin", "s3.bin", "s4.bin"] {
            std::fs::write(dir.join(name), &small).unwrap();
        }
        for name in ["l1.bin", "l2.bin"] {
            std::fs::write(dir.join(name), &large).unwrap();
        }
        let children: Vec<RawNode> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                RawNode::file(
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.metadata().unwrap().len(),
                    None,
                )
            })
            .collect();
        let root = RawNode {
            name: "root".into(),
            kind: NodeKind::Dir,
            size: 0,
            modified: None,
            error_count: 0,
            metadata: FileMetadata::default(),
            children,
        };
        let tree = Arc::new(Tree::from_raw(dir.clone(), "root".to_string(), root));
        let handle = spawn(tree, 0, 1);
        let mut groups = None;
        while let Ok(event) = handle.rx.recv() {
            if let DuplicateEvent::Finished { groups: result, .. } = event {
                groups = Some(result);
                break;
            }
        }
        let groups = groups.unwrap();
        assert_eq!(groups.len(), 2);
        // The larger files come first even though the smaller group is larger overall.
        assert_eq!(groups[0].size, 8192);
        assert_eq!(groups[1].size, 4096);
        let _ = std::fs::remove_dir_all(dir);
    }
}
