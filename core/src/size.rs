//! Adding up what folders contain, using bulk reads and all available cores.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{
    AtomicBool, AtomicU64, AtomicUsize,
    Ordering::{AcqRel, Relaxed},
};
use std::sync::{Condvar, LazyLock, Mutex};

use crate::job::{Job, State};
use crate::listing::{dir_prefix, join_bytes};
use crate::sys;

/// The last known size of each folder. Listings read it so size columns fill in
/// at once and "sort by size" works on folders; every visit measures again.
static CACHE: LazyLock<Mutex<HashMap<PathBuf, u64>>> = LazyLock::new(Default::default);
static HAS_CACHED: AtomicBool = AtomicBool::new(false);

pub fn has_cached() -> bool {
    HAS_CACHED.load(Relaxed)
}

pub fn cached(dir: &Path) -> Option<u64> {
    if !HAS_CACHED.load(Relaxed) {
        return None;
    }
    CACHE.lock().unwrap().get(dir).copied()
}

const MAX_CACHED_FOLDERS: usize = 16_384;

fn cache_insert(dir: PathBuf, size: u64) {
    let mut cache = CACHE.lock().unwrap();
    if cache.len() >= MAX_CACHED_FOLDERS && !cache.contains_key(&dir) {
        cache.clear();
    }
    cache.insert(dir, size);
    HAS_CACHED.store(true, Relaxed);
}

struct RootAcc {
    path: PathBuf,
    device: u64,
    total: AtomicU64,
    pending: AtomicUsize,
    linked: Mutex<HashSet<(u64, u64)>>,
}

struct WorkQueue {
    /// Stack (LIFO) so workers finish one root quickly while sharing deep trees.
    tasks: Vec<(usize, PathBuf)>,
    busy: usize,
}

/// Measure `dirs` in parallel — both across multiple folders and within a
/// single large folder — storing each in the cache as soon as it finishes.
pub fn start(dirs: Vec<PathBuf>) -> Job {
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
            let Ok(meta) = std::fs::metadata(&path) else {
                job.items_done.fetch_add(1, Relaxed);
                continue;
            };
            if !meta.is_dir() {
                cache_insert(path, meta.len());
                job.items_done.fetch_add(1, Relaxed);
                continue;
            }
            let idx = roots.len();
            roots.push(RootAcc {
                device: sys::device(&meta),
                total: AtomicU64::new(0),
                pending: AtomicUsize::new(1),
                linked: Mutex::default(),
                path: path.clone(),
            });
            initial_tasks.push((idx, path));
        }
        if roots.is_empty() {
            return;
        }
        initial_tasks.reverse();

        let queue = Mutex::new(WorkQueue { tasks: initial_tasks, busy: 0 });
        let ready = Condvar::new();
        // 4 threads match APFS VFS scaling best; more threads contend on mount locks.
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(4);

        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    run_worker(&roots, &queue, &ready, job, true);
                });
            }
        });
    })
}

/// Total bytes of the files under `root`, or `None` if cancelled. Unreadable
/// folders count as empty. Links are not followed, other volumes are not
/// entered, and a file with several hard links counts once.
pub fn measure(root: &Path, job: &State) -> Option<u64> {
    // A link to a folder shows the size of the folder it leads to.
    let root_meta = std::fs::metadata(root).ok()?;
    if !root_meta.is_dir() {
        return Some(root_meta.len());
    }
    let device = sys::device(&root_meta);

    let acc = RootAcc {
        path: root.to_owned(),
        device,
        total: AtomicU64::new(0),
        pending: AtomicUsize::new(0),
        linked: Mutex::default(),
    };

    // Scan the top level on this thread first so small/flat folders pay zero
    // thread-spawn overhead.
    let mut subdirs = Vec::new();
    let mut local_total = 0u64;
    let mut local_linked = Vec::new();
    scan_one(root, device, job, &mut local_total, &mut local_linked, &mut subdirs);
    if job.is_cancelled() {
        return None;
    }
    acc.total.fetch_add(local_total, Relaxed);
    if !local_linked.is_empty() {
        let mut linked = acc.linked.lock().unwrap();
        for (id, bytes) in local_linked {
            if linked.insert(id) {
                acc.total.fetch_add(bytes, Relaxed);
            }
        }
    }

    if subdirs.is_empty() {
        return Some(acc.total.load(Relaxed));
    }

    let roots = [acc];
    roots[0].pending.store(subdirs.len(), Relaxed);
    let tasks: Vec<(usize, PathBuf)> = subdirs.into_iter().map(|d| (0, d)).collect();
    let workers = tasks.len().min(std::thread::available_parallelism().map_or(4, |n| n.get()).min(4));

    let queue = Mutex::new(WorkQueue { tasks, busy: 0 });
    let ready = Condvar::new();

    if workers <= 1 {
        run_worker(&roots, &queue, &ready, job, false);
    } else {
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    run_worker(&roots, &queue, &ready, job, false);
                });
            }
        });
    }

    if job.is_cancelled() {
        None
    } else {
        Some(roots[0].total.load(Relaxed))
    }
}

