//! Copying, moving, renaming, creating and deleting.
//!
//! The rule everywhere: never lose data. Nothing is overwritten unless the
//! caller chose [`Conflict::Replace`], a replaced item is only removed once its
//! replacement is complete, and a moved item is only removed from its old place
//! once every part of it has been copied.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::job::{
    Done, Job, State, ERROR_CHANGED, ERROR_INTO_ITSELF, ERROR_REPLACES_SOURCE, ERROR_UNSUPPORTED_FILE,
};
use crate::name::unique_path;
use crate::sys::{self, Identity};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Copy,
    Move,
}

/// What to do when the destination name is taken.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conflict {
    KeepBoth,
    Replace,
    Skip,
    /// Combine folder contents recursively, keeping both for any clashing files inside.
    Merge,
}

/// Copy or move each source to its exact destination path. Copying an item onto
/// itself duplicates it, naming the duplicate with `copy_suffix`.
pub fn transfer(
    action: Action,
    items: Vec<(PathBuf, PathBuf)>,
    conflict: Conflict,
    copy_suffix: String,
) -> Job {
    transfer_checked(action, items, conflict, copy_suffix, None, vec![])
}

#[derive(Default)]
struct Targets {
    sources: HashSet<(u64, u64)>,
    brought: HashSet<(u64, u64)>,
    approved: Option<HashMap<PathBuf, Identity>>,
}

/// Limit Replace to the destination identities in the confirmation. Protect
/// sources deferred to a subsequent Keep Both pass as well.
pub fn transfer_checked(
    action: Action,
    items: Vec<(PathBuf, PathBuf)>,
    conflict: Conflict,
    copy_suffix: String,
    approved: Option<HashMap<PathBuf, Identity>>,
    deferred: Vec<PathBuf>,
) -> Job {
    Job::start(move |job| {
        job.items_total.store(items.len() as u64, Relaxed);
        if action == Action::Copy {
            for (from, _) in &items {
                add_to_total(from, job);
            }
        }
        let mut targets = Targets { approved, ..Targets::default() };
        if conflict == Conflict::Replace {
            let mut parents = HashSet::new();
            for path in items.iter().map(|(from, _)| from).chain(&deferred) {
                if job.is_cancelled() {
                    return;
                }
                if let Ok(meta) = path.symlink_metadata() {
                    targets.sources.insert(sys::file_id(&meta));
                }
                if let Some(parent) = path.parent().filter(|p| parents.insert(*p)) {
                    if let Ok(real) = parent.canonicalize() {
                        for ancestor in real.ancestors() {
                            if let Ok(meta) = ancestor.symlink_metadata() {
                                targets.sources.insert(sys::file_id(&meta));
                            }
                        }
                    }
                }
            }
        }
        for (from, to) in &items {
            if job.is_cancelled() {
                break;
            }
            *job.current.lock().unwrap() = from.clone();
            transfer_one(action, from, to, conflict, &copy_suffix, &mut targets, job);
            job.items_done.fetch_add(1, Relaxed);
            job.notify_throttled(std::time::Duration::from_millis(50));
        }
    })
}

/// Delete for good, bypassing the trash.
pub fn delete(paths: Vec<PathBuf>) -> Job {
    delete_if(paths, |_| Ok(()))
}

/// Recheck each item just before deletion, even after a long wait on earlier items.
/// The check answers with the number of an error to leave it alone.
pub fn delete_if(
    paths: Vec<PathBuf>,
    check: impl Fn(&Path) -> Result<(), i32> + Send + 'static,
) -> Job {
    Job::start(move |job| {
        job.items_total.store(paths.len() as u64, Relaxed);
        for path in &paths {
            if job.is_cancelled() {
                break;
            }
            *job.current.lock().unwrap() = path.clone();
            if let Err(code) = check(path) {
                job.fail_with(path, code);
            } else if let Err(error) = remove(path) {
                job.fail(path, &error);
            }
            job.items_done.fetch_add(1, Relaxed);
            job.notify_throttled(std::time::Duration::from_millis(50));
        }
    })
}

pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    // Changing only the case ("a" → "A") names the same file on most Macs, which
    // an exclusive rename reports as "already exists". Compare case-only (never
    // stripping accents, since "ano" and "año" are distinct files) and ensure
    // distinct hard links aren't silently turned into a POSIX no-op rename.
    let same_case_name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    if from != to && same_case_name(from) == same_case_name(to) && from.parent() == to.parent() {
        if let (Ok(a), Ok(b)) = (from.symlink_metadata(), to.symlink_metadata()) {
            if sys::file_id(&a) == sys::file_id(&b) && a.nlink() == 1 {
                return fs::rename(from, to);
            }
        }
    }
    sys::rename_exclusive(from, to)
}

/// Create an empty folder or file at `wanted`, or at the next free name.
pub fn create(wanted: &Path, folder: bool) -> io::Result<PathBuf> {
    let mut path = wanted.to_owned();
    loop {
        let made = if folder {
            fs::create_dir(&path)
        } else {
            fs::File::create_new(&path).map(drop)
        };
        match made {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                path = unique_path(wanted, folder, None);
            }
            Err(e) => return Err(e),
        }
    }
}

