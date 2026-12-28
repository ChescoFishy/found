//! Routines: files that arrive in one folder and fit a pattern go to another by
//! themselves. Found offers one when someone did the same by hand three times.
//! All it knows stays in a file next to the settings.
use super::*;
use found_core::ops::Action;
use jobs::Step;
use load::Moves;
use locale::{count, trf};
use operations::{Outcome, Work};
use platform::identity;
use serde::{Deserialize, Serialize};
use std::{
    sync::{LazyLock, mpsc::Sender},
    time::Duration,
};

mod arrivals;
mod habits;
mod keeper;
mod page;
mod pattern;
pub use arrivals::staying;
use habits::{Habits, Move, Suggestion};
use keeper::Trouble;
use pattern::Pattern;

/// Seconds since 1970, for what is kept from one day to the next.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
/// How many of the things a routine did are kept, and for how long.
const DEEDS: usize = 10;
const AGE: u64 = habits::AGE;
/// How long an offer waits in front of someone's eyes.
const OFFERED: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Routine {
    id: u64,
    pattern: String,
    pub from: PathBuf,
    pub to: PathBuf,
    #[serde(default)]
    off: bool,
    /// To find the folders again after another app renamed them.
    #[serde(default)]
    from_id: Option<identity::Identity>,
    #[serde(default)]
    to_id: Option<identity::Identity>,
    /// The latest first.
    #[serde(default)]
    done: Vec<Deed>,
}
/// Something a routine did, or could not do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Deed {
    at: u64,
    /// What the file was called where it came from.
    name: String,
    /// Where it is now. With an error it is where it was.
    path: PathBuf,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    undone: bool,
}
/// What someone does not want to be asked about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Refusal {
    from: PathBuf,
    to: PathBuf,
    pattern: String,
    /// Never again without it.
    until: Option<u64>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Don't look for habits.
    silent: bool,
    list: Vec<Routine>,
    moves: Habits,
    refused: Vec<Refusal>,
    next: u64,
}
struct Offer {
    what: Suggestion,
    window: WeakEntity<Browser>,
    number: u64,
}
/// What the job of a routine is about: its files and which one wanted each.
pub struct Errand(Vec<(u64, PathBuf)>);
impl Errand {
    fn new(ready: &[arrivals::Ready]) -> Self {
        Self(ready.iter().map(|r| (r.routine, r.path.clone())).collect())
    }
}
#[derive(Default)]
pub struct Routines {
    saved: Saved,
    /// Until it was read nothing is written over it.
    loaded: bool,
    keepers: Vec<keeper::Keeper>,
    trouble: HashMap<u64, Trouble>,
    /// Which of it was said in a window.
    said: HashMap<u64, Trouble>,
    offer: Option<Offer>,
    offers: u64,
    sheet: page::Sheet,
}
impl Global for Routines {}

const FILE: &str = "routines.json";
static WRITER: LazyLock<Sender<Saved>> = LazyLock::new(|| settings::writer(FILE));

