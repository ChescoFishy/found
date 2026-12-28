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
    collections::HashMap,
    ffi::OsString,
    fs::Metadata,
    io,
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
/// All the files of a folder, by what is to be done about them.
#[derive(Debug, Default)]
pub struct Desk {
    /// Those that stay, by name.
    known: HashMap<OsString, Identity>,
    waiting: HashMap<OsString, Waiting>,
}
pub fn is_partial(name: &str) -> bool {
    let end = name.rsplit_once('.').map_or("", |(_, end)| end);
    PARTIAL.iter().any(|p| end.eq_ignore_ascii_case(p))
}
/// The files of a folder that show, with all names there are.
type Files = Vec<(OsString, Metadata)>;
fn files(dir: &Path) -> io::Result<(Files, Vec<OsString>)> {
    let (mut files, mut names) = (vec![], vec![]);
    for item in std::fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        names.push(name.clone());
        // It can be gone by now.
        let Ok(meta) = item.path().symlink_metadata() else {
            continue;
        };
        if meta.is_file() && !sys::is_hidden(&name.to_string_lossy(), &meta) {
            files.push((name, meta))
        }
    }
    Ok((files, names))
}
/// Whether next to a file lies what it is still being made from.
fn has_partial(name: &str, all: &[OsString]) -> bool {
    all.iter().any(|other| {
        let other = other.to_string_lossy();
        let rest = other.strip_prefix(name).and_then(|r| r.strip_prefix('.'));
        rest.is_some_and(|end| PARTIAL.iter().any(|p| end.eq_ignore_ascii_case(p)))
    })
}
/// Files in a folder that a pattern has and that are complete, to say how many
/// there are or to move them because someone asks for it.
pub fn there(dir: &Path, pattern: &Pattern) -> io::Result<Vec<(PathBuf, Identity)>> {
    let (files, names) = files(dir)?;
    let mut found: Vec<_> = files
        .into_iter()
        .filter_map(|(name, meta)| {
            let text = name.to_string_lossy();
            let whole = pattern.matches(&text)
                && meta.len() > 0
                && !is_partial(&text)
                && !has_partial(&text, &names);
            whole.then(|| (dir.join(&name), Identity::of(&meta)))
        })
        .collect();
    found.sort_by_key(|(p, _)| {
        found_core::name::sort_key(&p.file_name().unwrap_or_default().to_string_lossy())
            .as_slice()
            .to_vec()
    });
    Ok(found)
}
impl Desk {
    /// All that is there now is left alone, but for downloads that go on.
    pub fn begin(dir: &Path) -> io::Result<Self> {
        let (files, names) = files(dir)?;
        marks().retain(|p, _| p.parent() != Some(dir));
        let known = files.into_iter().filter(|(name, meta)| {
            let name = name.to_string_lossy();
            meta.len() > 0 && !is_partial(&name) && !has_partial(&name, &names)
        });
        Ok(Self {
            known: known.map(|(n, m)| (n, Identity::of(&m))).collect(),
            waiting: HashMap::new(),
        })
    }
    /// What is complete and should go now. It is given out once: whatever
    /// happens to it, it is not asked for again.
    pub fn look(&mut self, dir: &Path, rules: &[Rule], now: Instant) -> io::Result<Vec<Ready>> {
        let (files, names) = files(dir)?;
        let mut known = HashMap::with_capacity(files.len());
        let mut waiting = HashMap::new();
        for (name, meta) in files {
            let id = Identity::of(&meta);
            let text = name.to_string_lossy();
            if is_partial(&text) {
                continue;
            }
            // The same name is the same file, saved again. Another name for
            // the same file is one that someone gave it.
            if self.known.contains_key(&name)
                || self.known.values().any(|k| k.same_item(&id))
                || is_marked(&dir.join(&name), &id)
                || meta.len() > 0 && !rules.iter().any(|r| r.pattern.matches(&text))
            {
                known.insert(name, id);
                continue;
            }
            let empty = meta.len() == 0;
            let mut w = self.waiting.remove(&name).unwrap_or(Waiting {
                was: id,
                first: now,
                since: now,
                empty,
                ripe: false,
            });
            let same = w.was.same_item(&id) && w.was.unchanged(&id);
            if !same || empty || has_partial(&text, &names) {
                w.since = now
            }
            (w.was, w.empty) = (id, empty);
            w.ripe = now - w.since >= SETTLE;
            if w.ripe && writers::is_written(&dir.join(&name)) {
                (w.since, w.ripe) = (now, false)
            }
            waiting.insert(name, w);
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
