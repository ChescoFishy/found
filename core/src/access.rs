//! Remembering how often and how recently files and folders are opened.
//! Listings and searches read this in-memory table so sorting and filtering by
//! access works immediately alongside filesystem access timestamps.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, RwLock};

use crate::fuzzy;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// How many times this item was opened or visited in Found.
    pub count: u32,
    /// Last time it was opened or visited in Found, in milliseconds since 1970.
    pub last_ms: i64,
}

const MAX_ENTRIES: usize = 8_192;

#[derive(Default)]
struct Table {
    /// Indexed by parent directory -> entry name so listing a folder with
    /// thousands of files does a single O(1) directory lookup instead of
    /// locking and hashing every entry path.
    by_parent: HashMap<PathBuf, HashMap<OsString, Stats>>,
    total: usize,
}

static TABLE: LazyLock<RwLock<Table>> = LazyLock::new(Default::default);
static HAS_ANY: AtomicBool = AtomicBool::new(false);

#[inline]
fn split_path(path: &Path) -> (&Path, &OsStr) {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => (parent, name),
        _ => (Path::new(""), path.as_os_str()),
    }
}

#[inline]
fn join_key(parent: &Path, name: &OsStr) -> PathBuf {
    if parent.as_os_str().is_empty() {
        PathBuf::from(name)
    } else {
        parent.join(name)
    }
}

impl Table {
    fn get(&self, path: &Path) -> Option<Stats> {
        let (parent, name) = split_path(path);
        self.by_parent.get(parent)?.get(name).copied()
    }

    fn insert_or_merge(&mut self, path: &Path, update: impl FnOnce(&mut Stats)) -> Stats {
        let (parent, name) = split_path(path);
        let dir = match self.by_parent.get_mut(parent) {
            Some(dir) => dir,
            None => self.by_parent.entry(parent.to_path_buf()).or_default(),
        };
        let before = dir.len();
        let entry = match dir.get_mut(name) {
            Some(entry) => entry,
            None => dir.entry(name.to_os_string()).or_default(),
        };
        update(entry);
        let updated = *entry;
        self.total += dir.len() - before;
        updated
    }

    fn prune(&mut self, now_ms: i64) {
        use std::cmp::Reverse;
        const PRUNE_TARGET: usize = MAX_ENTRIES * 3 / 4;
        let now_s = now_ms / 1000;
        let mut ranked: Vec<(PathBuf, i32, u32, i64)> = Vec::with_capacity(self.total);
        for (parent, children) in &self.by_parent {
            for (name, s) in children {
                let age = (now_s - s.last_ms / 1000).max(0);
                let score = fuzzy::frecency_score(s.count, age);
                ranked.push((join_key(parent, name), score, s.count, s.last_ms));
            }
        }
        if ranked.len() <= MAX_ENTRIES {
            return;
        }
        ranked.select_nth_unstable_by_key(PRUNE_TARGET, |(_, score, count, last)| {
            Reverse((*score, *count, *last))
        });
        let keep: HashSet<PathBuf> =
            ranked.into_iter().take(PRUNE_TARGET).map(|(p, ..)| p).collect();
        self.total = 0;
        self.by_parent.retain(|parent, children| {
            children.retain(|name, _| keep.contains(&join_key(parent, name)));
            self.total += children.len();
            !children.is_empty()
        });
    }
}

pub fn count() -> usize {
    if !HAS_ANY.load(Relaxed) {
        return 0;
    }
    TABLE.read().unwrap_or_else(|e| e.into_inner()).total
}

pub fn clear() {
    let mut table = TABLE.write().unwrap_or_else(|e| e.into_inner());
    table.by_parent.clear();
    table.total = 0;
    HAS_ANY.store(false, Relaxed);
}

pub(crate) fn get(path: &Path) -> Option<Stats> {
    if !HAS_ANY.load(Relaxed) {
        return None;
    }
    TABLE.read().unwrap_or_else(|e| e.into_inner()).get(path)
}

/// Snapshot of tracked children directly inside `dir`, or `None` if nothing in
/// `dir` has recorded access stats (the common case, O(1) with one read lock).
pub(crate) fn dir_snapshot(dir: &Path) -> Option<HashMap<OsString, Stats>> {
    if !HAS_ANY.load(Relaxed) {
        return None;
    }
    TABLE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .by_parent
        .get(dir)
        .cloned()
}

/// Record one open/visit of `path` at `now_ms` (milliseconds since 1970).
pub fn record(path: &Path, now_ms: i64) -> Stats {
    if !path.is_absolute() {
        return Stats::default();
    }
    let mut table = TABLE.write().unwrap_or_else(|e| e.into_inner());
    let updated = table.insert_or_merge(path, |entry| {
        entry.count = entry.count.saturating_add(1);
        entry.last_ms = entry.last_ms.max(now_ms);
    });
    if table.total > MAX_ENTRIES {
        table.prune(now_ms);
    }
    HAS_ANY.store(table.total > 0, Relaxed);
    updated
}

/// Merge saved or imported stats without decreasing existing counts or dates.
pub fn seed(entries: impl IntoIterator<Item = (PathBuf, Stats)>) {
    let mut table = TABLE.write().unwrap_or_else(|e| e.into_inner());
    let mut latest = 0i64;
    for (path, stats) in entries {
        if !path.is_absolute() || (stats.count == 0 && stats.last_ms == 0) {
            continue;
        }
        latest = latest.max(stats.last_ms);
        table.insert_or_merge(&path, |target| {
            target.count = target.count.max(stats.count);
            target.last_ms = target.last_ms.max(stats.last_ms);
        });
    }
    if table.total > MAX_ENTRIES {
        table.prune(latest);
    }
    if table.total > 0 {
        HAS_ANY.store(true, Relaxed);
    }
}

