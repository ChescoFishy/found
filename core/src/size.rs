//! Adding up what folders contain, using bulk reads and all available cores.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{
    AtomicBool, AtomicI64, AtomicU64, AtomicUsize,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};
use std::sync::{Condvar, LazyLock, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use crate::job::{Job, State};
use crate::listing::join_bytes;
use crate::sys;

/// Size result for one folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measured {
    pub bytes: u64,
    /// True when the walk hit its entry/time budget before reading every
    /// file inside, so `bytes` is a lower-bound estimate.
    pub estimated: bool,
}

/// Per-folder cap used by bounded folder size estimation.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub max_entries: usize,
    pub max_duration: Duration,
}

impl Budget {
    pub const DEFAULT: Self = Self {
        max_entries: 3_000,
        max_duration: Duration::from_millis(25),
    };
}

/// The last known size of each folder. Listings read it so size columns fill in
/// at once and "sort by size" works on folders; every visit measures again.
#[derive(Default)]
struct SizeCache {
    by_parent: HashMap<PathBuf, HashMap<OsString, Measured>>,
    total: usize,
}

static CACHE: LazyLock<RwLock<SizeCache>> = LazyLock::new(Default::default);
static HAS_CACHED: AtomicBool = AtomicBool::new(false);

#[inline]
fn split_path(path: &Path) -> (&Path, &OsStr) {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => (parent, name),
        _ => (Path::new(""), path.as_os_str()),
    }
}

pub fn cached(dir: &Path) -> Option<u64> {
    cached_info(dir).map(|m| m.bytes)
}

pub fn cached_info(dir: &Path) -> Option<Measured> {
    if !HAS_CACHED.load(Relaxed) {
        return None;
    }
    let (parent, name) = split_path(dir);
    CACHE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .by_parent
        .get(parent)?
        .get(name)
        .copied()
}

/// Snapshot of cached folder sizes directly inside `dir`, or `None` if none are cached.
pub fn cached_children(dir: &Path) -> Option<HashMap<OsString, Measured>> {
    if !HAS_CACHED.load(Relaxed) {
        return None;
    }
    CACHE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .by_parent
        .get(dir)
        .cloned()
}

const MAX_CACHED_FOLDERS: usize = 16_384;
const EVICT_TARGET: usize = MAX_CACHED_FOLDERS * 3 / 4;

fn cache_insert(dir: PathBuf, measured: Measured) {
    let mut cache = CACHE.write().unwrap_or_else(|e| e.into_inner());
    let (parent, name) = split_path(&dir);
    let exists = cache
        .by_parent
        .get(parent)
        .is_some_and(|children| children.contains_key(name));
    if cache.total >= MAX_CACHED_FOLDERS && !exists {
        // Evict other parent directories first so sibling results in the active
        // batch remain intact while keeping memory bounded.
        let mut to_remove = Vec::new();
        let mut remaining = cache.total;
        for (p, children) in &cache.by_parent {
            if p.as_path() == parent {
                continue;
            }
            to_remove.push(p.clone());
            remaining = remaining.saturating_sub(children.len());
            if remaining <= EVICT_TARGET {
                break;
            }
        }
        for p in to_remove {
            if let Some(children) = cache.by_parent.remove(&p) {
                cache.total = cache.total.saturating_sub(children.len());
            }
        }
        if cache.total >= MAX_CACHED_FOLDERS {
            cache.by_parent.clear();
            cache.total = 0;
        }
    }
    let (parent, name) = split_path(&dir);
    let children = match cache.by_parent.get_mut(parent) {
        Some(children) => children,
        None => cache.by_parent.entry(parent.to_path_buf()).or_default(),
    };
    let before = children.len();
    children.insert(name.to_os_string(), measured);
    cache.total += children.len() - before;
    HAS_CACHED.store(true, Relaxed);
}

struct RootAcc {
    path: PathBuf,
    device: u64,
    total: AtomicU64,
    modified: Option<AtomicI64>,
    pending: AtomicUsize,
    entries: AtomicUsize,
    started: OnceLock<Instant>,
    incomplete: AtomicBool,
    budget: Option<Budget>,
    linked: Mutex<HashSet<(u64, u64)>>,
}

impl RootAcc {
    fn new(path: PathBuf, device: u64, pending: usize, budget: Option<Budget>) -> Self {
        Self {
            path,
            device,
            total: AtomicU64::new(0),
            modified: None,
            pending: AtomicUsize::new(pending),
            entries: AtomicUsize::new(0),
            started: OnceLock::new(),
            incomplete: AtomicBool::new(false),
            budget,
            linked: Mutex::default(),
        }
    }