fn transfer_one(
    action: Action,
    from: &Path,
    to: &Path,
    conflict: Conflict,
    copy_suffix: &str,
    targets: &mut Targets,
    job: &State,
) {
    let meta = match from.symlink_metadata() {
        Ok(meta) => meta,
        Err(error) => return job.fail(from, &error),
    };
    let is_dir = meta.is_dir();
    if is_dir && to.parent().is_some_and(|parent| is_inside(parent, sys::file_id(&meta))) {
        return job.fail_with(from, ERROR_INTO_ITSELF);
    }

    let existing = to.symlink_metadata().ok();
    let same_entry_name = || {
        from.file_name().map(|n| n.to_string_lossy().to_lowercase())
            == to.file_name().map(|n| n.to_string_lossy().to_lowercase())
    };
    let same_item = existing.as_ref().is_some_and(|e| {
        use std::os::unix::fs::MetadataExt;
        sys::file_id(e) == sys::file_id(&meta)
            && same_folder(from, to)
            && (meta.nlink() <= 1 || same_entry_name())
    });

    let mut to = to.to_owned();
    let mut replacement = None;
    if same_item {
        if action == Action::Move {
            return;
        }
        to = unique_path(from, is_dir, Some(copy_suffix));
    } else if let Some(existing) = existing {
        match conflict {
            Conflict::Skip => return,
            Conflict::KeepBoth => to = unique_path(&to, is_dir, None),
            // Two items of one name, from different folders: the second must not
            // destroy the first, which after a move exists nowhere else.
            Conflict::Replace if targets.brought.contains(&sys::file_id(&existing)) => {
                to = unique_path(&to, is_dir, None);
            }
            Conflict::Replace => {
                let id = sys::file_id(&existing);
                if targets.sources.contains(&id) || from.parent().is_some_and(|p| is_inside(p, id)) {
                    return job.fail_with(from, ERROR_REPLACES_SOURCE);
                }
                let there = Identity::of(&existing);
                let approved = |ids: &HashMap<PathBuf, Identity>| {
                    ids.get(&to).is_some_and(|seen| seen.same_item(&there))
                };
                if targets.approved.as_ref().is_some_and(|ids| !approved(ids)) {
                    return job.fail_with(&to, ERROR_CHANGED);
                }
                replacement = Some(there);
            }
            Conflict::Merge => {
                let is_pkg = to
                    .file_name()
                    .is_some_and(|n| crate::name::is_package_name(&n.to_string_lossy()));
                if is_dir && existing.is_dir() && !is_pkg {
                    let existing_id = sys::file_id(&existing);
                    if existing_id == sys::file_id(&meta)
                        || from.parent().is_some_and(|p| is_inside(p, existing_id))
                    {
                        return job.fail_with(from, ERROR_REPLACES_SOURCE);
                    }
                    let complete = merge_dir(action, from, &to, job);
                    if action == Action::Move && complete && !job.is_cancelled() {
                        // remove_dir (not remove_dir_all) only succeeds when empty, so nothing can be lost.
                        if let Err(error) = fs::remove_dir(from) {
                            job.fail(from, &error);
                        } else {
                            job.merged.lock().unwrap().push((from.to_owned(), to));
                        }
                    }
                    return;
                }
                // For non-folder or package clashes inside a Merge batch, never lose data: keep both.
                to = unique_path(&to, is_dir, None);
            }
        }
    }

    // A replacement is built next to the original and swapped in when complete.
    let replacing = replacement.is_some();
    let target = if replacing { scratch_path(&to) } else { to.clone() };
    let moved = action == Action::Move
        && match sys::rename_exclusive(from, &target) {
            Ok(()) => true,
            Err(error) if sys::is_cross_device(&error) => false,
            Err(error) => return job.fail(from, &error),
        };
    let mut copied = (action == Action::Move && !moved).then(Vec::new);
    if !moved {
        if action == Action::Move {
            add_to_total(from, job);
        }
        if !copy_tree(from, &target, job, replacing, &mut copied) {
            return;
        }
    }

    if let Some(expected) = replacement {
        match swap_in(&target, &to, expected) {
            Ok(None) => {}
            // The new item is in place all the same.
            Ok(Some(left_over)) => job.fail(&to, &left_over),
            Err(error) => {
                if moved {
                    let _ = sys::rename_exclusive(&target, from);
                } else {
                    let _ = remove_scratch(&target);
                }
                match error {
                    SwapError::Changed => return job.fail_with(&to, ERROR_CHANGED),
                    SwapError::Io(e) => return job.fail(&to, &e),
                }
            }
        }
    }
    if let Ok(meta) = to.symlink_metadata() {
        targets.brought.insert(sys::file_id(&meta));
    }
    if let Some(copied) = copied {
        if !remove_copied(copied, job) {
            return;
        }
    }
    job.results
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(Done { from: from.to_owned(), to, replaced: replacing });
}