fn run_worker(
    roots: &[RootAcc],
    queue: &Mutex<WorkQueue>,
    ready: &Condvar,
    job: &State,
    publish: bool,
) {
    let mut subdirs = Vec::new();
    let mut local_linked = Vec::new();

    let mut q = queue.lock().unwrap();
    loop {
        if job.is_cancelled() || (q.tasks.is_empty() && q.busy == 0) {
            ready.notify_all();
            return;
        }
        let Some((root_idx, dir)) = q.tasks.pop() else {
            q = ready.wait(q).unwrap();
            continue;
        };
        q.busy += 1;
        drop(q);

        let root = &roots[root_idx];
        let mut local_total = 0u64;
        subdirs.clear();
        local_linked.clear();
        scan_one(&dir, root.device, job, &mut local_total, &mut local_linked, &mut subdirs);

        if local_total > 0 {
            root.total.fetch_add(local_total, Relaxed);
        }
        if !local_linked.is_empty() {
            let mut linked = root.linked.lock().unwrap();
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

        let added = subdirs.len();
        if added > 0 {
            root.pending.fetch_add(added, Relaxed);
        }
        // Decrement after adding children so pending never hits 0 prematurely.
        let prev = root.pending.fetch_sub(1, AcqRel);
        if publish && prev == 1 && !job.is_cancelled() {
            cache_insert(root.path.clone(), root.total.load(Relaxed));
            job.items_done.fetch_add(1, Relaxed);
            job.notify_now();
        }

        q = queue.lock().unwrap();
        if !subdirs.is_empty() && !job.is_cancelled() {
            for sub in subdirs.drain(..) {
                q.tasks.push((root_idx, sub));
            }
            ready.notify_all();
        }
        q.busy -= 1;
        if q.tasks.is_empty() && q.busy == 0 {
            ready.notify_all();
        }
    }
}

fn scan_one(
    dir: &Path,
    device: u64,
    job: &State,
    local_total: &mut u64,
    local_linked: &mut Vec<((u64, u64), u64)>,
    subdirs: &mut Vec<PathBuf>,
) {
    let prefix = dir_prefix(dir);
    let _ = sys::read_dir_bulk(dir, sys::ScanMode::Size, |item| {
        if job.is_cancelled() {
            return false;
        }
        if item.is_dir {
            if !item.is_mountpoint && item.dev == device {
                subdirs.push(join_bytes(&prefix, item.name));
            }
        } else if item.link_count < 2 {
            *local_total += item.size;
        } else {
            local_linked.push(((item.dev, item.ino), item.size));
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn adds_up_nested_files_once() {
        let dir = sys::test_dir("size");
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::write(dir.join("a/one"), [0; 100]).unwrap();
        fs::write(dir.join("a/b/two"), [0; 50]).unwrap();
        fs::hard_link(dir.join("a/one"), dir.join("a/b/again")).unwrap();
        let job = start(vec![dir.clone()]);
        job.wait();
        assert_eq!(cached(&dir), Some(150));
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
}