    #[inline]
    fn budget_exceeded(&self) -> bool {
        let Some(budget) = self.budget else {
            return false;
        };
        if self.incomplete.load(Relaxed) {
            return true;
        }
        if self.entries.load(Relaxed) >= budget.max_entries {
            self.incomplete.store(true, Relaxed);
            return true;
        }
        let start = *self.started.get_or_init(Instant::now);
        if start.elapsed() >= budget.max_duration {
            self.incomplete.store(true, Relaxed);
            return true;
        }
        false
    }
}

struct WorkQueue {
    /// Stack (LIFO) so workers finish one root quickly while sharing deep trees.
    tasks: Vec<(usize, PathBuf)>,
    busy: usize,
    waiting: usize,
}

/// Measure `dirs` in parallel — both across multiple folders and within a
/// single large folder — storing each in the cache as soon as it finishes.
pub fn start(dirs: Vec<PathBuf>) -> Job {
    start_inner(dirs, None, false)
}

/// Estimate `dirs` in parallel using [`Budget::DEFAULT`], skipping network
/// volumes and cloud-backed folders. Small and medium folders finish within
/// the budget and are stored as exact sizes; larger ones stop early and are
/// marked `estimated: true`.
pub fn start_estimated(dirs: Vec<PathBuf>) -> Job {
    start_inner(dirs, Some(Budget::DEFAULT), true)
}

/// Measure `dirs` with an explicit per-folder [`Budget`].
pub fn start_with_budget(dirs: Vec<PathBuf>, budget: Budget) -> Job {
    start_inner(dirs, Some(budget), false)
}

fn start_inner(dirs: Vec<PathBuf>, budget: Option<Budget>, local_only: bool) -> Job {
    Job::start(move |job| {
        job.items_total.store(dirs.len() as u64, Relaxed);
        if dirs.is_empty() {
            return;
        }
        let mut roots = Vec::with_capacity(dirs.len());
        let mut initial_tasks = Vec::with_capacity(dirs.len());

        // Seed tasks in reverse so popping from the back visits dirs[0] first.
        for path in dirs {
            if job.is_cancelled() {
                return;
            }
            if local_only {
                let real = std::fs::canonicalize(&path).ok();
                let check = real.as_deref().unwrap_or(&path);
                if sys::is_cloud_storage(&path)
                    || sys::is_cloud_storage(check)
                    || !sys::is_local_volume(check)
                {
                    job.items_done.fetch_add(1, Relaxed);
                    continue;
                }
            }
            let Ok(meta) = std::fs::metadata(&path) else {
                job.items_done.fetch_add(1, Relaxed);
                continue;
            };
            if !meta.is_dir() {
                cache_insert(path, Measured { bytes: meta.len(), estimated: false });
                job.items_done.fetch_add(1, Relaxed);
                continue;
            }
            let idx = roots.len();
            roots.push(RootAcc::new(path.clone(), sys::device(&meta), 1, budget));
            initial_tasks.push((idx, path));
        }
        if roots.is_empty() {
            return;
        }
        initial_tasks.reverse();

        let queue = Mutex::new(WorkQueue { tasks: initial_tasks, busy: 0, waiting: 0 });
        let waiting = AtomicUsize::new(0);
        let ready = Condvar::new();
        // 4 threads match APFS VFS scaling best; more threads contend on mount locks.
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(4);

        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    run_worker(&roots, &queue, &waiting, &ready, job, true, local_only);
                });
            }
        });
    })
}

/// Total bytes of the files under `root`, or `None` if cancelled. Unreadable
/// folders count as empty. Links are not followed, other volumes are not
/// entered, and a file with several hard links counts once.
pub fn measure(root: &Path, job: &State) -> Option<u64> {
    measure_tree(root, job, false, false).map(|m| m.bytes)
}

/// Size and newest working-tree modification from the same directory walk.
#[derive(Clone, Copy, Debug)]
pub struct Checkout {
    pub bytes: u64,
    pub modified: i64,
    pub estimated: bool,
}

impl RootAcc {
    fn summary(&self) -> Checkout {
        Checkout {
            bytes: self.total.load(Relaxed),
            modified: self.modified.as_ref().map_or(0, |m| m.load(Relaxed)),
            estimated: self.incomplete.load(Relaxed),
        }
    }
}