/// Recursively merge `src` into existing directory `dst` under the "never lose
/// data" rule: nested folders merge recursively, while clashing files keep both.
/// Returns `true` only if every child succeeded (so a Move may remove empty `src`).
fn merge_dir(action: Action, src: &Path, dst: &Path, job: &State) -> bool {
    let entries = match fs::read_dir(src) {
        Ok(items) => {
            let mut list = Vec::new();
            for item in items {
                match item {
                    Ok(entry) if sys::is_companion(&entry.path()) => {}
                    Ok(entry) => list.push((entry.path(), entry.file_name())),
                    Err(error) => {
                        job.fail(src, &error);
                        return false;
                    }
                }
            }
            list
        }
        Err(error) => {
            job.fail(src, &error);
            return false;
        }
    };

    let mut complete = true;
    for (child_src, child_name) in entries {
        if job.is_cancelled() {
            return false;
        }
        *job.current.lock().unwrap() = child_src.clone();
        let src_meta = match child_src.symlink_metadata() {
            Ok(m) => m,
            Err(error) => {
                job.fail(&child_src, &error);
                complete = false;
                continue;
            }
        };
        let src_is_dir = src_meta.is_dir();
        let mut child_dst = dst.join(&child_name);

        if let Ok(dst_meta) = child_dst.symlink_metadata() {
            let is_pkg = crate::name::is_package_name(&child_name.to_string_lossy());
            if src_is_dir && dst_meta.is_dir() && !is_pkg {
                let sub_ok = merge_dir(action, &child_src, &child_dst, job);
                if action == Action::Move && sub_ok && !job.is_cancelled() {
                    if let Err(error) = fs::remove_dir(&child_src) {
                        job.fail(&child_src, &error);
                        complete = false;
                    } else {
                        job.merged.lock().unwrap().push((child_src, child_dst));
                    }
                } else {
                    complete &= sub_ok;
                }
                continue;
            }
            // Only how Finder lays out its window: a second one would be litter,
            // and leaving it behind would keep the moved folder alive.
            if !src_is_dir && child_name == ".DS_Store" {
                if action == Action::Move {
                    let _ = fs::remove_file(&child_src);
                }
                continue;
            }
            // Clash inside a merge: keep both, never overwrite!
            child_dst = unique_path(&child_dst, src_is_dir, None);
        }

        let moved = action == Action::Move
            && match sys::rename_exclusive(&child_src, &child_dst) {
                Ok(()) => true,
                Err(error) if sys::is_cross_device(&error) => false,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    // Destination raced into existence; fall back to a fresh unique name.
                    child_dst = unique_path(&child_dst, src_is_dir, None);
                    match sys::rename_exclusive(&child_src, &child_dst) {
                        Ok(()) => true,
                        Err(e) if sys::is_cross_device(&e) => false,
                        Err(e) => {
                            job.fail(&child_src, &e);
                            complete = false;
                            continue;
                        }
                    }
                }
                Err(error) => {
                    job.fail(&child_src, &error);
                    complete = false;
                    continue;
                }
            };

        if !moved {
            if action == Action::Move {
                add_to_total(&child_src, job);
            }
            let mut copied = (action == Action::Move).then(Vec::new);
            if !copy_tree(&child_src, &child_dst, job, false, &mut copied) {
                complete = false;
                continue;
            }
            if let Some(copied) = copied {
                if !remove_copied(copied, job) {
                    complete = false;
                    continue;
                }
            }
        }
        job.results
            .lock()
            .unwrap()
            .push(Done { from: child_src, to: child_dst, replaced: false });
        job.notify_throttled(std::time::Duration::from_millis(50));
    }
    complete
}

enum SwapError {
    Changed,
    Io(io::Error),
}

/// Put `new` where `old` is, then delete `old`. An error means that nothing
/// changed; what kept the old item from being deleted comes back as a value.
fn swap_in(new: &Path, old: &Path, expected: Identity) -> Result<Option<io::Error>, SwapError> {
    let aside = scratch_path(old);
    sys::rename_exclusive(old, &aside).map_err(SwapError::Io)?;
    // A large copy can take minutes. Check what we actually moved aside.
    if !Identity::read(&aside).is_ok_and(|now| expected.same_item(&now)) {
        let _ = sys::rename_exclusive(&aside, old);
        return Err(SwapError::Changed);
    }
    if let Err(error) = sys::rename_exclusive(new, old) {
        let _ = sys::rename_exclusive(&aside, old);
        return Err(SwapError::Io(error));
    }
    Ok(remove(&aside).err())
}

/// Remove a temporary `.found-*` scratch tree we created, restoring owner write
/// bits on copied read-only subdirectories if needed so cleanup never leaks.
fn remove_scratch(path: &Path) -> io::Result<()> {
    match remove(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            make_dirs_writable(path);
            remove(path)
        }
        Err(e) => Err(e),
    }
}

fn make_dirs_writable(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if let Ok(meta) = dir.symlink_metadata() {
            if meta.is_dir() {
                let mode = meta.permissions().mode();
                if mode & 0o700 != 0o700 {
                    let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(mode | 0o700));
                }
                if let Ok(entries) = fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        if entry.file_type().is_ok_and(|t| t.is_dir()) {
                            stack.push(entry.path());
                        }
                    }
                }
            }
        }
    }
}

// A move across disks must never recursively delete whatever happens to be
// at the source after the copy. Remember only what we copied, children first.
struct Copied {
    path: PathBuf,
    was: Identity,
    dir: bool,
}

fn remove_copied(copied: Vec<Copied>, job: &State) -> bool {
    for item in copied {
        let now = match Identity::read(&item.path) {
            Ok(now) => now,
            Err(error) => {
                job.fail(&item.path, &error);
                return false;
            }
        };
        if !item.was.same_item(&now) || !item.dir && !item.was.unchanged(&now) {
            job.fail_with(&item.path, ERROR_CHANGED);
            return false;
        }
        // A new arrival stays in place and keeps its parent alive.
        let removed =
            if item.dir { fs::remove_dir(&item.path) } else { fs::remove_file(&item.path) };
        if let Err(error) = removed {
            job.fail(&item.path, &error);
            return false;
        }
    }
    true
}