/// Read what there is and begin to look after its folders.
pub fn start(cx: &mut App) {
    cx.set_global(Routines::default());
    let saved = cx.background_executor().spawn(async { read() });
    cx.spawn(async move |cx| {
        let saved = saved.await;
        cx.update(|cx| {
            let all = cx.global_mut::<Routines>();
            all.saved = saved;
            all.loaded = true;
            all.saved.prune();
            keeper::tend(cx)
        });
        // What is too old goes even if nothing happens for days.
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(6 * 60 * 60))
                .await;
            cx.update(|cx| {
                let mut saved = cx.global::<Routines>().saved.clone();
                saved.prune();
                if saved != cx.global::<Routines>().saved {
                    cx.global_mut::<Routines>().saved = saved;
                    cx.global::<Routines>().save()
                }
            })
        }
    })
    .detach()
}
fn read() -> Saved {
    let path = settings::data_dir().join(FILE);
    let Ok(text) = std::fs::read(&path) else {
        return Saved::default();
    };
    serde_json::from_slice(&text).unwrap_or_else(|e| {
        eprintln!("Cannot read {FILE}: {e}");
        // The next change would write over it.
        let _ = std::fs::copy(&path, path.with_extension("unread.json"));
        Saved::default()
    })
}
impl Saved {
    fn prune(&mut self) {
        let now = now();
        self.moves.prune();
        self.refused.retain(|r| r.until.is_none_or(|t| t > now));
        for r in &mut self.list {
            r.done.truncate(DEEDS);
            r.done.retain(|d| d.at.saturating_add(AGE) > now)
        }
    }
    fn moved(&mut self, moves: &Moves) {
        let follow = |path: &mut PathBuf| {
            if let Some(to) = moves.place(path) {
                *path = to
            }
        };
        for r in &mut self.list {
            [&mut r.from, &mut r.to].into_iter().for_each(follow);
            r.done.iter_mut().for_each(|d| follow(&mut d.path))
        }
        for r in &mut self.refused {
            [&mut r.from, &mut r.to].into_iter().for_each(follow)
        }
        self.moves.moved(moves)
    }
    /// Someone said already what should happen with this file, or should not.
    fn is_settled(&self, from: &Path, to: &Path, name: &str) -> bool {
        let fits = |pattern: &str| Pattern::new(pattern).matches(name);
        let refused = |r: &Refusal| r.from == from && r.to == to && fits(&r.pattern);
        self.list.iter().any(|r| r.from == from && fits(&r.pattern))
            || self.refused.iter().any(refused)
    }
    /// What to offer after the last move. `there` says how many files a pattern
    /// would take that someone left in the folder.
    fn suggest(&self, there: impl Fn(&Path, &Pattern) -> Option<usize>) -> Option<Suggestion> {
        self.moves.suggest().into_iter().find(|s| {
            // One that brings the same files back would only be confusing.
            let turns = self.list.iter().any(|r| r.from == s.to && r.to == s.from);
            !turns && there(&s.from, &Pattern::new(&s.pattern)).is_some_and(|n| n <= s.may_leave())
        })
    }
    /// Files a routine moved were moved again by undo or redo.
    fn retrace(&mut self, moved: &operations::Pairs, undone: bool) {
        for (from, to) in moved {
            for r in &mut self.list {
                let deed = r
                    .done
                    .iter_mut()
                    .find(|d| d.error.is_none() && d.undone != undone && d.path == *from);
                if let Some(deed) = deed {
                    (deed.path, deed.undone) = (to.clone(), undone)
                }
            }
        }
    }
    fn did(&mut self, errand: &Errand, out: &Outcome) {
        let at = now();
        for (id, path) in &errand.0 {
            let Some(r) = self.list.iter_mut().find(|r| r.id == *id) else {
                continue;
            };
            let to = out.moved.iter().find(|(from, _)| from == path);
            let error = out.errors.iter().find(|(from, _)| from == path);
            if to.is_none() && error.is_none() {
                // It was stopped before this one.
                continue;
            }
            r.done.insert(
                0,
                Deed {
                    at,
                    name: name(path),
                    path: to.map_or(path, |(_, to)| to).clone(),
                    error: to.is_none().then(|| error.unwrap().1.clone()),
                    undone: false,
                },
            );
            r.done.truncate(DEEDS)
        }
    }
}
impl Routines {
    fn list(&self) -> &[Routine] {
        &self.saved.list
    }
    fn save(&self) {
        if self.loaded {
            let _ = WRITER.send(self.saved.clone());
        }
    }
    /// The folders to look after.
    fn sources(&self) -> HashSet<PathBuf> {
        let on = self.saved.list.iter().filter(|r| !r.off);
        on.map(|r| r.from.clone()).collect()
    }
    fn rules(&self, dir: &Path) -> (Option<identity::Identity>, Vec<arrivals::Rule>) {
        let here = || self.saved.list.iter().filter(|r| !r.off && r.from == dir);
        let rules = here().map(|r| arrivals::Rule {
            id: r.id,
            pattern: Pattern::new(&r.pattern),
            to: r.to.clone(),
            known: r.to_id,
        });
        (here().find_map(|r| r.from_id), rules.collect())
    }
    /// Leave out files that no routine wants any more.
    fn keep_wanted(&self, ready: &mut Vec<arrivals::Ready>) {
        ready.retain(|file| {
            let name = name(&file.path);
            let mut list = self.saved.list.iter();
            list.any(|r| r.id == file.routine && !r.off && Pattern::new(&r.pattern).matches(&name))
        })
    }
    fn add(&mut self, pattern: String, from: PathBuf, to: PathBuf) {
        self.saved.next += 1;
        self.saved.list.push(Routine {
            id: self.saved.next,
            pattern,
            from,
            to,
            off: false,
            from_id: None,
            to_id: None,
            done: vec![],
        })
    }
    /// Take the offer away. What it was about is settled, either way.
    fn settle(&mut self) -> Option<Suggestion> {
        let what = self.offer.take()?.what;
        let pattern = Pattern::new(&what.pattern);
        self.saved.moves.settle(&what.from, &what.to, &pattern);
        Some(what)
    }
    fn refuse(&mut self, forever: bool) {
        if let Some(what) = self.settle() {
            self.saved.refused.push(Refusal {
                from: what.from,
                to: what.to,
                pattern: what.pattern,
                until: (!forever).then(|| now() + AGE),
            });
            self.save()
        }
    }
    /// Without suggestions there is no reason to remember what was moved.
    fn silence(&mut self, silent: bool) {
        self.saved.silent = silent;
        if silent {
            self.offer = None;
            self.saved.moves = Habits::default();
            self.saved.refused.retain(|r| r.until.is_none())
        }
        self.save()
    }
}

