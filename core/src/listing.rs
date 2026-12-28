//! Reading a directory into sorted entries.

use std::cmp::Ordering;
use std::ffi::OsString;
use std::fs::Metadata;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use crate::name::SortKey;
use crate::{access, name, size, sys};

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// True for directories and for links that lead to one.
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_hidden: bool,
    /// True for bundle/package directories (e.g. `.app`), cached once so sorts
    /// and the UI do not check per comparison or on the main thread.
    pub is_package: bool,
    /// True when `size` is a lower-bound estimate from a budgeted folder walk.
    pub size_estimated: bool,
    /// Byte offset of the extension inside `name` (or `name.len()` if none),
    /// packed into the padding after the bools so Kind sorts avoid rescanning.
    ext_start: u32,
    /// Unknown for a directory whose contents have not been added up yet.
    pub size: Option<u64>,
    /// Milliseconds since 1970.
    pub modified: i64,
    pub created: i64,
    /// Inode status change time (ctime), nanoseconds since 1970.
    pub changed: i64,
    /// Most recent access/open time (max of filesystem atime and Found open log), ms since 1970.
    pub accessed: i64,
    /// How many times this item was opened or visited in Found.
    pub opens: u32,
    key: SortKey,
}

/// Which hidden files a listing or search includes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hidden {
    /// Hide both dotfiles (`.` prefix) and system-hidden items (`UF_HIDDEN`).
    #[default]
    None,
    /// Show files and folders starting with `.`, keeping other hidden items hidden.
    Dotfiles,
    /// Show all hidden items.
    All,
}