pub fn measure_checkout(root: &Path, job: &State, local_only: bool) -> Option<Checkout> {
    if local_only {
        let real = std::fs::canonicalize(root).ok()?;
        if sys::is_cloud_storage(root) || sys::is_cloud_storage(&real) || !sys::is_local_volume(&real) {
            return None;
        }
    }
    measure_tree(root, job, true, local_only)
}

fn measure_tree(root: &Path, job: &State, checkout: bool, local_only: bool) -> Option<Checkout> {
    // A link to a folder shows the size of the folder it leads to.
    let root_meta = std::fs::metadata(root).ok()?;
    if !root_meta.is_dir() {
        return Some(Checkout {
            bytes: root_meta.len(),
            modified: sys::system_time_to_millis(root_meta.modified()),
            estimated: false,
        });
    }
    let device = sys::device(&root_meta);

    let mut acc = RootAcc::new(root.to_owned(), device, 0, None);
    if checkout {
        acc.modified = Some(AtomicI64::new(sys::system_time_to_millis(root_meta.modified())));
    }

    // Scan the top level on this thread first so small/flat folders pay zero
    // thread-spawn overhead.
    let mut subdirs = Vec::new();
    let mut local_total = 0u64;
    let mut local_linked = Vec::new();
    let mut prefix = Vec::with_capacity(256);
    scan_one(root, &acc, job, local_only, &mut prefix, &mut local_total, &mut local_linked, &mut subdirs);
    if job.is_cancelled() {
        return None;
    }
    acc.total.fetch_add(local_total, Relaxed);
    if !local_linked.is_empty() {
        let mut linked = acc.linked.lock().unwrap_or_else(|e| e.into_inner());
        for (id, bytes) in local_linked {
            if linked.insert(id) {
                acc.total.fetch_add(bytes, Relaxed);
            }
        }
    }

    if subdirs.is_empty() {
        return Some(acc.summary());
    }

    let roots = [acc];
    roots[0].pending.store(subdirs.len(), Relaxed);
    let tasks: Vec<(usize, PathBuf)> = subdirs.into_iter().map(|d| (0, d)).collect();
    let workers = tasks.len().min(std::thread::available_parallelism().map_or(4, |n| n.get()).min(4));

    let queue = Mutex::new(WorkQueue { tasks, busy: 0, waiting: 0 });
    let waiting = AtomicUsize::new(0);
    let ready = Condvar::new();

    if workers <= 1 {
        run_worker(&roots, &queue, &waiting, &ready, job, false, local_only);
    } else {
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    run_worker(&roots, &queue, &waiting, &ready, job, false, local_only);
                });
            }
        });
    }

    if job.is_cancelled() {
        None
    } else {
        Some(roots[0].summary())
    }
}