/// The folders where what this work brings has to stay.
pub fn stay(work: &Work, step: Step, by: Option<&Arc<Errand>>, cx: &App) -> Vec<PathBuf> {
    let all = cx.global::<Routines>();
    let back = |from: &Path, to: &Path| {
        let mut all = all.saved.list.iter();
        all.any(|r| r.from == to && from.starts_with(&r.to))
    };
    if arrivals::stays(work, step == Step::New && by.is_none(), back) {
        all.sources().into_iter().collect()
    } else {
        vec![]
    }
}
/// Some work ended: learn from it, or remember what a routine did.
pub fn done(
    work: &Work,
    step: Step,
    by: Option<&Arc<Errand>>,
    out: &Outcome,
    moves: &Moves,
    window: &WeakEntity<Browser>,
    cx: &mut App,
) {
    if moves.is_empty() && by.is_none() {
        return;
    }
    let all = cx.global_mut::<Routines>();
    let (old, before) = (all.saved.clone(), all.sources());
    if by.is_none() && step != Step::New {
        all.saved.retrace(&out.moved, step == Step::Undo)
    }
    all.saved.moved(moves);
    all.keepers.iter().for_each(|k| k.moved(moves));
    let mut learned = vec![];
    if let Some(errand) = by {
        all.saved.did(errand, out)
    } else if let Work::Transfer(Action::Move, ..) | Work::Replace(Action::Move, ..) =
        work.operation()
        && step != Step::Redo
    {
        for (from, to) in &out.moved {
            let Some(((a, b), file)) = from.parent().zip(to.parent()).zip(to.file_name()) else {
                continue;
            };
            // Whoever takes a file back did not want it there.
            let back = all.saved.moves.forget(b, a, &file.to_string_lossy());
            if !back && step == Step::New {
                learned.push((from.clone(), to.clone()))
            }
        }
        let moves = &all.saved.moves;
        all.offer = all.offer.take().filter(|o| moves.support(&o.what))
    }
    if all.saved != old {
        all.save()
    }
    // A folder went to the Trash, or came back from there.
    let gone = |path: &Path| moves.removed(path).is_some();
    let gone = all.saved.list.iter().any(|r| gone(&r.from) || gone(&r.to));
    if before != all.sources() || gone || !all.trouble.is_empty() {
        keeper::tend(cx)
    }
    if !learned.is_empty() {
        learn(learned, window.clone(), cx)
    }
}
/// Another app renamed or moved folders.
pub fn moved(moves: &Moves, cx: &mut App) {
    let all = cx.global_mut::<Routines>();
    all.saved.moved(moves);
    all.keepers.iter().for_each(|k| k.moved(moves));
    all.save();
    keeper::tend(cx)
}
/// Remember a move by hand, and see whether it became a habit.
fn learn(moved: operations::Pairs, window: WeakEntity<Browser>, cx: &mut App) {
    let all = cx.global::<Routines>();
    if all.saved.silent || !all.loaded || moved.len() > habits::NAMES {
        return;
    }
    let look = cx.background_executor().spawn(async move { files(moved) });
    cx.spawn(async move |cx| {
        for new in look.await {
            let saved = cx.update(|cx| {
                let all = cx.global_mut::<Routines>();
                let (from, to) = (new.from.clone(), new.to.clone());
                let mut new = new;
                let settled = |n: &String| all.saved.is_settled(&from, &to, n);
                new.names.retain(|n| !settled(n));
                if new.names.is_empty() || all.saved.silent {
                    return None;
                }
                all.saved.moves.add(new);
                all.save();
                Some(all.saved.clone())
            });
            let Some(saved) = saved else { continue };
            let what = cx
                .background_executor()
                .spawn(async move {
                    saved.suggest(|dir, pattern| Some(arrivals::there(dir, pattern).ok()?.len()))
                })
                .await;
            if let Some(what) = what {
                cx.update(|cx| offer(what, window.clone(), cx))
            }
        }
    })
    .detach()
}
/// The moves worth remembering: of files anyone can see, one for each folder.
fn files(moved: operations::Pairs) -> Vec<Move> {
    let mut all: Vec<Move> = vec![];
    for (from, to) in moved {
        let Some(((a, b), file)) = from.parent().zip(to.parent()).zip(from.file_name()) else {
            continue;
        };
        let file = file.to_string_lossy().into_owned();
        // Asked where it is now. If it is not there any more, it was taken back.
        let Ok(meta) = to.symlink_metadata() else {
            continue;
        };
        if a == b
            || !meta.is_file()
            || found_core::sys::is_hidden(&file, &meta)
            || load::in_trash(&from)
            || load::in_trash(&to)
        {
            continue;
        }
        match all.iter_mut().find(|m| m.from == a && m.to == b) {
            Some(m) => m.names.push(file),
            None => all.push(Move {
                at: now(),
                from: a.into(),
                to: b.into(),
                names: vec![file],
            }),
        }
    }
    all
}
fn question(what: &Suggestion) -> String {
    trf(
        "Always move %1$@ from “%2$@” to “%3$@”?",
        &[
            &what.pattern,
            &paths::shown(&what.from),
            &paths::shown(&what.to),
        ],
    )
}
/// Put it in the corner of the window where the files were moved.
fn offer(what: Suggestion, window: WeakEntity<Browser>, cx: &mut App) {
    let all = cx.global_mut::<Routines>();
    // It can have been taken back, or turned off, while the folder was read.
    if all.saved.silent || !all.saved.moves.support(&what) || window.upgrade().is_none() {
        return;
    }
    all.offers += 1;
    let number = all.offers;
    platform::say(&question(&what));
    all.offer = Some(Offer {
        what,
        window: window.clone(),
        number,
    });
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(OFFERED).await;
            let over = cx.update(|cx| {
                let offer = cx.global::<Routines>().offer.as_ref();
                if offer.is_none_or(|o| o.number != number) {
                    return true;
                }
                match window.upgrade() {
                    // Nobody saw it. The next move can bring it again.
                    None => cx.global_mut::<Routines>().offer = None,
                    Some(w) if !w.read(cx).front => return false,
                    Some(_) => cx.global_mut::<Routines>().refuse(false),
                }
                true
            });
            if over {
                break;
            }
        }
    })
    .detach()
}
/// A folder was looked at. Say so if a routine has to pause.
fn heard(dir: &Path, round: keeper::Round, cx: &mut App) {
    if !round.moved.is_empty() {
        return moved(&Moves::new(&round.moved, vec![]), cx);
    }
    let all = cx.global::<Routines>();
    let id = |path: &Path| {
        round
            .known
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, id)| *id)
    };
    let mut list = all.saved.list.clone();
    for r in &mut list {
        r.from_id = id(&r.from).or(r.from_id);
        r.to_id = id(&r.to).or(r.to_id)
    }
    if list != all.saved.list {
        let all = cx.global_mut::<Routines>();
        all.saved.list = list;
        all.save()
    }
    let all = cx.global::<Routines>();
    let mut trouble = all.trouble.clone();
    // Of the others only what is about a routine that is still on.
    let other = |id: &u64| {
        let mut list = all.saved.list.iter();
        list.any(|r| r.id == *id && r.from != dir && !r.off)
    };
    trouble.retain(|id, _| other(id));
    trouble.extend(round.trouble.iter().cloned());
    if trouble != all.trouble {
        cx.global_mut::<Routines>().trouble = trouble
    }
    // Without a window it is said once there is one.
    let Some(window) = keeper::speaker(cx) else {
        return;
    };
    let all = cx.global::<Routines>();
    if all.said == all.trouble {
        return;
    }
    let list = all
        .saved
        .list
        .iter()
        .filter_map(|r| Some((r, all.trouble.get(&r.id)?)));
    let fresh: Vec<_> = list
        .filter(|(r, t)| all.said.get(&r.id) != Some(t))
        .collect();
    let text = match fresh[..] {
        [] => None,
        [(r, why)] => Some(trf(
            "The routine for %1$@ is paused. %2$@",
            &[&r.pattern, &reason(why, r)],
        )),
        _ => Some(trf(
            "%d routines are paused. Settings say why.",
            &[&fresh.len()],
        )),
    };
    let all = cx.global_mut::<Routines>();
    all.said = all.trouble.clone();
    if let Some(text) = text {
        cx.spawn(async move |cx| {
            // A button to undo something is worth more than this, and may even
            // be what brings the folder back.
            while cx.update(|cx| window.read(cx).offers_undo(cx)) {
                cx.background_executor().timer(Duration::from_secs(1)).await
            }
            cx.update(|cx| {
                if !cx.global::<Routines>().trouble.is_empty() {
                    window.update(cx, |app, cx| {
                        app.say_quietly(text, "exclamationmark.triangle", None, cx)
                    })
                }
            })
        })
        .detach()
    }
}
fn reason(trouble: &Trouble, r: &Routine) -> String {
    let gone = |path: &Path| trf("The folder “%@” is not there.", &[&paths::shown(path)]);
    match trouble {
        Trouble::NoSource => gone(&r.from),
        Trouble::NoTarget => gone(&r.to),
        Trouble::NoDisk(disk) => trf("The disk “%@” is not connected.", &[disk]),
        Trouble::Same => tr("Both folders are the same."),
        Trouble::Closed => trf(
            "macOS does not let Found look into “%@”.",
            &[&paths::shown(&r.from)],
        ),
    }
}
/// What to say once a routine is done, and with which symbol.
fn told(errand: &Errand, out: &Outcome) -> Option<(String, &'static str)> {
    let left = out.errors.len();
    let folders: HashSet<_> = out.moved.iter().filter_map(|(_, to)| to.parent()).collect();
    let folder = folders.iter().next().map(|p| paths::shown(p));
    let mut text = match (&out.moved[..], folder) {
        ([], _) => {
            let (path, why) = out.errors.first()?;
            let text = if errand.0.len() == 1 {
                let name = name(path);
                trf("A routine left “%1$@” where it is. %2$@", &[&name, why])
            } else {
                trf("A routine left %1$@ in place. %2$@", &[&count(left), why])
            };
            return Some((text, "exclamationmark.triangle"));
        }
        ([(_, to)], Some(folder)) => trf("A routine moved “%1$@” to “%2$@”", &[&name(to), &folder]),
        (all, Some(folder)) if folders.len() == 1 => trf(
            "A routine moved %1$@ to “%2$@”",
            &[&count(all.len()), &folder],
        ),
        (all, _) => trf("Routines moved %@", &[&count(all.len())]),
    };
    if left > 0 {
        text = trf("%1$@, but not %2$@", &[&text, &count(left)])
    }
    Some((text, "wand.and.stars"))
}