/// Returns true if every part was copied. Failures are recorded and the rest of
/// the tree is still attempted.
fn copy_tree(
    from: &Path,
    to: &Path,
    job: &State,
    replacing: bool,
    copied: &mut Option<Vec<Copied>>,
) -> bool {
    if job.is_cancelled() {
        return false;
    }
    let meta = match from.symlink_metadata() {
        Ok(meta) => meta,
        Err(error) => {
            job.fail(from, &error);
            return false;
        }
    };
    let kind = meta.file_type();
    let remember = |list: &mut Option<Vec<Copied>>| {
        if let Some(list) = list {
            list.push(Copied {
                path: from.to_owned(),
                was: Identity::of(&meta),
                dir: kind.is_dir(),
            });
        }
    };

    if kind.is_dir() {
        // Only clean up a directory we actually created. Even a scratch
        // name can already belong to someone else.
        if let Err(error) = fs::create_dir(to) {
            job.fail(to, &error);
            return false;
        }
        let items = match fs::read_dir(from) {
            Ok(items) => items,
            Err(error) => {
                job.fail(from, &error);
                let _ = fs::remove_dir(to);
                return false;
            }
        };
        let mut complete = true;
        for item in items {
            complete &= match item {
                Ok(item) if sys::is_companion(&item.path()) => true,
                Ok(item) => copy_tree(&item.path(), &to.join(item.file_name()), job, false, copied),
                Err(error) => {
                    job.fail(from, &error);
                    false
                }
            };
        }
        // Last, because adding files changes the date and a read-only folder
        // could not be filled.
        if let Err(error) = sys::copy_metadata(from, to) {
            job.fail(from, &error);
            complete = false;
        }
        if complete {
            remember(copied);
        } else if replacing || job.is_cancelled() {
            let _ = remove_scratch(to);
        }
        return complete;
    }

    if !kind.is_file() && !kind.is_symlink() {
        job.fail_with(from, ERROR_UNSUPPORTED_FILE);
        return false;
    }
    *job.current.lock().unwrap() = from.to_owned();
    let mut reported = 0;
    let result = sys::copy_file(from, to, &mut |bytes| {
        reported += bytes;
        job.bytes_done.fetch_add(bytes, Relaxed);
        job.notify_throttled(std::time::Duration::from_millis(50));
        !job.is_cancelled()
    });
    match result {
        Ok(()) => {
            remember(copied);
            // A clone reports nothing on the way.
            job.bytes_done.fetch_add(meta.len().saturating_sub(reported), Relaxed);
            true
        }
        Err(error) => {
            if error.kind() != io::ErrorKind::AlreadyExists {
                let _ = fs::remove_file(to);
            }
            if !job.is_cancelled() {
                job.fail(from, &error);
            }
            false
        }
    }
}

fn add_to_total(path: &Path, job: &State) {
    let Ok(meta) = path.symlink_metadata() else { return };
    if !meta.is_dir() {
        job.bytes_total.fetch_add(meta.len(), Relaxed);
        return;
    }
    let mut stack = vec![path.to_owned()];
    let mut prefix = Vec::with_capacity(256);
    let mut total = 0u64;
    while let Some(dir) = stack.pop() {
        if job.is_cancelled() {
            break;
        }
        prefix.clear();
        prefix.extend_from_slice(dir.as_os_str().as_encoded_bytes());
        if !prefix.ends_with(b"/") {
            prefix.push(b'/');
        }
        let _ = sys::read_dir_bulk(&dir, sys::ScanMode::Size, |item| {
            if job.is_cancelled() {
                return false;
            }
            if item.name.starts_with(b"._") && item.name.len() > 2 {
                let candidate = crate::listing::join_bytes(&prefix, item.name);
                if sys::is_companion(&candidate) {
                    return true;
                }
                if item.is_dir {
                    stack.push(candidate);
                } else {
                    total += item.size;
                }
                return true;
            }
            if item.is_dir {
                stack.push(crate::listing::join_bytes(&prefix, item.name));
            } else {
                total += item.size;
            }
            true
        });
    }
    if total > 0 {
        job.bytes_total.fetch_add(total, Relaxed);
    }
}

fn remove(path: &Path) -> io::Result<()> {
    if !path.symlink_metadata()?.is_dir() {
        return fs::remove_file(path);
    }
    match fs::remove_dir_all(path) {
        // It stops when a file goes by itself, as companions on USB sticks do
        // together with the file they belong to.
        Err(error) if error.kind() == io::ErrorKind::NotFound => remove_what_is_left(path),
        done => done,
    }
}

fn remove_what_is_left(folder: &Path) -> io::Result<()> {
    let gone_is_fine = |result: io::Result<()>| match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    };
    let items = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        items => items?,
    };
    for item in items {
        let item = item?;
        // The kind comes from the entry itself: a link is never followed.
        gone_is_fine(match item.file_type() {
            Ok(kind) if kind.is_dir() => remove_what_is_left(&item.path()),
            Ok(_) => fs::remove_file(item.path()),
            Err(error) => Err(error),
        })?;
    }
    gone_is_fine(fs::remove_dir(folder))
}

/// Is `folder` the item identified by `id`, or somewhere below it? Compares
/// identity rather than text, so links and letter case cannot fool it.
fn is_inside(folder: &Path, id: (u64, u64)) -> bool {
    let Ok(real) = folder.canonicalize() else { return false };
    real.ancestors().any(|a| a.symlink_metadata().is_ok_and(|m| sys::file_id(&m) == id))
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let id = |p: &Path| p.parent()?.metadata().ok().map(|m| sys::file_id(&m));
    id(a).is_some() && id(a) == id(b)
}

