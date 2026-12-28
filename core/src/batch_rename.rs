//! Planning and safely applying batch renames.
//!
//! Planning detects invalid names, duplicate targets and collisions with
//! existing files while allowing swaps (a→b, b→a), chains (a→b, b→c) and
//! case-only renames (a→A). Execution uses a two-phase exclusive rename with
//! rollback so nothing is ever overwritten or left half-done.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::{name, sys};

#[derive(Clone, Debug)]
pub enum BatchMode {
    Replace {
        find: String,
        replace: String,
        case_sensitive: bool,
    },
    Add {
        text: String,
        after_name: bool,
    },
    Format {
        base_name: String,
        start_number: i64,
        padding: u32,
        after_name: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RenameConflict {
    None,
    InvalidName,
    DuplicateTarget,
    AlreadyExists,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedRename {
    pub from: PathBuf,
    pub to: PathBuf,
    pub new_name: String,
    pub unchanged: bool,
    pub conflict: RenameConflict,
}

/// Compute proposed destinations and flag any conflicts before touching disk.
pub fn plan(items: &[(PathBuf, bool)], mode: &BatchMode) -> Vec<PlannedRename> {
    let mut planned: Vec<PlannedRename> = Vec::with_capacity(items.len());

    // Step 1: compute proposed names and catch invalid names.
    for (index, (from, is_dir)) in items.iter().enumerate() {
        let old_name = from
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let new_name = compute_name(&old_name, *is_dir, index, mode);
        let invalid = from.file_name().is_none()
            || new_name.is_empty()
            || new_name == "."
            || new_name == ".."
            || new_name.contains('/')
            || new_name.contains('\0');
        let to = if invalid {
            from.clone()
        } else {
            from.with_file_name(&new_name)
        };
        let unchanged = !invalid && new_name == old_name;
        planned.push(PlannedRename {
            from: from.clone(),
            to,
            new_name,
            unchanged,
            conflict: if invalid { RenameConflict::InvalidName } else { RenameConflict::None },
        });
    }

    // Step 2: catch duplicate destinations within the same parent folder
    // (folded for case-insensitivity, matching macOS APFS default).
    let mut target_keys: Vec<Option<(PathBuf, String)>> = Vec::with_capacity(planned.len());
    let mut target_counts: HashMap<&(PathBuf, String), usize> = HashMap::with_capacity(planned.len());
    for item in &planned {
        if item.conflict != RenameConflict::None {
            target_keys.push(None);
        } else {
            target_keys.push(Some(same_file_key(&item.to)));
        }
    }
    for key in target_keys.iter().flatten() {
        *target_counts.entry(key).or_insert(0) += 1;
    }
    for (item, key) in planned.iter_mut().zip(&target_keys) {
        if item.conflict == RenameConflict::None
            && key.as_ref().is_some_and(|k| target_counts[k] > 1)
        {
            item.conflict = RenameConflict::DuplicateTarget;
        }
    }

    // Step 3: track which existing items are vacating their current path
    // (allowing swaps like a->b + b->a, chains a->b + b->c, and case-only a->A).
    let mut vacating_ids: HashSet<(u64, u64)> = HashSet::new();
    let mut vacating_keys: HashSet<(PathBuf, String)> = HashSet::new();
    for item in &planned {
        if !item.unchanged && item.conflict == RenameConflict::None {
            if let Ok(meta) = item.from.symlink_metadata() {
                vacating_ids.insert(sys::file_id(&meta));
            } else {
                vacating_keys.insert(same_file_key(&item.from));
            }
        }
    }

    // Step 4: check for collisions with existing files on disk that are NOT vacating.
    for (item, key) in planned.iter_mut().zip(&target_keys) {
        if item.unchanged || item.conflict != RenameConflict::None {
            continue;
        }
        if let Ok(dest_meta) = item.to.symlink_metadata() {
            let dest_id = sys::file_id(&dest_meta);
            let is_vacated = vacating_ids.contains(&dest_id)
                || key.as_ref().is_some_and(|k| vacating_keys.contains(k));
            if !is_vacated {
                item.conflict = RenameConflict::AlreadyExists;
            }
        }
    }

    planned
}

/// Apply `(from, to)` renames without ever overwriting. Handles swaps (a↔b),
/// cycles (a→b→c→a), chains (a→b, b→c) and case-only renames (a→A) via a
/// two-phase exclusive rename, rolling back completely if any step fails.
pub fn apply(pairs: &[(PathBuf, PathBuf)]) -> Result<Vec<(PathBuf, PathBuf)>, (PathBuf, io::Error)> {
    let changing: Vec<(PathBuf, PathBuf)> = pairs
        .iter()
        .filter(|(from, to)| from != to)
        .cloned()
        .collect();
    if changing.is_empty() {
        return Ok(Vec::new());
    }

    // Pre-validate targets are well-formed and unique; reuse the set to find overlapping sources.
    let mut target_keys: HashSet<(PathBuf, String)> = HashSet::with_capacity(changing.len());
    for (_, to) in &changing {
        let bad = to
            .file_name()
            .and_then(|n| n.to_str())
            .map_or(true, |s| {
                s.is_empty() || s == "." || s == ".." || s.contains('/') || s.contains('\0')
            });
        if bad {
            return Err((to.clone(), io::ErrorKind::InvalidInput.into()));
        }
        if !target_keys.insert(same_file_key(to)) {
            return Err((to.clone(), io::ErrorKind::AlreadyExists.into()));
        }
    }

    let mut phase2: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(changing.len());
    let mut log: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(changing.len() * 2);

    // Phase 1: move overlapping sources (swaps, cycles, chains, case-only) aside.
    for (from, to) in &changing {
        let needs_staging = target_keys.contains(&same_file_key(from));
        if needs_staging {
            let tmp = unique_temp_path(from);
            if let Err(err) = sys::rename_exclusive(from, &tmp) {
                rollback(&log);
                return Err((from.clone(), err));
            }
            log.push((from.clone(), tmp.clone()));
            phase2.push((tmp, to.clone()));
        } else {
            phase2.push((from.clone(), to.clone()));
        }
    }

    // Phase 2: move every item into its final destination exclusively.
    for (current, to) in &phase2 {
        if let Err(err) = sys::rename_exclusive(current, to) {
            rollback(&log);
            return Err((to.clone(), err));
        }
        log.push((current.clone(), to.clone()));
    }

    Ok(changing)
}

fn rollback(log: &[(PathBuf, PathBuf)]) {
    for (src, dst) in log.iter().rev() {
        let _ = sys::rename_exclusive(dst, src);
    }
}

fn unique_temp_path(near: &Path) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    loop {
        let n = NEXT.fetch_add(1, Relaxed);
        let candidate = near.with_file_name(format!(".found-br-{}-{n}", std::process::id()));
        if candidate.symlink_metadata().is_err() {
            return candidate;
        }
    }
}

/// Names that differ only in case are the same file on most Macs. Accents do
/// count: "ano" and "año" are two files.
fn same_file_key(path: &Path) -> (PathBuf, String) {
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let folded = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    (parent, folded)
}

fn compute_name(old_name: &str, is_dir: bool, index: usize, mode: &BatchMode) -> String {
    let keep_ext = !is_dir || name::is_package_name(old_name);
    match mode {
        BatchMode::Replace { find, replace, case_sensitive } => {
            if find.is_empty() {
                return old_name.to_owned();
            }
            if *case_sensitive {
                old_name.replace(find.as_str(), replace.as_str())
            } else {
                replace_case_insensitive(old_name, find, replace)
            }
        }
        BatchMode::Add { text, after_name } => {
            if text.is_empty() {
                return old_name.to_owned();
            }
            if !after_name {
                format!("{text}{old_name}")
            } else if keep_ext {
                let (stem, ext) = name::split_extension(old_name);
                format!("{stem}{text}{ext}")
            } else {
                format!("{old_name}{text}")
            }
        }
        BatchMode::Format { base_name, start_number, padding, after_name } => {
            let num = start_number.saturating_add(index as i64);
            let width = (*padding).clamp(1, 10) as usize;
            let num_str = if num < 0 {
                format!("-{:0width$}", num.unsigned_abs(), width = width)
            } else {
                format!("{num:0width$}")
            };
            let ext = if keep_ext { name::split_extension(old_name).1 } else { "" };
            if *after_name {
                format!("{base_name}{num_str}{ext}")
            } else {
                format!("{num_str}{base_name}{ext}")
            }
        }
    }
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_owned();
    }
    // One source character can lowercase to several (İ → i + combining dot).
    // Only replace whole characters and keep the original spelling elsewhere.
    fn consume(chars: &mut std::str::Chars<'_>, mut rest: &str) -> Option<()> {
        while !rest.is_empty() {
            for lower in chars.next()?.to_lowercase() {
                rest = rest.strip_prefix(lower)?;
            }
        }
        Some(())
    }
    let needle_lower: String = needle.chars().flat_map(char::to_lowercase).collect();
    let mut out = String::with_capacity(haystack.len());
    let mut chars = haystack.chars();
    while !chars.as_str().is_empty() {
        let mut probe = chars.clone();
        if consume(&mut probe, &needle_lower).is_some() {
            out.push_str(replacement);
            chars = probe;
        } else if let Some(ch) = chars.next() {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn case_insensitive_replacement_handles_expanding_lowercase() {
        assert_eq!(replace_case_insensitive("İstanbul.jpg", "İst", "X"), "Xanbul.jpg");
        assert_eq!(replace_case_insensitive("İi.txt", "İ", "X"), "Xi.txt");
        assert_eq!(replace_case_insensitive("i\u{307}x", "İ", "Y"), "Yx");
    }

    #[test]
    fn plans_all_three_modes_preserving_extensions() {
        let dir = sys::test_dir("br-modes");
        let items = vec![
            (dir.join("IMG_01.jpg"), false),
            (dir.join("backup.tar.gz"), false),
            (dir.join("MyFolder.v1"), true),
            (dir.join("MyApp.app"), true),
        ];

        // Replace (case-insensitive)
        let r = plan(
            &items,
            &BatchMode::Replace { find: "img".into(), replace: "Photo".into(), case_sensitive: false },
        );
        assert_eq!(r[0].new_name, "Photo_01.jpg");
        assert!(!r[0].unchanged);
        assert!(r[1].unchanged);

        // Add after name (before extension for files & packages, at end for folders)
        let a = plan(&items, &BatchMode::Add { text: "_2026".into(), after_name: true });
        assert_eq!(a[0].new_name, "IMG_01_2026.jpg");
        assert_eq!(a[1].new_name, "backup_2026.tar.gz");
        assert_eq!(a[2].new_name, "MyFolder.v1_2026");
        assert_eq!(a[3].new_name, "MyApp_2026.app");

        // Add before name
        let p = plan(&items, &BatchMode::Add { text: "pre_".into(), after_name: false });
        assert_eq!(p[0].new_name, "pre_IMG_01.jpg");

        // Format sequential numbering
        let f = plan(
            &items,
            &BatchMode::Format { base_name: "Trip ".into(), start_number: 5, padding: 3, after_name: true },
        );
        assert_eq!(f[0].new_name, "Trip 005.jpg");
        assert_eq!(f[1].new_name, "Trip 006.tar.gz");
        assert_eq!(f[2].new_name, "Trip 007");
        assert_eq!(f[3].new_name, "Trip 008.app");

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_conflicts_and_allows_swaps_and_chains() {
        let dir = sys::test_dir("br-conflicts");
        fs::write(dir.join("a.txt"), "A").unwrap();
        fs::write(dir.join("b.txt"), "B").unwrap();
        fs::write(dir.join("taken.txt"), "T").unwrap();

        // Collision with existing external file -> AlreadyExists
        let clash = plan(
            &[(dir.join("a.txt"), false)],
            &BatchMode::Replace { find: "a".into(), replace: "taken".into(), case_sensitive: true },
        );
        assert_eq!(clash[0].conflict, RenameConflict::AlreadyExists);

        // Two items mapping to the same name -> DuplicateTarget
        let dup = plan(
            &[(dir.join("a.txt"), false), (dir.join("b.txt"), false)],
            &BatchMode::Replace { find: "a".into(), replace: "b".into(), case_sensitive: true },
        );
        assert_eq!(dup[0].conflict, RenameConflict::DuplicateTarget);
        assert_eq!(dup[1].conflict, RenameConflict::DuplicateTarget);

        // Swap (a -> b, b -> a): both must succeed with no data loss!
        let swap_pairs = vec![
            (dir.join("a.txt"), dir.join("b.txt")),
            (dir.join("b.txt"), dir.join("a.txt")),
        ];
        apply(&swap_pairs).unwrap();
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "B");
        assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "A");

        // Chain (a -> b, b -> c): planned cleanly via Format numbering & applied safely!
        let chain_plan = plan(
            &[(dir.join("a.txt"), false), (dir.join("b.txt"), false)],
            &BatchMode::Format { base_name: "f".into(), start_number: 1, padding: 1, after_name: true },
        );
        assert!(chain_plan.iter().all(|p| p.conflict == RenameConflict::None));
        let chain_pairs: Vec<_> = chain_plan.iter().map(|p| (p.from.clone(), p.to.clone())).collect();
        apply(&chain_pairs).unwrap();
        assert_eq!(fs::read_to_string(dir.join("f1.txt")).unwrap(), "B");
        assert_eq!(fs::read_to_string(dir.join("f2.txt")).unwrap(), "A");

        // Now shift f1->f2, f2->f3 (real chain overlapping existing f2!)
        let shift_plan = plan(
            &[(dir.join("f1.txt"), false), (dir.join("f2.txt"), false)],
            &BatchMode::Format { base_name: "f".into(), start_number: 2, padding: 1, after_name: true },
        );
        assert!(shift_plan.iter().all(|p| p.conflict == RenameConflict::None));
        let shift_pairs: Vec<_> = shift_plan.iter().map(|p| (p.from.clone(), p.to.clone())).collect();
        apply(&shift_pairs).unwrap();
        assert!(!dir.join("f1.txt").exists());
        assert_eq!(fs::read_to_string(dir.join("f2.txt")).unwrap(), "B");
        assert_eq!(fs::read_to_string(dir.join("f3.txt")).unwrap(), "A");

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn handles_three_way_cycle_case_change_and_invalid_names() {
        let dir = sys::test_dir("br-cycle");
        fs::write(dir.join("x.txt"), "X").unwrap();
        fs::write(dir.join("y.txt"), "Y").unwrap();
        fs::write(dir.join("z.txt"), "Z").unwrap();

        // 3-way cycle x -> y -> z -> x
        apply(&[
            (dir.join("x.txt"), dir.join("y.txt")),
            (dir.join("y.txt"), dir.join("z.txt")),
            (dir.join("z.txt"), dir.join("x.txt")),
        ])
        .unwrap();
        assert_eq!(fs::read_to_string(dir.join("x.txt")).unwrap(), "Z");
        assert_eq!(fs::read_to_string(dir.join("y.txt")).unwrap(), "X");
        assert_eq!(fs::read_to_string(dir.join("z.txt")).unwrap(), "Y");

        // Case-only rename x.txt -> X.txt
        let case_plan = plan(
            &[(dir.join("x.txt"), false)],
            &BatchMode::Replace { find: "x.".into(), replace: "X.".into(), case_sensitive: true },
        );
        assert_eq!(case_plan[0].conflict, RenameConflict::None);
        apply(&[(case_plan[0].from.clone(), case_plan[0].to.clone())]).unwrap();
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.contains(&"X.txt".to_owned()), "{names:?}");

        // Invalid names flagged before touching disk
        let bad = plan(
            &[(dir.join("y.txt"), false)],
            &BatchMode::Replace { find: "y.txt".into(), replace: "".into(), case_sensitive: true },
        );
        assert_eq!(bad[0].conflict, RenameConflict::InvalidName);

        let root = plan(
            &[(PathBuf::from("/"), true)],
            &BatchMode::Add { text: "x".into(), after_name: true },
        );
        assert_eq!(root[0].conflict, RenameConflict::InvalidName);

        let nul = apply(&[(dir.join("y.txt"), dir.join("bad\0name"))]);
        assert!(nul.is_err());

        let slash = plan(
            &[(dir.join("y.txt"), false)],
            &BatchMode::Add { text: "a/b".into(), after_name: false },
        );
        assert_eq!(slash[0].conflict, RenameConflict::InvalidName);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn apply_rolls_back_on_external_collision_and_never_overwrites() {
        let dir = sys::test_dir("br-rollback");
        fs::write(dir.join("one.txt"), "1").unwrap();
        fs::write(dir.join("two.txt"), "2").unwrap();
        fs::write(dir.join("occupied.txt"), "KEEP").unwrap();

        let err = apply(&[
            (dir.join("one.txt"), dir.join("renamed_one.txt")),
            (dir.join("two.txt"), dir.join("occupied.txt")),
        ]);
        assert!(err.is_err());
        // Rollback restored one.txt and left occupied.txt untouched!
        assert_eq!(fs::read_to_string(dir.join("one.txt")).unwrap(), "1");
        assert_eq!(fs::read_to_string(dir.join("two.txt")).unwrap(), "2");
        assert_eq!(fs::read_to_string(dir.join("occupied.txt")).unwrap(), "KEEP");
        assert!(!dir.join("renamed_one.txt").exists());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn accents_make_different_names() {
        let dir = sys::test_dir("accents");
        for name in ["1-año.txt", "2-ano.txt"] {
            fs::write(dir.join(name), name).unwrap();
        }
        let items = [(dir.join("1-año.txt"), false), (dir.join("2-ano.txt"), false)];
        let pairs = [
            (items[0].0.clone(), dir.join("año.txt")),
            (items[1].0.clone(), dir.join("ano.txt")),
        ];
        apply(&pairs).unwrap();
        assert_eq!(fs::read_to_string(dir.join("año.txt")).unwrap(), "1-año.txt");
        assert_eq!(fs::read_to_string(dir.join("ano.txt")).unwrap(), "2-ano.txt");
        fs::remove_dir_all(dir).unwrap();
    }
}