impl Hidden {
    #[inline]
    pub fn shows(self, name: &[u8], is_hidden: bool) -> bool {
        match self {
            Hidden::None => !is_hidden,
            Hidden::Dotfiles => !is_hidden || name.first() == Some(&b'.'),
            Hidden::All => true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortBy {
    Name,
    Modified,
    Created,
    Size,
    Kind,
    Accessed,
    Opens,
}

#[derive(Clone, Copy, Debug)]
pub struct Order {
    pub by: SortBy,
    pub ascending: bool,
    pub folders_first: bool,
}

impl Entry {
    /// `None` when the file disappeared while we were looking at it.
    pub fn read(path: PathBuf) -> Option<Entry> {
        let meta = path.symlink_metadata().ok()?;
        let name = match path.file_name() {
            Some(n) => n.to_string_lossy().into_owned(),
            None if path == Path::new("/") && meta.is_dir() => "/".into(),
            None => return None,
        };
        Some(Entry::new(path, name, &meta))
    }

    pub(crate) fn from_bulk(path: PathBuf, item: &sys::BulkItem<'_>) -> Entry {
        let name = match std::str::from_utf8(item.name) {
            Ok(s) => s.to_owned(),
            Err(_) => String::from_utf8_lossy(item.name).into_owned(),
        };
        let is_symlink = item.is_symlink;
        let is_dir = if is_symlink { path.is_dir() } else { item.is_dir };
        let is_package = is_dir && name::is_package_name(&name);
        let ext_start = ext_offset(name.as_bytes());
        let (size, size_estimated) = if is_dir {
            match size::cached_info(&path) {
                Some(m) => (Some(m.bytes), m.estimated),
                None => (None, false),
            }
        } else {
            (Some(item.size), false)
        };
        let stats = access::get(&path).unwrap_or_default();
        let key = name::sort_key(&name);
        Entry {
            path,
            name,
            is_dir,
            is_symlink,
            is_hidden: item.is_hidden,
            is_package,
            size_estimated,
            ext_start,
            size,
            modified: item.modified,
            created: item.created,
            changed: item.changed,
            accessed: item.accessed.max(stats.last_ms),
            opens: stats.count,
            key,
        }
    }

    fn new(path: PathBuf, name: String, meta: &Metadata) -> Entry {
        let is_symlink = meta.is_symlink();
        let is_dir = if is_symlink { path.is_dir() } else { meta.is_dir() };
        let is_package = is_dir && name::is_package_name(&name);
        let ext_start = ext_offset(name.as_bytes());
        let (size, size_estimated) = if is_dir {
            match size::cached_info(&path) {
                Some(m) => (Some(m.bytes), m.estimated),
                None => (None, false),
            }
        } else {
            (Some(meta.len()), false)
        };
        let stats = access::get(&path).unwrap_or_default();
        let fs_accessed = sys::system_time_to_millis(meta.accessed());
        Entry {
            size,
            size_estimated,
            is_hidden: sys::is_hidden(&name, meta),
            modified: sys::system_time_to_millis(meta.modified()),
            created: sys::system_time_to_millis(meta.created()),
            changed: meta.ctime().wrapping_mul(1_000_000_000).wrapping_add(meta.ctime_nsec()),
            accessed: fs_accessed.max(stats.last_ms),
            opens: stats.count,
            key: name::sort_key(&name),
            is_dir,
            is_symlink,
            is_package,
            ext_start,
            path,
            name,
        }
    }

    /// An item that is not on a disk by itself, as those in an archive. Its
    /// other facts can be filled in afterwards.
    pub fn made(path: PathBuf, name: String, is_dir: bool, size: Option<u64>) -> Entry {
        Entry {
            is_hidden: name.starts_with('.'),
            is_package: is_dir && name::is_package_name(&name),
            ext_start: ext_offset(name.as_bytes()),
            key: name::sort_key(&name),
            is_dir,
            is_symlink: false,
            size_estimated: false,
            size,
            modified: 0,
            created: 0,
            changed: 0,
            accessed: 0,
            opens: 0,
            path,
            name,
        }
    }

    #[inline]
    pub(crate) fn extension_bytes(&self) -> &[u8] {
        &self.name.as_bytes()[self.ext_start as usize..]
    }

    #[inline]
    pub fn is_folder(&self) -> bool {
        self.is_dir && !self.is_package
    }
}

/// Build `dir/name` with a single allocation (zero-copy into `PathBuf`).
#[inline]
pub(crate) fn join_bytes(dir_prefix: &[u8], name: &[u8]) -> PathBuf {
    let mut full = Vec::with_capacity(dir_prefix.len() + name.len());
    full.extend_from_slice(dir_prefix);
    full.extend_from_slice(name);
    PathBuf::from(OsString::from_vec(full))
}

pub(crate) fn dir_prefix(dir: &Path) -> Vec<u8> {
    let bytes = dir.as_os_str().as_bytes();
    let mut prefix = Vec::with_capacity(bytes.len() + 1);
    prefix.extend_from_slice(bytes);
    if !prefix.ends_with(b"/") {
        prefix.push(b'/');
    }
    prefix
}

pub fn list(dir: &Path, show_hidden: bool, order: Order) -> io::Result<Vec<Entry>> {
    list_with_hidden(dir, if show_hidden { Hidden::All } else { Hidden::None }, order)
}

pub fn list_with_hidden(dir: &Path, hidden: Hidden, order: Order) -> io::Result<Vec<Entry>> {
    let prefix = dir_prefix(dir);
    let (arena, records) = list_arena(dir, hidden, order)?;
    let mut entries = Vec::with_capacity(records.len());
    for r in records {
        let name_bytes = &arena[r.name_off..r.name_off + r.name_len as usize];
        let path = join_bytes(&prefix, name_bytes);
        let (name, ext_start) = match std::str::from_utf8(name_bytes) {
            Ok(s) => (s.to_owned(), r.ext_off),
            Err(_) => {
                let s = String::from_utf8_lossy(name_bytes).into_owned();
                let off = ext_offset(s.as_bytes());
                (s, off)
            }
        };
        entries.push(Entry {
            path,
            name,
            is_dir: r.is_dir,
            is_symlink: r.is_symlink,
            is_hidden: r.is_hidden,
            is_package: r.is_package,
            size_estimated: r.size_estimated,
            ext_start,
            size: if r.size < 0 { None } else { Some(r.size as u64) },
            modified: r.modified,
            created: r.created,
            changed: r.changed,
            accessed: r.accessed,
            opens: r.opens,
            key: r.key,
        });
    }
    Ok(entries)
}

/// How many items `dir` shows, without keeping any. Stops at `most`.
pub fn count(dir: &Path, hidden: Hidden, most: usize) -> io::Result<usize> {
    let mut n = 0;
    sys::read_dir_bulk(dir, sys::ScanMode::Listing, |item| {
        n += usize::from(hidden.shows(item.name, item.is_hidden));
        n < most
    })?;
    Ok(n)
}

/// A file while its folder is being read and sorted.
/// Only entry names live in the arena; all entries share the listed directory.
struct ArenaEntry {
    name_off: usize,
    name_len: u32,
    ext_off: u32,
    size: i64,
    modified: i64,
    created: i64,
    changed: i64,
    accessed: i64,
    opens: u32,
    is_dir: bool,
    is_symlink: bool,
    is_hidden: bool,
    is_package: bool,
    size_estimated: bool,
    key: SortKey,
}

impl ArenaEntry {
    #[inline]
    fn is_folder(&self) -> bool {
        self.is_dir && !self.is_package
    }

    #[inline]
    fn name_bytes<'a>(&self, arena: &'a [u8]) -> &'a [u8] {
        &arena[self.name_off..self.name_off + self.name_len as usize]
    }

    #[inline]
    fn extension_bytes<'a>(&self, arena: &'a [u8]) -> &'a [u8] {
        &arena[self.name_off + self.ext_off as usize..self.name_off + self.name_len as usize]
    }
}