fn scratch_path(near: &Path) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Relaxed);
    near.with_file_name(format!(".found-{}-{n}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::test_dir;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn run(action: Action, from: &Path, to: &Path, conflict: Conflict) -> Job {
        let job = transfer(action, vec![(from.into(), to.into())], conflict, "copy".into());
        job.wait();
        job
    }

    fn codes(job: &Job) -> Vec<i32> {
        job.0.failures.lock().unwrap().iter().map(|f| f.code).collect()
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    fn leftovers(dir: &Path) -> usize {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".found-"))
            .count()
    }

    #[test]
    fn copies_a_tree_with_links_dates_and_permissions() {
        let dir = test_dir("copy");
        let src = dir.join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("sub/f"), "hello").unwrap();
        symlink("sub/f", src.join("link")).unwrap();
        fs::set_permissions(src.join("sub"), fs::Permissions::from_mode(0o555)).unwrap();
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        fs::File::open(&src).unwrap().set_modified(old).unwrap();

        let job = run(Action::Copy, &src, &dir.join("dst"), Conflict::KeepBoth);
        assert_eq!(codes(&job), []);
        assert_eq!(read(&dir.join("dst/sub/f")), "hello");
        assert_eq!(fs::read_link(dir.join("dst/link")).unwrap(), Path::new("sub/f"));
        let mode = dir.join("dst/sub").metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o555);
        assert_eq!(dir.join("dst").metadata().unwrap().modified().unwrap(), old);
        assert_eq!(job.0.bytes_done.load(Relaxed), job.0.bytes_total.load(Relaxed));

        for d in ["src/sub", "dst/sub"] {
            fs::set_permissions(dir.join(d), fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn each_conflict_choice() {
        let dir = test_dir("conflict");
        fs::create_dir(dir.join("in")).unwrap();
        fs::write(dir.join("f.txt"), "new").unwrap();
        fs::write(dir.join("in/f.txt"), "old").unwrap();

        run(Action::Copy, &dir.join("f.txt"), &dir.join("in/f.txt"), Conflict::Skip);
        assert_eq!(read(&dir.join("in/f.txt")), "old");
        run(Action::Copy, &dir.join("f.txt"), &dir.join("in/f.txt"), Conflict::KeepBoth);
        assert_eq!(read(&dir.join("in/f.txt")), "old");
        assert_eq!(read(&dir.join("in/f 2.txt")), "new");
        let job = run(Action::Move, &dir.join("f.txt"), &dir.join("in/f.txt"), Conflict::Replace);
        assert_eq!(read(&dir.join("in/f.txt")), "new");
        assert!(!dir.join("f.txt").exists());
        assert!(job.0.results.lock().unwrap()[0].replaced);
        assert_eq!(leftovers(&dir.join("in")), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replacing_never_destroys_what_the_same_job_brought() {
        for (action, second) in [(Action::Move, "x.txt"), (Action::Copy, "x.txt"), (Action::Move, "X.txt")] {
            let dir = test_dir("replace-twice");
            for sub in ["a", "b", "in"] {
                fs::create_dir(dir.join(sub)).unwrap();
            }
            fs::write(dir.join("a/x.txt"), "from a").unwrap();
            fs::write(dir.join("b").join(second), "from b").unwrap();
            fs::write(dir.join("in/x.txt"), "old").unwrap();
            let job = transfer(
                action,
                vec![
                    (dir.join("a/x.txt"), dir.join("in/x.txt")),
                    (dir.join("b").join(second), dir.join("in").join(second)),
                ],
                Conflict::Replace,
                "copy".into(),
            );
            job.wait();
            assert_eq!(codes(&job), []);
            let mut found: Vec<String> =
                fs::read_dir(dir.join("in")).unwrap().flatten().map(|e| read(&e.path())).collect();
            found.sort();
            assert_eq!(found, ["from a", "from b"], "{action:?} {second}");
            let replaced: Vec<bool> =
                job.0.results.lock().unwrap().iter().map(|r| r.replaced).collect();
            assert_eq!(replaced, [true, false]);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn what_was_brought_is_safe_even_if_the_old_item_cannot_be_deleted() {
        let dir = test_dir("replace-stuck");
        for sub in ["a/x", "b/x", "in/x/stuck"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        fs::write(dir.join("a/x/f"), "from a").unwrap();
        fs::write(dir.join("b/x/f"), "from b").unwrap();
        fs::write(dir.join("in/x/stuck/f"), "old").unwrap();
        fs::set_permissions(dir.join("in/x/stuck"), fs::Permissions::from_mode(0o555)).unwrap();
        let items = ["a/x", "b/x"].map(|from| (dir.join(from), dir.join("in/x")));
        let job = transfer(Action::Move, items.into(), Conflict::Replace, "copy".into());
        job.wait();
        assert_eq!(read(&dir.join("in/x/f")), "from a");
        assert_eq!(read(&dir.join("in/x 2/f")), "from b");
        // The old folder is still somewhere, which has to be said.
        assert_eq!(codes(&job).len(), 1);
        assert_eq!(job.0.results.lock().unwrap().len(), 2);

        for entry in fs::read_dir(dir.join("in")).unwrap().flatten() {
            let stuck = entry.path().join("stuck");
            if stuck.exists() {
                fs::set_permissions(stuck, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn onto_itself_duplicates_or_does_nothing() {
        let dir = test_dir("self");
        fs::write(dir.join("a.txt"), "x").unwrap();
        run(Action::Copy, &dir.join("a.txt"), &dir.join("a.txt"), Conflict::Replace);
        assert_eq!(read(&dir.join("a copy.txt")), "x");
        run(Action::Move, &dir.join("a.txt"), &dir.join("a.txt"), Conflict::Replace);
        assert_eq!(read(&dir.join("a.txt")), "x");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replace_cannot_destroy_another_source_in_the_batch() {
        let dir = test_dir("nested-other");
        fs::create_dir_all(dir.join("in/folder")).unwrap();
        fs::write(dir.join("folder"), "incoming").unwrap();
        fs::write(dir.join("in/folder/child"), "keep").unwrap();
        symlink(dir.join("in/folder"), dir.join("link")).unwrap();
        let job = transfer(
            Action::Move,
            vec![
                (dir.join("folder"), dir.join("in/folder")),
                (dir.join("link/child"), dir.join("in/child")),
            ],
            Conflict::Replace,
            "copy".into(),
        );
        job.wait();
        assert_eq!(codes(&job), [ERROR_REPLACES_SOURCE]);
        assert_eq!(read(&dir.join("in/child")), "keep");
        assert_eq!(read(&dir.join("folder")), "incoming");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_to_destroy_the_source() {
        let dir = test_dir("nested");
        fs::create_dir_all(dir.join("a/a")).unwrap();
        fs::write(dir.join("a/a/keep"), "x").unwrap();
        symlink(dir.join("a"), dir.join("shortcut")).unwrap();

        let job = run(Action::Move, &dir.join("a"), &dir.join("a/a/a"), Conflict::KeepBoth);
        assert_eq!(codes(&job), [ERROR_INTO_ITSELF]);
        let job = run(Action::Copy, &dir.join("a"), &dir.join("shortcut/b"), Conflict::KeepBoth);
        assert_eq!(codes(&job), [ERROR_INTO_ITSELF]);
        let job = run(Action::Move, &dir.join("a/a"), &dir.join("a"), Conflict::Replace);
        assert_eq!(codes(&job), [ERROR_REPLACES_SOURCE]);
        assert_eq!(read(&dir.join("a/a/keep")), "x");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replacement_never_cleans_up_someone_elses_scratch_folder() {
        let dir = test_dir("occupied-scratch");
        fs::create_dir(dir.join("src")).unwrap();
        fs::write(dir.join("dst"), "old").unwrap();
        // Other tests can be reserving names at the same time.
        let names: Vec<_> = (0..64)
            .map(|n| dir.join(format!(".found-{}-{n}", std::process::id())))
            .collect();
        for path in &names {
            fs::create_dir(path).unwrap();
            fs::write(path.join("keep"), "mine").unwrap();
        }
        let job = run(Action::Copy, &dir.join("src"), &dir.join("dst"), Conflict::Replace);
        for path in names {
            assert_eq!(read(&path.join("keep")), "mine");
        }
        if !codes(&job).is_empty() {
            assert_eq!(read(&dir.join("dst")), "old");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_replacement_leaves_the_original() {
        let dir = test_dir("failed");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("dst")).unwrap();
        fs::write(dir.join("src/secret"), "x").unwrap();
        fs::set_permissions(dir.join("src/secret"), fs::Permissions::from_mode(0o0)).unwrap();
        fs::write(dir.join("dst/original"), "x").unwrap();
        let job = run(Action::Copy, &dir.join("src"), &dir.join("dst"), Conflict::Replace);
        // Cloning needs read access, so this must have failed.
        assert_eq!(codes(&job).len(), 1);
        assert!(dir.join("dst/original").exists());
        assert_eq!(leftovers(&dir), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rename_never_overwrites_but_can_change_case() {
        let dir = test_dir("rename");
        fs::write(dir.join("a"), "a").unwrap();
        fs::write(dir.join("b"), "b").unwrap();
        assert!(rename(&dir.join("a"), &dir.join("b")).is_err());
        assert_eq!(read(&dir.join("b")), "b");
        rename(&dir.join("a"), &dir.join("A")).unwrap();
        let names: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(names.contains(&"A".into()), "{names:?}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn merges_folders_on_copy_and_move_keeping_clashes() {
        let dir = test_dir("merge");

        // Build src and dst with overlapping subfolders, unique files, and clashing files.
        let src = dir.join("src");
        let dst = dir.join("dst");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::create_dir_all(src.join("only_in_src")).unwrap();
        fs::create_dir_all(dst.join("nested")).unwrap();
        fs::write(src.join("shared.txt"), "from src").unwrap();
        fs::write(src.join(".DS_Store"), "src").unwrap();
        fs::write(dst.join(".DS_Store"), "dst").unwrap();
        fs::write(src.join("new.txt"), "added").unwrap();
        fs::write(src.join("nested/clash.txt"), "nested src").unwrap();
        fs::write(src.join("nested/extra.txt"), "extra src").unwrap();
        fs::write(src.join("only_in_src/a.txt"), "a").unwrap();

        fs::write(dst.join("shared.txt"), "from dst").unwrap();
        fs::write(dst.join("keep.txt"), "dst original").unwrap();
        fs::write(dst.join("nested/clash.txt"), "nested dst").unwrap();

        // 1. Merge Copy: source untouched, dst keeps originals + gains unique & kept-both copies.
        let job = run(Action::Copy, &src, &dst, Conflict::Merge);
        assert_eq!(codes(&job), []);
        assert!(src.join("shared.txt").exists());
        assert_eq!(read(&dst.join("shared.txt")), "from dst");
        assert_eq!(read(&dst.join(".DS_Store")), "dst");
        assert!(!dst.join(".DS_Store 2").exists());
        assert_eq!(read(&dst.join("shared 2.txt")), "from src");
        assert_eq!(read(&dst.join("new.txt")), "added");
        assert_eq!(read(&dst.join("keep.txt")), "dst original");
        assert_eq!(read(&dst.join("nested/clash.txt")), "nested dst");
        assert_eq!(read(&dst.join("nested/clash 2.txt")), "nested src");
        assert_eq!(read(&dst.join("nested/extra.txt")), "extra src");
        assert_eq!(read(&dst.join("only_in_src/a.txt")), "a");
        assert!(!job.0.results.lock().unwrap().is_empty());

        // 2. Merge Move: moves everything in, keeps clashes as both, removes emptied src.
        let dst2 = dir.join("dst2");
        fs::create_dir_all(dst2.join("nested")).unwrap();
        fs::write(dst2.join("shared.txt"), "existing").unwrap();
        fs::write(dst2.join(".DS_Store"), "dst2").unwrap();
        fs::write(dst2.join("nested/clash.txt"), "existing nested").unwrap();

        let job = run(Action::Move, &src, &dst2, Conflict::Merge);
        assert_eq!(codes(&job), []);
        assert!(!src.exists(), "emptied source folder should be removed after merge move");
        assert_eq!(read(&dst2.join("shared.txt")), "existing");
        assert_eq!(read(&dst2.join("shared 2.txt")), "from src");
        assert_eq!(read(&dst2.join("new.txt")), "added");
        assert_eq!(read(&dst2.join("nested/clash.txt")), "existing nested");
        assert_eq!(read(&dst2.join("nested/clash 2.txt")), "nested src");
        assert_eq!(read(&dst2.join("nested/extra.txt")), "extra src");
        assert_eq!(read(&dst2.join("only_in_src/a.txt")), "a");

        // 3. Merge Move refuses to merge a subfolder into its own ancestor.
        fs::create_dir_all(dir.join("anc/anc")).unwrap();
        fs::write(dir.join("anc/anc/safe.txt"), "safe").unwrap();
        let job = run(Action::Move, &dir.join("anc/anc"), &dir.join("anc"), Conflict::Merge);
        assert_eq!(codes(&job), [ERROR_REPLACES_SOURCE]);
        assert_eq!(read(&dir.join("anc/anc/safe.txt")), "safe");

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn creates_with_free_names_and_deletes_links_not_targets() {
        let dir = test_dir("create");
        assert_eq!(create(&dir.join("New"), true).unwrap(), dir.join("New"));
        assert_eq!(create(&dir.join("New"), true).unwrap(), dir.join("New 2"));
        fs::write(dir.join("New/f"), "x").unwrap();
        symlink(dir.join("New"), dir.join("link")).unwrap();
        delete(vec![dir.join("link"), dir.join("New 2")]).wait();
        assert!(dir.join("New/f").exists());
        assert!(!dir.join("New 2").exists());
        assert!(dir.join("link").symlink_metadata().is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn move_cleanup_keeps_late_additions_and_edits() {
        let dir = test_dir("late-edits");
        let src = dir.join("src");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("file"), "old").unwrap();
        let job = State::default();
        let mut copied = Some(Vec::new());
        assert!(copy_tree(&src, &dir.join("dst"), &job, false, &mut copied));
        fs::write(src.join("file"), "edited").unwrap();
        assert!(!remove_copied(copied.unwrap(), &job));
        assert_eq!(read(&src.join("file")), "edited");

        let mut copied = Some(Vec::new());
        assert!(copy_tree(&src, &dir.join("dst2"), &job, false, &mut copied));
        fs::write(src.join("extra"), "late").unwrap();
        assert!(!remove_copied(copied.unwrap(), &job));
        assert_eq!(read(&src.join("extra")), "late");
        fs::remove_dir_all(dir).unwrap();
    }

    /// Runs in FOUND_TEST_VOLUME too, if there is one: empty files get another
    /// number with every rename on FAT and exFAT.
    #[test]
    fn empty_files_are_recognized_on_every_disk() {
        let volume = std::env::var_os("FOUND_TEST_VOLUME").map(PathBuf::from);
        for root in [Some(test_dir("empty")), volume].into_iter().flatten() {
            let dir = root.join("found-empty");
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("new"), "").unwrap();
            fs::write(dir.join("old"), "").unwrap();
            let seen = Identity::read(&dir.join("old")).unwrap();
            fs::rename(dir.join("old"), dir.join("x")).unwrap();
            fs::rename(dir.join("x"), dir.join("old")).unwrap();
            let job = transfer_checked(
                Action::Move,
                vec![(dir.join("new"), dir.join("old"))],
                Conflict::Replace,
                "copy".into(),
                Some(HashMap::from([(dir.join("old"), seen)])),
                vec![],
            );
            job.wait();
            assert_eq!(codes(&job), [], "{}", dir.display());
            assert!(!dir.join("new").exists());
            // Another file is another file, even if it is as empty.
            fs::write(dir.join("other"), "").unwrap();
            let (a, b) = (dir.join("old"), dir.join("other"));
            std::thread::sleep(std::time::Duration::from_millis(5));
            fs::write(&b, "x").unwrap();
            assert!(!Identity::read(&a).unwrap().same_item(&Identity::read(&b).unwrap()));
            remove(&dir).unwrap();
        }
    }

    /// Attributes are kept in files of their own on a USB stick. With one in
    /// FOUND_TEST_VOLUME this is about them; on other disks it has to work too.
    #[test]
    fn attributes_travel_to_a_stick_and_back() {
        let local = test_dir("companions");
        let volume = std::env::var_os("FOUND_TEST_VOLUME").map_or(local.join("disk"), PathBuf::from);
        let stick = volume.join("found-stick");
        fs::create_dir_all(local.join("src/sub")).unwrap();
        fs::create_dir_all(&stick).unwrap();
        let files = ["a.txt", "b.txt", "sub/c.txt"];
        let mark = |path: &Path, args: &[&str]| {
            let out = std::process::Command::new("xattr").args(args).arg(path).output().unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        for file in files {
            fs::write(local.join("src").join(file), file).unwrap();
            mark(&local.join("src").join(file), &["-w", "test.mark", file]);
        }
        let there = |dir: &Path| {
            for file in files {
                assert_eq!(read(&dir.join(file)), file);
                assert_eq!(mark(&dir.join(file), &["-p", "test.mark"]), file);
            }
        };
        let done = |job: Job| assert_eq!(codes(&job), []);
        done(run(Action::Copy, &local.join("src"), &stick.join("one"), Conflict::KeepBoth));
        there(&stick.join("one"));
        done(run(Action::Copy, &stick.join("one"), &stick.join("two"), Conflict::KeepBoth));
        there(&stick.join("two"));
        fs::create_dir(stick.join("three")).unwrap();
        done(run(Action::Move, &stick.join("two"), &stick.join("three"), Conflict::Merge));
        there(&stick.join("three"));
        done(run(Action::Copy, &stick.join("one"), &stick.join("three"), Conflict::Replace));
        there(&stick.join("three"));
        done(run(Action::Move, &stick.join("one"), &local.join("back"), Conflict::KeepBoth));
        there(&local.join("back"));
        assert!(!stick.join("one").exists() && !local.join("back/._a.txt").exists());
        let job = delete(vec![stick.join("three")]);
        job.wait();
        done(job);
        assert_eq!(fs::read_dir(&stick).unwrap().count(), 0);
        remove(&stick).unwrap();
        fs::remove_dir_all(local).unwrap();
    }

    #[test]
    #[ignore = "needs FOUND_TEST_VOLUME on a second disk"]
    fn moving_between_volumes_preserves_a_new_source() {
        let dir = test_dir("move-changed");
        let from = dir.join("original");
        fs::write(&from, vec![7; 8_000_000]).unwrap();
        let dst = PathBuf::from(std::env::var("FOUND_TEST_VOLUME").unwrap())
            .join(dir.file_name().unwrap());
        let state = State::default();
        let watched = from.clone();
        state.set_notifier(crate::job::Notifier::new(move || {
            if fs::rename(&watched, watched.with_file_name("saved")).is_ok() {
                let _ = fs::write(&watched, "new");
            }
        }));
        let mut targets = Targets::default();
        transfer_one(Action::Move, &from, &dst, Conflict::KeepBoth, "copy", &mut targets, &state);
        assert!(dir.join("saved").exists());
        assert_eq!(fs::read_to_string(&from).ok().as_deref(), Some("new"));
        assert!(!state.failures.lock().unwrap().is_empty());
        fs::remove_file(dst).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    /// Needs a second volume: FOUND_TEST_VOLUME=/Volumes/X cargo test -- --ignored
    #[test]
    #[ignore]
    fn moves_between_volumes() {
        let volume = PathBuf::from(std::env::var("FOUND_TEST_VOLUME").unwrap());
        let dir = test_dir("volumes");
        fs::create_dir_all(dir.join("src/sub")).unwrap();
        fs::write(dir.join("src/sub/big"), vec![7; 20_000_000]).unwrap();
        symlink("sub/big", dir.join("src/link")).unwrap();

        let job = run(Action::Move, &dir.join("src"), &volume.join("src"), Conflict::KeepBoth);
        assert_eq!(codes(&job), []);
        assert!(!dir.join("src").exists());
        assert_eq!(volume.join("src/sub/big").metadata().unwrap().len(), 20_000_000);
        assert_eq!(fs::read_link(volume.join("src/link")).unwrap(), Path::new("sub/big"));
        assert_eq!(job.0.bytes_done.load(Relaxed), job.0.bytes_total.load(Relaxed));

        // Cancelling part-way keeps the source and leaves nothing behind.
        let job = transfer(
            Action::Move,
            vec![(volume.join("src"), dir.join("back"))],
            Conflict::KeepBoth,
            "copy".into(),
        );
        job.0.cancelled.store(true, Relaxed);
        job.wait();
        assert!(volume.join("src/sub/big").exists());
        assert!(!dir.join("back").exists());
        remove(&volume.join("src")).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn merge_does_not_corrupt_macos_app_bundles() {
        let dir = test_dir("merge-bundle");
        let src = dir.join("src/Demo.app");
        let dst = dir.join("dst/Demo.app");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("new.txt"), "v2").unwrap();
        fs::write(dst.join("old.txt"), "v1").unwrap();

        let job = run(Action::Copy, &src, &dst, Conflict::Merge);
        assert_eq!(codes(&job), []);
        // Original bundle must stay untouched, and the copied bundle gets a unique name.
        assert!(dst.join("old.txt").exists());
        assert!(!dst.join("new.txt").exists());
        let copy = dir.join("dst/Demo 2.app");
        assert!(copy.join("new.txt").exists());
        assert!(!copy.join("old.txt").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