/// Current snapshot for persistence.
pub fn snapshot() -> Vec<(PathBuf, Stats)> {
    if !HAS_ANY.load(Relaxed) {
        return Vec::new();
    }
    let table = TABLE.read().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::with_capacity(table.total);
    for (parent, children) in &table.by_parent {
        for (name, &stats) in children {
            out.push((join_key(parent, name), stats));
        }
    }
    out
}

/// Relocate stats when a file or folder is moved or renamed.
pub fn moved(from: &Path, to: &Path) {
    if from == to || !to.is_absolute() || !HAS_ANY.load(Relaxed) {
        return;
    }
    let mut table = TABLE.write().unwrap_or_else(|e| e.into_inner());
    let mut relocated = Vec::new();

    // 1. Entry for `from` itself.
    let (from_parent, from_name) = split_path(from);
    let mut removed_self = false;
    let mut remove_parent = false;
    if let Some(dir) = table.by_parent.get_mut(from_parent) {
        if let Some(stats) = dir.remove(from_name) {
            removed_self = true;
            relocated.push((to.to_path_buf(), stats));
            remove_parent = dir.is_empty();
        }
    }
    if removed_self {
        table.total -= 1;
    }
    if remove_parent {
        table.by_parent.remove(from_parent);
    }

    // 2. Entries whose parent is `from` or inside `from`.
    let affected_parents: Vec<PathBuf> = table
        .by_parent
        .keys()
        .filter(|p| p.starts_with(from))
        .cloned()
        .collect();
    for old_parent in affected_parents {
        let Some(children) = table.by_parent.remove(&old_parent) else {
            continue;
        };
        table.total -= children.len();
        let rest = old_parent.strip_prefix(from).unwrap();
        let new_parent = if rest.as_os_str().is_empty() {
            to.to_path_buf()
        } else {
            to.join(rest)
        };
        for (name, stats) in children {
            relocated.push((new_parent.join(name), stats));
        }
    }

    for (new_path, stats) in relocated {
        table.insert_or_merge(&new_path, |target| {
            target.count = target.count.saturating_add(stats.count);
            target.last_ms = target.last_ms.max(stats.last_ms);
        });
    }
    HAS_ANY.store(table.total > 0, Relaxed);
}

/// Apply a batch of renames to the original paths, including swaps.
pub fn relocate(place: impl Fn(&Path) -> Option<PathBuf>) {
    if !HAS_ANY.load(Relaxed) {
        return;
    }
    let mut table = TABLE.write().unwrap_or_else(|e| e.into_inner());
    let mut changed = Vec::new();
    let mut remaining = 0usize;
    table.by_parent.retain(|parent, children| {
        children.retain(|name, stats| {
            let full = join_key(parent, name);
            if let Some(new) = place(&full) {
                if new.is_absolute() {
                    changed.push((new, *stats));
                }
                false
            } else {
                true
            }
        });
        remaining += children.len();
        !children.is_empty()
    });
    table.total = remaining;
    for (new_path, stats) in changed {
        table.insert_or_merge(&new_path, |target| {
            target.count = target.count.saturating_add(stats.count);
            target.last_ms = target.last_ms.max(stats.last_ms);
        });
    }
    HAS_ANY.store(table.total > 0, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_of_renames_counts_each_visit_once() {
        let dir = crate::sys::test_dir("access-chain");
        let [a, b, c] = ["a", "b", "c"].map(|name| dir.join(name));
        record(&a, 1_000);
        record(&b, 2_000);
        relocate(|p| {
            if p == a {
                Some(b.clone())
            } else if p == b {
                Some(c.clone())
            } else {
                None
            }
        });
        assert_eq!(get(&a), None);
        assert_eq!(get(&b).unwrap().last_ms, 1_000);
        assert_eq!(get(&c).unwrap().last_ms, 2_000);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn records_relocates_and_merges_stats() {
        let dir = crate::sys::test_dir("access-stats");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        let sub = dir.join("sub");
        let child = sub.join("nested.txt");
        let moved_sub = dir.join("sub_moved");
        assert_eq!(record(&a, 1_000), Stats { count: 1, last_ms: 1_000 });
        assert_eq!(record(&a, 2_000), Stats { count: 2, last_ms: 2_000 });
        assert_eq!(get(&a), Some(Stats { count: 2, last_ms: 2_000 }));
        assert_eq!(
            dir_snapshot(&dir).and_then(|m| m.get(OsStr::new("a.txt")).copied()),
            Some(Stats { count: 2, last_ms: 2_000 })
        );

        moved(&a, &b);
        assert_eq!(get(&a), None);
        assert_eq!(get(&b), Some(Stats { count: 2, last_ms: 2_000 }));

        record(&sub, 3_000);
        record(&child, 3_500);
        moved(&sub, &moved_sub);
        assert_eq!(get(&sub), None);
        assert_eq!(get(&child), None);
        assert_eq!(get(&moved_sub), Some(Stats { count: 1, last_ms: 3_000 }));
        assert_eq!(get(&moved_sub.join("nested.txt")), Some(Stats { count: 1, last_ms: 3_500 }));

        seed([(b.clone(), Stats { count: 5, last_ms: 1_500 })]);
        assert_eq!(get(&b), Some(Stats { count: 5, last_ms: 2_000 }));
        let _ = std::fs::remove_dir_all(dir);
    }
}
