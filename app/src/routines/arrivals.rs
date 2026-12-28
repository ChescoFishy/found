//! What came into a folder since a routine began to look after it, and which of
//! it is complete. Only looks; what is ready is moved elsewhere.
use super::pattern::Pattern;
use crate::{
    operations::{Outcome, Work},
    platform::{identity, writers},
};
use found_core::{
    ops::{Action, Conflict},
    sys::{self, Identity},
};
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// For so long nothing about a file may change before it counts as complete.
pub const SETTLE: Duration = Duration::from_secs(2);
/// Files that come one after the other are moved together. The first waits no
/// longer than this for the rest.
const TOGETHER: Duration = Duration::from_secs(5);
/// An empty file that nobody fills in this time is only looked at again when
/// something else happens in its folder.
const EMPTY: Duration = Duration::from_secs(60 * 60);
/// What browsers and others call a file that is not all there.
const PARTIAL: [&str; 9] = [
    "crdownload",
    "download",
    "part",
    "partial",
    "opdownload",
    "aria2",
    "!ut",
    "bc!",
    "tmp",
];

/// Files that are where they are because someone, or a routine, put them there.
/// No routine takes them away again: neither what was undone nor what another
/// routine just brought, so two of them can't play ball.
enum Mark {
    /// It is on its way. Written before anything is moved, on the thread that
    /// moves it, so nobody can come upon the file first.
    Coming,
    There(Identity),
}
static MARKS: LazyLock<Mutex<HashMap<PathBuf, Mark>>> = LazyLock::new(Default::default);
fn marks() -> MutexGuard<'static, HashMap<PathBuf, Mark>> {
    MARKS.lock().unwrap_or_else(|e| e.into_inner())
}
/// Once it was seen, the next one of that name is another file.
fn is_marked(path: &Path, id: &Identity) -> bool {
    let mut marks = marks();
    let marked = match marks.get(path) {
        Some(Mark::Coming) => true,
        Some(Mark::There(was)) => was.same_item(id),
        None => false,
    };
    if marked {
        marks.remove(path);
    }
    marked
}
/// Do some work and remember that what it brings to one of these folders, which
/// have routines, stays there.
pub fn staying(work: Work, folders: Vec<PathBuf>, run: impl FnOnce(Work) -> Outcome) -> Outcome {
    if folders.is_empty() {
        return run(work);
    }
    let real = |p: &Path| p.canonicalize().ok();
    let known: Vec<_> = folders.iter().map(|p| (p, real(p))).collect();
    // The same folder can go by another path, through a link.
    let place = |paths: &[&Path]| -> Vec<PathBuf> {
        let mut seen: HashMap<&Path, Option<&PathBuf>> = HashMap::new();
        let all = paths.iter().filter_map(|path| {
            let (dir, name) = path.parent().zip(path.file_name())?;
            let folder = seen.entry(dir).or_insert_with(|| {
                let same = known.iter().find(|(p, _)| *p == dir).or_else(|| {
                    let here = real(dir)?;
                    known.iter().find(|(_, p)| p.as_ref() == Some(&here))
                });
                same.map(|(p, _)| *p)
            });
            folder.map(|dir| dir.join(name))
        });
        all.collect()
    };
    let mut coming = vec![];
    if let Work::Transfer(_, items, _) = work.operation() {
        let to: Vec<_> = items.iter().map(|(_, to)| to.as_path()).collect();
        coming = place(&to);
        marks().extend(coming.iter().map(|p| (p.clone(), Mark::Coming)))
    }
    let out = run(work);
    // It can have got another name, or not have gone at all.
    let made: Vec<_> = out.made.iter().map(PathBuf::as_path).collect();
    let made = place(&made)
        .into_iter()
        .filter_map(|p| Identity::read(&p).ok().map(|id| (p, Mark::There(id))));
    let made: Vec<_> = made.collect();
    let mut marks = marks();
    for path in coming {
        if matches!(marks.get(&path), Some(Mark::Coming)) {
            marks.remove(&path);
        }
    }
    marks.extend(made);
    drop(marks);
    out
}
/// Whether what this makes is to stay. What someone brings from somewhere else
/// arrives like any other file, unless a routine brought it there, which is
/// what `back` tells of two folders. A copy next to the original stays too.
pub fn stays(work: &Work, new: bool, back: impl Fn(&Path, &Path) -> bool) -> bool {
    let (Work::Transfer(_, items, _) | Work::Replace(_, items, _)) = work.operation() else {
        return true;
    };
    let mut sides = items.iter().filter_map(|(a, b)| a.parent().zip(b.parent()));
    !new || sides.any(|(a, b)| a == b || back(a, b))
}