/// The question in the corner, for the tests of the app without windows.
#[cfg(feature = "snapshots")]
pub fn offered(cx: &App) -> Option<String> {
    let offer = cx.global::<Routines>().offer.as_ref()?;
    Some(format!("offers {}", question(&offer.what)))
}
/// Routines with some past, for pictures of the page.
#[cfg(feature = "snapshots")]
pub fn pretend(cx: &mut App) {
    let all = cx.global_mut::<Routines>();
    all.saved = Saved::default();
    let place = |name: &str| home().join(name);
    let deed = |hours: u64, name: &str, to: &str| Deed {
        at: now() - hours * 3600,
        name: name.into(),
        path: place(to).join(name),
        error: None,
        undone: false,
    };
    all.add(
        "invoice-*.pdf".into(),
        place("Downloads"),
        place("Documents/Invoices"),
    );
    all.add("*.{png,jpg}".into(), place("Downloads"), place("Pictures"));
    all.add(
        "backup-*.zip".into(),
        place("Desktop"),
        "/Volumes/Archive/Backups".into(),
    );
    let invoices = "Documents/Invoices";
    all.saved.list[0].done = vec![
        deed(1, "invoice-0096.pdf", invoices),
        Deed {
            path: place(invoices).join("invoice-0095 copy.pdf"),
            ..deed(4, "invoice-0095.pdf", invoices)
        },
        Deed {
            undone: true,
            ..deed(28, "invoice-0094.pdf", invoices)
        },
        Deed {
            error: Some(platform::error(13)),
            ..deed(50, "invoice-0092.pdf", invoices)
        },
    ];
    all.saved.list[1].off = true;
    keeper::tend(cx)
}
impl Browser {
    /// Say something nobody waits for. It stays until it could be seen here for
    /// a while, as whoever saves a file from another app looks at that one.
    fn say_quietly(&mut self, text: String, symbol: &'static str, offer: Option<u64>, cx: &mut Cx) {
        platform::say(&text);
        self.news += 1;
        let news = self.news;
        self.message = Some((text, symbol));
        self.offer = offer;
        cx.spawn(async move |this, cx| {
            let mut left = 7;
            while left > 0 {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let front = this.update(cx, |app, _| (app.news == news).then_some(app.front));
                match front {
                    Ok(Some(true)) => left -= 1,
                    Ok(Some(false)) => {}
                    _ => return,
                }
            }
            this.update(cx, |app, cx| {
                if app.news == news {
                    (app.message, app.offer) = (None, None);
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
        cx.notify()
    }
    /// The end of what a routine began. Someone may be in the middle of
    /// something, so this selects nothing and opens nothing.
    pub fn routine_finished(
        &mut self,
        errand: &Errand,
        out: &Outcome,
        offer: Option<u64>,
        cx: &mut Cx,
    ) {
        self.settings = cx.global::<Settings>().clone();
        if self.offer.is_some() && !self.offers_undo(cx) {
            (self.message, self.offer) = (None, None)
        }
        if let Some((text, symbol)) = told(errand, out) {
            self.say_quietly(text, symbol, offer, cx)
        }
        for i in 0..self.panes.len() {
            self.load(i, cx)
        }
        cx.notify()
    }
    /// An offer, beside the other things the corner has to say.
    pub fn routine_card(&self, cx: &mut Cx) -> Option<AnyElement> {
        let offer = cx.global::<Routines>().offer.as_ref()?;
        if self.page.is_some() || offer.window != cx.weak_entity() {
            return None;
        }
        Some(page::card(question(&offer.what), cx))
    }
    /// Commands of the offer and of the page.
    pub fn routine_command(&mut self, cmd: &str, w: &mut Window, cx: &mut Cx) -> bool {
        match cmd {
            "Create Routine" => {
                let all = cx.global_mut::<Routines>();
                if let Some(what) = all.settle() {
                    let to = paths::shown(&what.to);
                    let text = trf("From now on %1$@ goes to “%2$@”", &[&what.pattern, &to]);
                    all.add(what.pattern, what.from, what.to);
                    all.save();
                    keeper::tend(cx);
                    self.say_quietly(text, "checkmark.circle", None, cx)
                }
            }
            "Not Now" => cx.global_mut::<Routines>().refuse(false),
            "Never for This" => cx.global_mut::<Routines>().refuse(true),
            "Routines" => cx.defer(|cx| Browser::open_settings("Routines", cx)),
            _ => return self.page == Some("Routines") && self.routine_page_command(cmd, w, cx),
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests;
