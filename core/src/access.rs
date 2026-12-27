//! Remembering how often and how recently files and folders are opened.
//! Listings and searches read this in-memory table so sorting and filtering by
//! access works immediately alongside filesystem access timestamps.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};

use crate::fuzzy;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// How many times this item was opened or visited in Found.
    pub count: u32,
    /// Last time it was opened or visited in Found, in milliseconds since 1970.
    pub last_ms: i64,
}

const MAX_ENTRIES: usize = 8_192;

static TABLE: LazyLock<Mutex<HashMap<PathBuf, Stats>>> = LazyLock::new(Default::default);
static HAS_ANY: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn has_any() -> bool {
    HAS_ANY.load(Relaxed)
}

pub fn count() -> usize {
    if !HAS_ANY.load(Relaxed) {
        return 0;
    }
    TABLE.lock().unwrap().len()
}

pub fn clear() {
    TABLE.lock().unwrap().clear();
    HAS_ANY.store(false, Relaxed);
}

pub fn get(path: &Path) -> Option<Stats> {
    if !HAS_ANY.load(Relaxed) {
        return None;
    }
    TABLE.lock().unwrap().get(path).copied()
}

/// Record one open/visit of `path` at `now_ms` (milliseconds since 1970).
pub fn record(path: &Path, now_ms: i64) -> Stats {
    if !path.is_absolute() {
        return Stats::default();
    }
    let mut table = TABLE.lock().unwrap();
    let entry = table.entry(path.to_path_buf()).or_default();
    entry.count = entry.count.saturating_add(1);
    entry.last_ms = entry.last_ms.max(now_ms);
    let updated = *entry;
    if table.len() > MAX_ENTRIES {
        prune(&mut table, now_ms);
    }
    HAS_ANY.store(true, Relaxed);
    updated
}

/// Merge saved or imported stats without decreasing existing counts or dates.
pub fn seed(entries: impl IntoIterator<Item = (PathBuf, Stats)>) {
    let mut table = TABLE.lock().unwrap();
    let mut latest = 0i64;
    for (path, stats) in entries {
        if !path.is_absolute() || (stats.count == 0 && stats.last_ms == 0) {
            continue;
        }
        latest = latest.max(stats.last_ms);
        let target = table.entry(path).or_default();
        target.count = target.count.max(stats.count);
        target.last_ms = target.last_ms.max(stats.last_ms);
    }
    if table.len() > MAX_ENTRIES {
        prune(&mut table, latest);
    }
    if !table.is_empty() {
        HAS_ANY.store(true, Relaxed);
    }
}

/// Current snapshot for persistence.
pub fn snapshot() -> Vec<(PathBuf, Stats)> {
    if !HAS_ANY.load(Relaxed) {
        return Vec::new();
    }
    TABLE.lock().unwrap().iter().map(|(p, &s)| (p.clone(), s)).collect()
}

/// Relocate stats when a file or folder is moved or renamed.
pub fn moved(from: &Path, to: &Path) {
    if from == to || !HAS_ANY.load(Relaxed) {
        return;
    }
    relocate(|path| {
        let rest = path.strip_prefix(from).ok()?;
        Some(if rest.as_os_str().is_empty() {
            to.to_path_buf()
        } else {
            to.join(rest)
        })
    })
}

/// Apply a batch of renames to the original paths, including swaps.
pub fn relocate(place: impl Fn(&Path) -> Option<PathBuf>) {
    if !HAS_ANY.load(Relaxed) {
        return;
    }
    let mut table = TABLE.lock().unwrap();
    let mut changed = Vec::new();
    table.retain(|path, stats| {
        if let Some(new) = place(path) {
            changed.push((new, *stats));
            false
        } else {
            true
        }
    });
    for (new, stats) in changed {
        let target = table.entry(new).or_default();
        target.count = target.count.saturating_add(stats.count);
        target.last_ms = target.last_ms.max(stats.last_ms);
    }
}

fn prune(table: &mut HashMap<PathBuf, Stats>, now_ms: i64) {
    use std::cmp::Reverse;
    let now_s = now_ms / 1000;
    let mut ranked: Vec<(PathBuf, i32, u32, i64)> = table
        .iter()
        .map(|(p, s)| {
            let age = (now_s - s.last_ms / 1000).max(0);
            let score = fuzzy::frecency_score(s.count, age);
            (p.clone(), score, s.count, s.last_ms)
        })
        .collect();
    ranked.sort_by_key(|(_, score, count, last)| Reverse((*score, *count, *last)));
    let keep: HashSet<PathBuf> = ranked.into_iter().take(MAX_ENTRIES).map(|(p, ..)| p).collect();
    table.retain(|p, _| keep.contains(p));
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
        assert_eq!(record(&a, 1_000), Stats { count: 1, last_ms: 1_000 });
        assert_eq!(record(&a, 2_000), Stats { count: 2, last_ms: 2_000 });
        assert_eq!(get(&a), Some(Stats { count: 2, last_ms: 2_000 }));

        moved(&a, &b);
        assert_eq!(get(&a), None);
        assert_eq!(get(&b), Some(Stats { count: 2, last_ms: 2_000 }));

        seed([(b.clone(), Stats { count: 5, last_ms: 1_500 })]);
        assert_eq!(get(&b), Some(Stats { count: 5, last_ms: 2_000 }));
        let _ = std::fs::remove_dir_all(dir);
    }
}