/// Offset of the extension after the last dot (ignoring a leading dot), or
/// `bytes.len()` when there is no extension.
#[inline]
fn ext_offset(bytes: &[u8]) -> u32 {
    let mut i = bytes.len();
    while i > 1 {
        i -= 1;
        if bytes[i] == b'.' {
            return (i + 1) as u32;
        }
    }
    bytes.len() as u32
}

/// Reads the names into one block of memory and sorts light records, so that
/// paths are only built once, in their final order.
fn list_arena(
    dir: &Path,
    hidden: Hidden,
    order: Order,
) -> io::Result<(Box<[u8]>, Vec<ArenaEntry>)> {
    let prefix = dir_prefix(dir);
    let cached_sizes = size::cached_children(dir);
    let cached_access = access::dir_snapshot(dir);
    let mut arena = Vec::<u8>::new();
    let mut records = Vec::<ArenaEntry>::new();
    let mut temp_path = Vec::<u8>::new();

    sys::read_dir_bulk_batched(dir, sys::ScanMode::Listing, |item, batch| {
        if batch > 0 {
            arena.reserve(batch * 28);
            records.reserve(batch);
        }
        if !hidden.shows(item.name, item.is_hidden) {
            return true;
        }
        let name_off = arena.len();
        arena.extend_from_slice(item.name);
        let name_len = item.name.len() as u32;

        let is_symlink = item.is_symlink;
        let is_dir = if is_symlink {
            temp_path.clear();
            temp_path.extend_from_slice(&prefix);
            temp_path.extend_from_slice(item.name);
            Path::new(std::ffi::OsStr::from_bytes(&temp_path)).is_dir()
        } else {
            item.is_dir
        };

        let owned_lossy;
        let name_str: &str = match std::str::from_utf8(item.name) {
            Ok(s) => s,
            Err(_) => {
                owned_lossy = String::from_utf8_lossy(item.name).into_owned();
                &owned_lossy
            }
        };
        let is_package = is_dir && name::is_package_name(name_str);
        let os_name = std::ffi::OsStr::from_bytes(item.name);
        let (size, size_estimated) = if is_dir {
            match cached_sizes.as_ref().and_then(|m| m.get(os_name)) {
                Some(m) => (m.bytes.min(i64::MAX as u64) as i64, m.estimated),
                None => (-1, false),
            }
        } else {
            (item.size.min(i64::MAX as u64) as i64, false)
        };
        let stats = cached_access
            .as_ref()
            .and_then(|m| m.get(os_name))
            .copied()
            .unwrap_or_default();
        let key = name::sort_key(name_str);
        let ext_off = ext_offset(item.name);

        records.push(ArenaEntry {
            name_off,
            name_len,
            ext_off,
            size,
            modified: item.modified,
            created: item.created,
            changed: item.changed,
            accessed: item.accessed.max(stats.last_ms),
            opens: stats.count,
            is_dir,
            is_symlink,
            is_hidden: item.is_hidden,
            is_package,
            size_estimated,
            key,
        });
        true
    })?;

    let arena = arena.into_boxed_slice();
    records.sort_unstable_by(|a, b| {
        if order.folders_first && a.is_folder() != b.is_folder() {
            return b.is_folder().cmp(&a.is_folder());
        }
        let by_name = || {
            a.key
                .cmp(&b.key)
                .then_with(|| a.name_bytes(&arena).cmp(b.name_bytes(&arena)))
        };
        let main = match order.by {
            SortBy::Name => by_name(),
            SortBy::Modified => a.modified.cmp(&b.modified),
            SortBy::Created => a.created.cmp(&b.created),
            SortBy::Size => a.size.cmp(&b.size),
            SortBy::Kind => match (a.is_folder(), b.is_folder()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                (false, false) => {
                    cmp_ext_ignore_ascii_case(a.extension_bytes(&arena), b.extension_bytes(&arena))
                }
            },
            SortBy::Accessed => a.accessed.cmp(&b.accessed),
            SortBy::Opens => a.opens.cmp(&b.opens).then_with(|| a.accessed.cmp(&b.accessed)),
        };
        let main = if order.ascending { main } else { main.reverse() };
        if main == Ordering::Equal { by_name() } else { main }
    });
    Ok((arena, records))
}