fn run_worker(
    roots: &[RootAcc],
    queue: &Mutex<WorkQueue>,
    waiting: &AtomicUsize,
    ready: &Condvar,
    job: &State,
    publish: bool,
    local_only: bool,
) {
    struct BusyGuard<'a> {
        queue: &'a Mutex<WorkQueue>,
        ready: &'a Condvar,
        active: bool,
    }
    impl Drop for BusyGuard<'_> {
        fn drop(&mut self) {
            if self.active {
                let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
                q.busy = q.busy.saturating_sub(1);
                self.ready.notify_all();
            }
        }
    }

    let mut subdirs = Vec::new();
    let mut local_linked = Vec::new();
    let mut local_tasks: Vec<(usize, PathBuf)> = Vec::new();
    let mut prefix = Vec::with_capacity(256);
    let mut guard = BusyGuard { queue, ready, active: false };

    let mut current: Option<(usize, PathBuf)> = None;
    loop {
        let (root_idx, dir) = match current.take() {
            Some(task) => task,
            None => {
                let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if job.is_cancelled() || (q.tasks.is_empty() && q.busy == 0) {
                        ready.notify_all();
                        return;
                    }
                    if let Some(task) = q.tasks.pop() {
                        q.busy += 1;
                        guard.active = true;
                        break task;
                    }
                    q.waiting += 1;
                    waiting.store(q.waiting, Release);
                    q = ready.wait(q).unwrap_or_else(|e| e.into_inner());
                    q.waiting -= 1;
                    waiting.store(q.waiting, Release);
                }
            }
        };

        let root = &roots[root_idx];
        subdirs.clear();
        local_linked.clear();
        if !root.budget_exceeded() {
            let mut local_total = 0u64;
            scan_one(
                &dir,
                root,
                job,
                local_only,
                &mut prefix,
                &mut local_total,
                &mut local_linked,
                &mut subdirs,
            );

            if local_total > 0 {
                root.total.fetch_add(local_total, Relaxed);
            }
            if !local_linked.is_empty() {
                let mut linked = root.linked.lock().unwrap_or_else(|e| e.into_inner());
                let mut extra = 0u64;
                for (id, bytes) in local_linked.drain(..) {
                    if linked.insert(id) {
                        extra += bytes;
                    }
                }
                if extra > 0 {
                    root.total.fetch_add(extra, Relaxed);
                }
            }
        }

        let capped = root.budget.is_some() && root.incomplete.load(Relaxed);
        if capped {
            subdirs.clear();
        }
        let added = subdirs.len();
        if added > 0 {
            root.pending.fetch_add(added, Relaxed);
        }
        // Decrement after adding children so pending never hits 0 prematurely.
        let prev = root.pending.fetch_sub(1, AcqRel);
        if publish && prev == 1 && !job.is_cancelled() {
            cache_insert(
                root.path.clone(),
                Measured {
                    bytes: root.total.load(Relaxed),
                    estimated: root.incomplete.load(Relaxed),
                },
            );
            job.items_done.fetch_add(1, Relaxed);
            job.notify_now();
        }

        if !job.is_cancelled() {
            for sub in subdirs.drain(..) {
                local_tasks.push((root_idx, sub));
            }
            // Share excess local tasks only when another worker is idle.
            if local_tasks.len() > 1 && waiting.load(Acquire) > 0 {
                let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                if q.waiting > 0 {
                    let keep = (local_tasks.len() / 2).max(1);
                    q.tasks.extend(local_tasks.drain(keep..));
                    if q.waiting == 1 {
                        ready.notify_one();
                    } else {
                        ready.notify_all();
                    }
                }
            }
            if let Some(next) = local_tasks.pop() {
                current = Some(next);
                continue;
            }
        } else {
            subdirs.clear();
            local_tasks.clear();
        }

        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
        q.busy -= 1;
        guard.active = false;
        if job.is_cancelled() || (q.tasks.is_empty() && q.busy == 0) {
            ready.notify_all();
            return;
        }
        if let Some(next) = q.tasks.pop() {
            q.busy += 1;
            guard.active = true;
            current = Some(next);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_one(
    dir: &Path,
    root: &RootAcc,
    job: &State,
    local_only: bool,
    prefix: &mut Vec<u8>,
    local_total: &mut u64,
    local_linked: &mut Vec<((u64, u64), u64)>,
    subdirs: &mut Vec<PathBuf>,
) {
    prefix.clear();
    let dir_bytes = dir.as_os_str().as_bytes();
    prefix.extend_from_slice(dir_bytes);
    if !prefix.ends_with(b"/") {
        prefix.push(b'/');
    }
    let has_budget = root.budget.is_some();
    let mut seen_here = 0usize;
    // Git bookkeeping takes space, but refreshing the index must not date the project.
    let date = root.modified.as_ref().filter(|_| {
        !dir.strip_prefix(&root.path).unwrap_or(dir).iter().any(|part| part == ".git")
    });
    let mode = if date.is_some() { sys::ScanMode::Checkout } else { sys::ScanMode::Size };
    let mut newest = 0;
    let result = sys::read_dir_bulk(dir, mode, |item| {
        if job.is_cancelled() {
            return false;
        }
        if has_budget {
            seen_here += 1;
            // Flush entry counts in small batches to keep atomic contention low.
            if seen_here & 63 == 0 {
                root.entries.fetch_add(64, Relaxed);
                if root.budget_exceeded() {
                    return false;
                }
            }
        }
        if date.is_some() && item.name != b".git" && item.name != b".DS_Store" {
            newest = newest.max(item.modified);
        }
        if item.is_dir {
            if !item.is_mountpoint && item.dev == root.device {
                let sub = join_bytes(prefix, item.name);
                if !local_only || !sys::is_cloud_storage(&sub) {
                    subdirs.push(sub);
                } else {
                    root.incomplete.store(true, Relaxed);
                }
            }
        } else if item.link_count < 2 {
            *local_total += item.size;
        } else {
            local_linked.push(((item.dev, item.ino), item.size));
        }
        true
    });
    if result.is_err() && root.modified.is_some() {
        root.incomplete.store(true, Relaxed);
    }
    if let Some(date) = date {
        date.fetch_max(newest, Relaxed);
    }
    if has_budget {
        let rem = seen_here & 63;
        if rem > 0 {
            root.entries.fetch_add(rem, Relaxed);
            // If we hit the entry budget right at the end of a directory with
            // unvisited subdirectories, mark it estimated so they aren't missed silently.
            if !subdirs.is_empty() {
                root.budget_exceeded();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn checkout_dates_follow_nested_edits_but_not_git_bookkeeping() {
        let dir = sys::test_dir("checkout");
        fs::create_dir_all(dir.join("src/lib")).unwrap();
        fs::create_dir_all(dir.join(".git/logs")).unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(3600);
        for (name, time) in [("src/lib/file", later), (".git/logs/HEAD", later + Duration::from_secs(60))] {
            let path = dir.join(name);
            fs::write(&path, [1; 100]).unwrap();
            fs::File::open(path).unwrap().set_modified(time).unwrap();
        }
        fs::hard_link(dir.join("src/lib/file"), dir.join("another")).unwrap();
        let m = measure_checkout(&dir, &State::default(), true).unwrap();
        assert_eq!(m.bytes, 200);
        assert!(!m.estimated);
        assert_eq!(m.modified, sys::system_time_to_millis(Ok(later)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn adds_up_nested_files_once() {
        let dir = sys::test_dir("size");
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::write(dir.join("a/one"), [0; 100]).unwrap();
        fs::write(dir.join("a/b/two"), [0; 50]).unwrap();
        fs::hard_link(dir.join("a/one"), dir.join("a/b/again")).unwrap();
        let job = start(vec![dir.clone()]);
        job.wait();
        assert_eq!(cached_info(&dir), Some(Measured { bytes: 150, estimated: false }));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn parallel_single_folder_matches_exact_bytes() {
        let dir = sys::test_dir("size-parallel");
        let mut expected = 0u64;
        for d in 0..20 {
            let sub = dir.join(format!("sub_{d}"));
            fs::create_dir_all(&sub).unwrap();
            for f in 0..25 {
                let len = (d * 10 + f + 1) as usize;
                fs::write(sub.join(format!("f_{f}.bin")), vec![1u8; len]).unwrap();
                expected += len as u64;
            }
        }
        // Add a symlink to a directory (must not be followed).
        std::os::unix::fs::symlink(dir.join("sub_0"), dir.join("loop_link")).unwrap();
        let link_len = dir.join("loop_link").symlink_metadata().unwrap().len();
        expected += link_len;

        let state = State::default();
        assert_eq!(measure(&dir, &state), Some(expected));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn budgeted_walk_marks_large_folders_estimated_and_small_ones_exact() {
        let dir = sys::test_dir("size-budget");
        let small = dir.join("small");
        let big = dir.join("big");
        fs::create_dir_all(&small).unwrap();
        for f in 0..5 {
            fs::write(small.join(format!("f_{f}.bin")), [1u8; 40]).unwrap();
        }
        for d in 0..10 {
            let sub = big.join(format!("d_{d}"));
            fs::create_dir_all(&sub).unwrap();
            for f in 0..25 {
                fs::write(sub.join(format!("f_{f}.bin")), [1u8; 100]).unwrap();
            }
        }
        let budget = Budget { max_entries: 64, max_duration: Duration::from_secs(5) };
        let job = start_with_budget(vec![small.clone(), big.clone()], budget);
        job.wait();
        assert_eq!(cached_info(&small), Some(Measured { bytes: 200, estimated: false }));
        let big_info = cached_info(&big).expect("big folder measured");
        assert!(big_info.estimated, "expected big folder to hit budget");
        assert!(big_info.bytes > 0 && big_info.bytes < 10 * 25 * 100);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_local_volume_and_cloud_storage_paths() {
        let dir = sys::test_dir("size-local");
        assert!(sys::is_local_volume(&dir));
        assert!(!sys::is_cloud_storage(&dir));
        assert!(sys::is_cloud_storage(Path::new("/Users/me/Library/CloudStorage/GoogleDrive")));
        assert!(sys::is_cloud_storage(Path::new("/Users/me/Library/Mobile Documents/com~apple~CloudDocs")));
        assert!(!sys::is_cloud_storage(Path::new("/Users/me/Library/CloudStorageBackup")));
        fs::remove_dir_all(dir).unwrap();
    }
}