/// A routine as it is needed to look for its files.
#[derive(Clone)]
pub struct Rule {
    pub id: u64,
    pub pattern: Pattern,
    pub to: PathBuf,
    pub known: Option<identity::Identity>,
}
#[derive(Clone, Debug)]
pub struct Ready {
    pub routine: u64,
    pub path: PathBuf,
    pub id: Identity,
}
#[derive(Debug)]
struct Waiting {
    was: Identity,
    first: Instant,
    /// Since when it is as it is now.
    since: Instant,
    empty: bool,
    ripe: bool,
}
/// Files that stay, indexed for O(1) lookup by name or `(dev, ino)` with a
/// small fallback list only for synthetic FAT/exFAT inodes.
#[derive(Debug, Default)]
struct Known {
    names: HashSet<OsString>,
    ids: HashSet<(u64, u64)>,
    synthetic: Vec<Identity>,
}
impl Known {
    fn with_capacity(cap: usize) -> Self {
        Self {
            names: HashSet::with_capacity(cap),
            ids: HashSet::with_capacity(cap),
            synthetic: Vec::new(),
        }
    }
    fn insert(&mut self, name: OsString, id: Identity) {
        self.names.insert(name);
        self.ids.insert(id.file_id());
        if id.is_synthetic() {
            self.synthetic.push(id);
        }
    }
    fn contains(&self, name: &OsStr, id: &Identity) -> bool {
        self.names.contains(name)
            || self.ids.contains(&id.file_id())
            || (id.is_synthetic() && self.synthetic.iter().any(|k| k.same_item(id)))
    }
}
/// All the files of a folder, by what is to be done about them.
#[derive(Debug, Default)]
pub struct Desk {
    /// Those that stay.
    known: Known,
    waiting: HashMap<OsString, Waiting>,
}
pub fn is_partial(name: &str) -> bool {
    let end = name.rsplit_once('.').map_or("", |(_, end)| end);
    PARTIAL.iter().any(|p| end.eq_ignore_ascii_case(p))
}
/// If `name` is `<base>.<partial_ext>`, return `<base>`.
fn partial_base(name: &[u8]) -> Option<&[u8]> {
    let dot = name.iter().rposition(|&b| b == b'.')?;
    let end = &name[dot + 1..];
    PARTIAL
        .iter()
        .any(|p| end.eq_ignore_ascii_case(p.as_bytes()))
        .then_some(&name[..dot])
}
/// The visible regular files of a folder, along with the set of base names
/// that have a partial-download sidecar next to them (empty when none exist).
type Files = Vec<(OsString, Identity)>;
fn files(dir: &Path) -> io::Result<(Files, HashSet<OsString>)> {
    let mut files = Vec::new();
    let mut partials = HashSet::new();
    sys::read_dir_identities(dir, |raw_name, id| {
        if let Some(base) = partial_base(raw_name) {
            partials.insert(OsStr::from_bytes(base).to_os_string());
        }
        if let Some(id) = id {
            files.push((OsStr::from_bytes(raw_name).to_os_string(), id));
        }
    })?;
    Ok((files, partials))
}
/// Complete visible filenames in `dir` (unsorted, without `PathBuf` or
/// `Identity` allocation), for lightweight counting in `learn()`.
pub fn complete_names_unsorted(dir: &Path) -> io::Result<Vec<String>> {
    let (files, partials) = files(dir)?;
    let names = files
        .into_iter()
        .filter_map(|(name, id)| {
            if id.is_empty() || (!partials.is_empty() && partials.contains(name.as_os_str())) {
                return None;
            }
            let text = name.to_string_lossy();
            (!is_partial(&text)).then(|| text.into_owned())
        })
        .collect();
    Ok(names)
}
/// Complete visible filenames in `dir`, sorted in display order for cached
/// pattern previews.
pub fn complete_names(dir: &Path) -> io::Result<Vec<String>> {
    let mut names = complete_names_unsorted(dir)?;
    names.sort_by_cached_key(|n| found_core::name::sort_key(n));
    Ok(names)
}
/// Count names matching `pattern`, stopping as soon as the count exceeds `limit`.
pub fn count_up_to(names: &[String], pattern: &Pattern, limit: usize) -> usize {
    let mut count = 0;
    for name in names {
        if pattern.matches(name) {
            count += 1;
            if count > limit {
                break;
            }
        }
    }
    count
}
/// Files in a folder that a pattern has and that are complete, to say how many
/// there are or to move them because someone asks for it.
pub fn there(dir: &Path, pattern: &Pattern) -> io::Result<Vec<(PathBuf, Identity)>> {
    let (files, partials) = files(dir)?;
    let mut found: Vec<_> = files
        .into_iter()
        .filter_map(|(name, id)| {
            if id.is_empty() || (!partials.is_empty() && partials.contains(name.as_os_str())) {
                return None;
            }
            let text = name.to_string_lossy();
            let whole = !is_partial(&text) && pattern.matches(&text);
            whole.then(|| (dir.join(&name), id))
        })
        .collect();
    found.sort_by_cached_key(|(p, _)| {
        found_core::name::sort_key(&p.file_name().unwrap_or_default().to_string_lossy())
    });
    Ok(found)
}
impl Desk {
    /// All that is there now is left alone, but for downloads that go on.
    pub fn begin(dir: &Path) -> io::Result<Self> {
        let (files, partials) = files(dir)?;
        marks().retain(|p, _| p.parent() != Some(dir));
        let mut known = Known::with_capacity(files.len());
        for (name, id) in files {
            if id.is_empty() || (!partials.is_empty() && partials.contains(name.as_os_str())) {
                continue;
            }
            if !is_partial(&name.to_string_lossy()) {
                known.insert(name, id);
            }
        }
        Ok(Self {
            known,
            waiting: HashMap::new(),
        })
    }
    /// What is complete and should go now. It is given out once: whatever
    /// happens to it, it is not asked for again.
    pub fn look(&mut self, dir: &Path, rules: &[Rule], now: Instant) -> io::Result<Vec<Ready>> {
        let (files, partials) = files(dir)?;
        let has_marks = {
            let m = marks();
            !m.is_empty() && m.keys().any(|p| p.parent() == Some(dir))
        };
        let mut known = Known::with_capacity(files.len());
        let mut waiting = HashMap::new();
        let mut ripe_targets = Vec::new();
        for (name, id) in files {
            let text = name.to_string_lossy();
            if is_partial(&text) {
                continue;
            }
            // The same name is the same file, saved again. Another name for
            // the same file is one that someone gave it.
            if self.known.contains(&name, &id)
                || (has_marks && is_marked(&dir.join(&name), &id))
                || !id.is_empty() && !rules.iter().any(|r| r.pattern.matches(&text))
            {
                known.insert(name, id);
                continue;
            }
            let empty = id.is_empty();
            let mut w = self.waiting.remove(&name).unwrap_or(Waiting {
                was: id,
                first: now,
                since: now,
                empty,
                ripe: false,
            });
            let same = w.was.same_item(&id) && w.was.unchanged(&id);
            let has_part = !partials.is_empty() && partials.contains(name.as_os_str());
            if !same || empty || has_part {
                w.since = now
            }
            (w.was, w.empty) = (id, empty);
            w.ripe = now - w.since >= SETTLE;
            if w.ripe {
                let (dev, ino) = id.file_id();
                ripe_targets.push((dev as u32, ino));
            }
            waiting.insert(name, w);
        }
        if !ripe_targets.is_empty() {
            let open = writers::written(&ripe_targets);
            if !open.is_empty() {
                for w in waiting.values_mut() {
                    if w.ripe {
                        let (dev, ino) = w.was.file_id();
                        if open.contains(&(dev as u32, ino)) {
                            (w.since, w.ripe) = (now, false);
                        }
                    }
                }
            }
        }
        (self.known, self.waiting) = (known, waiting);
        let ripe = || self.waiting.values().filter(|w| w.ripe);
        let coming = |w: &Waiting| !w.ripe && !w.empty && now - w.first < TOGETHER;
        let late = ripe().any(|w| now - w.first >= SETTLE + TOGETHER);
        if !late && self.waiting.values().any(coming) {
            return Ok(vec![]);
        }
        let names = self.waiting.iter().filter(|(_, w)| w.ripe);
        let mut ready: Vec<_> = names.map(|(n, w)| (n.clone(), w.was)).collect();
        ready.sort_by(|a, b| a.0.cmp(&b.0));
        let ready = ready.into_iter().filter_map(|(name, id)| {
            self.waiting.remove(&name);
            let text = name.to_string_lossy().into_owned();
            self.known.insert(name.clone(), id);
            // The first one in the list that wants it gets it.
            let rule = rules.iter().find(|r| r.pattern.matches(&text))?;
            Some(Ready {
                routine: rule.id,
                path: dir.join(name),
                id,
            })
        });
        Ok(ready.collect())
    }
    /// When to look again without being told. A file that grows changes nothing
    /// about its folder, so nobody tells.
    pub fn pause(&self, now: Instant) -> Option<Duration> {
        let each = self.waiting.values().filter_map(|w| {
            let age = now - w.first;
            // The longer it takes, the less a moment more matters.
            let pause = (age / 20).clamp(Duration::from_secs(1), Duration::from_secs(15));
            (!w.empty || age < EMPTY).then_some(pause)
        });
        each.min()
    }
}
/// What a routine does with the files it found. None is ever replaced.
pub fn errand(ready: &[Ready], to: impl Fn(u64) -> Option<PathBuf>) -> Option<Work> {
    let (mut items, mut ids) = (vec![], vec![]);
    for r in ready {
        if let Some((to, name)) = to(r.routine).zip(r.path.file_name()) {
            items.push((r.path.clone(), to.join(name)));
            // Another file of that name is not the one that was looked at.
            ids.push(Some(r.id))
        }
    }
    let keep = Some(Conflict::KeepBoth);
    let work = Work::Transfer(Action::Move, items, keep);
    (!ids.is_empty()).then(|| Work::Guarded(Box::new(work), ids))
}