#[inline]
fn cmp_ext_ignore_ascii_case(a: &[u8], b: &[u8]) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    a.iter()
        .map(|x| x.to_ascii_lowercase())
        .cmp(b.iter().map(|x| x.to_ascii_lowercase()))
}

pub fn sort(entries: &mut [Entry], order: Order) {
    entries.sort_unstable_by(|a, b| {
        if order.folders_first && a.is_folder() != b.is_folder() {
            return b.is_folder().cmp(&a.is_folder());
        }
        let by_name = || a.key.cmp(&b.key).then_with(|| a.path.cmp(&b.path));
        let main = match order.by {
            SortBy::Name => by_name(),
            SortBy::Modified => a.modified.cmp(&b.modified),
            SortBy::Created => a.created.cmp(&b.created),
            SortBy::Size => a.size.cmp(&b.size),
            SortBy::Kind => match (a.is_folder(), b.is_folder()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                (false, false) => {
                    cmp_ext_ignore_ascii_case(a.extension_bytes(), b.extension_bytes())
                }
            },
            SortBy::Accessed => a.accessed.cmp(&b.accessed),
            SortBy::Opens => a.opens.cmp(&b.opens).then_with(|| a.accessed.cmp(&b.accessed)),
        };
        let main = if order.ascending { main } else { main.reverse() };
        if main == Ordering::Equal { by_name() } else { main }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    const BY_NAME: Order = Order { by: SortBy::Name, ascending: true, folders_first: true };

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn lists_sorts_and_hides() {
        let dir = sys::test_dir("list");
        fs::write(dir.join("b10.txt"), "12345").unwrap();
        fs::write(dir.join("b2.txt"), "1").unwrap();
        fs::write(dir.join(".secret"), "").unwrap();
        fs::create_dir(dir.join("zoo")).unwrap();
        symlink(dir.join("zoo"), dir.join("alias")).unwrap();
        symlink("nowhere", dir.join("broken")).unwrap();

        let entries = list(&dir, false, BY_NAME).unwrap();
        assert_eq!(names(&entries), ["alias", "zoo", "b2.txt", "b10.txt", "broken"]);
        assert_eq!(count(&dir, Hidden::None, 100).unwrap(), 5);
        assert_eq!(count(&dir, Hidden::All, 100).unwrap(), 6);
        assert_eq!(count(&dir, Hidden::All, 2).unwrap(), 2);
        assert!(count(&dir.join("nowhere"), Hidden::All, 2).is_err());
        assert!(entries[0].is_symlink && entries[0].is_dir);
        assert_eq!(entries[1].size, None);
        assert_eq!(entries[3].size, Some(5));
        assert_eq!(list(&dir, true, BY_NAME).unwrap().len(), 6);

        // Folders stay on top when the order is reversed.
        let order = Order { by: SortBy::Size, ascending: false, folders_first: true };
        let entries = list(&dir, false, order).unwrap();
        assert_eq!(names(&entries)[..2], ["alias", "zoo"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folders_can_be_sorted_among_files() {
        let dir = sys::test_dir("mixed");
        fs::write(dir.join("b.txt"), "12345").unwrap();
        fs::write(dir.join("d.md"), "1").unwrap();
        fs::create_dir(dir.join("a")).unwrap();
        fs::create_dir(dir.join("c")).unwrap();
        fs::create_dir(dir.join("App.app")).unwrap();

        let sorted = |by, ascending, folders_first| {
            let order = Order { by, ascending, folders_first };
            let mut entries = list(&dir, false, order).unwrap();
            let listed: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
            // Search results take the other way to the same order.
            entries.reverse();
            sort(&mut entries, order);
            assert_eq!(names(&entries), listed);
            listed
        };
        assert_eq!(sorted(SortBy::Name, true, false), ["a", "App.app", "b.txt", "c", "d.md"]);
        assert_eq!(sorted(SortBy::Name, false, false), ["d.md", "c", "b.txt", "App.app", "a"]);
        // An app opens like a file, so it is not among the folders.
        assert_eq!(sorted(SortBy::Name, false, true), ["c", "a", "d.md", "b.txt", "App.app"]);
        // Folders nobody has measured count as the smallest, in order of name.
        assert_eq!(sorted(SortBy::Size, false, false), ["b.txt", "d.md", "a", "App.app", "c"]);
        // A folder is a kind too, and it comes before the others.
        assert_eq!(sorted(SortBy::Kind, true, false), ["a", "c", "App.app", "d.md", "b.txt"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_folder_is_an_error() {
        assert!(list(Path::new("/no/such/folder"), false, BY_NAME).is_err());
    }

    #[test]
    fn bulk_listing_matches_fallback_identically() {
        let dir = sys::test_dir("bulk-parity");
        fs::write(dir.join("plain.txt"), "hello world").unwrap();
        fs::write(dir.join("Árbol Ñandú.pdf"), "123456789").unwrap();
        fs::write(dir.join("A\u{301}rbol-nfd.txt"), "nfd").unwrap();
        fs::write(dir.join(".dotfile"), "secret").unwrap();
        fs::write(dir.join("flag_hidden.txt"), "chflags").unwrap();
        // Set UF_HIDDEN on flag_hidden.txt via macOS chflags.
        let status = std::process::Command::new("/usr/bin/chflags")
            .arg("hidden")
            .arg(dir.join("flag_hidden.txt"))
            .status()
            .unwrap();
        assert!(status.success());

        fs::create_dir(dir.join("SubFolder")).unwrap();
        fs::create_dir(dir.join("Demo.app")).unwrap();
        symlink(dir.join("SubFolder"), dir.join("link_to_dir")).unwrap();
        symlink(dir.join("plain.txt"), dir.join("link_to_file")).unwrap();
        symlink("nowhere_at_all", dir.join("broken_link")).unwrap();

        // Set a specific past modification time on one file.
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
        fs::File::open(dir.join("plain.txt")).unwrap().set_modified(old).unwrap();

        for show_hidden in [false, true] {
            let bulk = list(&dir, show_hidden, BY_NAME).unwrap();

            let prefix = dir_prefix(&dir);
            let mut fallback = Vec::new();
            sys::read_dir_fallback(&dir, |item| {
                if !show_hidden && item.is_hidden {
                    return true;
                }
                fallback.push(Entry::from_bulk(join_bytes(&prefix, item.name), item));
                true
            })
            .unwrap();
            sort(&mut fallback, BY_NAME);

            assert_eq!(bulk.len(), fallback.len(), "show_hidden={show_hidden}");
            for (a, b) in bulk.iter().zip(fallback.iter()) {
                assert_eq!(a.path, b.path);
                assert_eq!(a.name, b.name);
                assert_eq!(a.is_dir, b.is_dir, "is_dir mismatch for {}", a.name);
                assert_eq!(a.is_symlink, b.is_symlink, "is_symlink mismatch for {}", a.name);
                assert_eq!(a.is_hidden, b.is_hidden, "is_hidden mismatch for {}", a.name);
                assert_eq!(a.is_package, b.is_package, "is_package mismatch for {}", a.name);
                assert_eq!(a.size, b.size, "size mismatch for {}", a.name);
                assert_eq!(a.modified, b.modified, "modified mismatch for {}", a.name);
                assert_eq!(a.created, b.created, "created mismatch for {}", a.name);
                assert_eq!(a.changed, b.changed, "changed mismatch for {}", a.name);
            }

            // Also check list_arena matches list across every sort mode.
            for by in [
                SortBy::Name,
                SortBy::Modified,
                SortBy::Created,
                SortBy::Size,
                SortBy::Kind,
                SortBy::Accessed,
                SortBy::Opens,
            ] {
                for (ascending, folders_first) in [(true, true), (true, false), (false, true), (false, false)] {
                    let ord = Order { by, ascending, folders_first };
                    let expected = list(&dir, show_hidden, ord).unwrap();
                    let hidden = if show_hidden { Hidden::All } else { Hidden::None };
                    let (arena, records) = list_arena(&dir, hidden, ord).unwrap();
                    assert_eq!(records.len(), expected.len());
                    for (e, r) in expected.iter().zip(records.iter()) {
                        let r_name = &arena[r.name_off..r.name_off + r.name_len as usize];
                        assert_eq!(r_name, e.name.as_bytes());
                        assert_eq!(r.size, e.size.map_or(-1, |s| s as i64));
                        assert_eq!(r.modified, e.modified);
                        assert_eq!(r.created, e.created);
                        assert_eq!(r.changed, e.changed);
                        assert_eq!(r.is_dir, e.is_dir);
                        assert_eq!(r.is_symlink, e.is_symlink);
                        assert_eq!(r.is_hidden, e.is_hidden);
                        assert_eq!(r.is_package, e.is_package);
                    }
                }
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn xattr_write_bumps_changed_without_changing_modified() {
        let dir = sys::test_dir("xattr-ctime");
        let file = dir.join("tagged.txt");
        fs::write(&file, "hello").unwrap();
        let before = list(&dir, false, BY_NAME).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        sys::set_xattr(&file, "com.apple.metadata:_kMDItemUserTags", b"dummy").unwrap();
        let after = list(&dir, false, BY_NAME).unwrap();
        assert_eq!(before.len(), 1);
        assert_eq!(after.len(), 1);
        assert_eq!(before[0].modified, after[0].modified);
        assert_ne!(before[0].changed, after[0].changed);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn dotfiles_mode_shows_leading_dot_without_uf_hidden() {
        let dir = sys::test_dir("dotfiles-filter");
        fs::write(dir.join("visible.txt"), "a").unwrap();
        fs::write(dir.join(".env"), "b").unwrap();
        fs::write(dir.join("system_hidden.txt"), "c").unwrap();
        let status = std::process::Command::new("/usr/bin/chflags")
            .arg("hidden")
            .arg(dir.join("system_hidden.txt"))
            .status()
            .unwrap();
        assert!(status.success());

        let none = list_with_hidden(&dir, Hidden::None, BY_NAME).unwrap();
        let dots = list_with_hidden(&dir, Hidden::Dotfiles, BY_NAME).unwrap();
        let all = list_with_hidden(&dir, Hidden::All, BY_NAME).unwrap();

        assert_eq!(names(&none), ["visible.txt"]);
        assert_eq!(names(&dots), [".env", "visible.txt"]);
        assert!(dots[0].is_hidden);
        assert_eq!(names(&all), [".env", "system_hidden.txt", "visible.txt"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sorts_by_most_opened_and_last_opened() {
        let dir = sys::test_dir("sort-access");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        let c = dir.join("c.txt");
        fs::write(&a, "1").unwrap();
        fs::write(&b, "2").unwrap();
        fs::write(&c, "3").unwrap();

        let future = 4_000_000_000_000i64;
        access::record(&a, future + 100);
        access::record(&b, future + 200);
        access::record(&b, future + 200);
        access::record(&b, future + 200);
        access::record(&c, future + 500);

        let by_recent = list(
            &dir,
            false,
            Order { by: SortBy::Accessed, ascending: false, folders_first: true },
        )
        .unwrap();
        assert_eq!(names(&by_recent), ["c.txt", "b.txt", "a.txt"]);

        let by_opens = list(
            &dir,
            false,
            Order { by: SortBy::Opens, ascending: false, folders_first: true },
        )
        .unwrap();
        assert_eq!(names(&by_opens), ["b.txt", "c.txt", "a.txt"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn root_entry_can_be_read_and_kind_sort_ignores_folder_dots() {
        let root = Entry::read(PathBuf::from("/")).expect("root directory should be readable");
        assert!(root.is_dir);
        assert_eq!(root.path, Path::new("/"));

        let dir = sys::test_dir("kind-folder-dots");
        fs::create_dir(dir.join("alpha.zz")).unwrap();
        fs::create_dir(dir.join("beta.aa")).unwrap();
        fs::create_dir(dir.join("gamma")).unwrap();

        let entries = list(
            &dir,
            false,
            Order { by: SortBy::Kind, ascending: true, folders_first: true },
        )
        .unwrap();
        assert_eq!(names(&entries), ["alpha.zz", "beta.aa", "gamma"]);
        fs::remove_dir_all(dir).unwrap();
    }
}
