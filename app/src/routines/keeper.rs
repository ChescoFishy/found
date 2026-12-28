//! Watches the folders that have routines, and no others. One for each folder
//! and none for each window, so nothing is ever moved twice.
use super::{
    Errand, Routines,
    arrivals::{self, Desk, Ready, Rule},
};
use crate::{
    Browser, jobs,
    load::Moves,
    operations::Pairs,
    platform::{Cancellation, identity, watch::Watch},
};
use gpui::{App, AsyncApp, BorrowAppContext, Entity, Task};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    future::{Future, poll_fn},
    path::{Path, PathBuf},
    pin::pin,
    rc::Rc,
    sync::Arc,
    task::Poll,
    time::{Duration, Instant},
};

/// Why a routine does nothing for now. It goes on by itself once this is over.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    NoSource,
    NoTarget,
    NoDisk(String),
    Same,
    Closed,
}
/// A folder that is back says so where it was missed, but not every disk does.
const AGAIN: Duration = Duration::from_secs(30);
/// Nothing tells when another app takes the folder where files should go.
const NOW_AND_THEN: Duration = Duration::from_secs(5 * 60);

pub struct Keeper {
    place: Rc<RefCell<PathBuf>>,
    wake: async_channel::Sender<()>,
    has_held: Rc<Cell<bool>>,
    _task: Task<()>,
}
impl Keeper {
    pub fn moved(&self, moves: &Moves) -> bool {
        let to = moves.place(&self.place.borrow());
        if let Some(to) = to {
            *self.place.borrow_mut() = to;
            true
        } else {
            false
        }
    }
    pub fn wake(&self) {
        let _ = self.wake.try_send(());
    }
}
/// Begin with folders that have a routine now, end with those that have none.
/// Wakes only retained keepers whose folder matches `wake`.
pub fn tend_where(wake: impl Fn(&Path) -> bool, cx: &mut App) {
    let wanted = cx.global::<Routines>().sources();
    cx.update_global(|all: &mut Routines, cx| {
        let on: HashSet<_> = all.list().iter().filter(|r| !r.off).map(|r| r.id).collect();
        all.trouble.retain(|id, _| on.contains(id));
        all.said.retain(|id, _| on.contains(id));
        let mut kept = HashSet::new();
        all.keepers.retain(|k| {
            let dir = k.place.borrow().clone();
            let keep = wanted.contains(&dir) && kept.insert(dir.clone());
            if keep && wake(&dir) {
                k.wake();
            }
            keep
        });
        for dir in wanted {
            if kept.contains(&dir) {
                continue;
            }
            let place = Rc::new(RefCell::new(dir));
            let (wake, woken) = async_channel::bounded(1);
            let has_held = Rc::new(Cell::new(false));
            let task = cx.spawn({
                let place = place.clone();
                let has_held = has_held.clone();
                async move |cx| keep(place, woken, has_held, cx).await
            });
            all.keepers.push(Keeper {
                place,
                wake,
                has_held,
                _task: task,
            })
        }
    })
}
/// Begin with folders that have a routine now, end with those that have none,
/// without waking unrelated existing keepers.
pub fn tend(cx: &mut App) {
    tend_where(|_| false, cx)
}
/// Wake keepers that held ready files (or unannounced trouble) while no
/// browser window was open.
pub fn wake_for_window(cx: &App) {
    let all = cx.global::<Routines>();
    let unannounced = !all.trouble.is_empty() && all.said != all.trouble;
    for k in &all.keepers {
        if k.has_held.get() {
            k.wake();
        } else if unannounced {
            let dir = k.place.borrow();
            let has_trouble = all
                .list()
                .iter()
                .any(|r| !r.off && r.from == *dir && all.trouble.contains_key(&r.id));
            if has_trouble {
                k.wake();
            }
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
struct WatchSpec {
    root: PathBuf,
    others: HashSet<PathBuf>,
}
struct LiveWatch {
    spec: WatchSpec,
    news: async_channel::Receiver<Option<PathBuf>>,
    _stop: Cancellation,
}
/// What one look at a folder found out.
#[derive(Default)]
pub(super) struct Round {
    pub desk: Option<Desk>,
    pub ready: Vec<Ready>,
    pub trouble: Vec<(u64, Trouble)>,
    /// Folders that another app renamed or moved.
    pub moved: Pairs,
    pub known: Vec<(PathBuf, identity::Identity)>,
    watch: Option<(Watch, Cancellation, WatchSpec)>,
    /// True when the caller's live watch still covers the exact same folders
    /// and source identity and can be kept without re-arming.
    keep_watch: bool,
}
impl Round {
    /// Of the files that are ready, those that can go and those that wait for
    /// a routine that is paused.
    pub fn sort(&mut self) -> (Vec<Ready>, Vec<Ready>) {
        let paused = |r: &Ready| self.trouble.iter().any(|(id, _)| *id == r.routine);
        std::mem::take(&mut self.ready)
            .into_iter()
            .partition(|r| !paused(r))
    }
}
/// A folder as it is now, wherever it went.
fn find(
    path: &Path,
    known: Option<identity::Identity>,
) -> Result<identity::Identity, Option<PathBuf>> {
    identity::of(path).ok_or_else(|| identity::place(known?, path))
}
fn missing(path: &Path, else_: Trouble) -> Trouble {
    let mut above = path.ancestors();
    match above.find(|p| p.parent() == Some(Path::new("/Volumes"))) {
        Some(disk) if !disk.exists() => Trouble::NoDisk(crate::name(disk)),
        _ => else_,
    }
}
/// Look at the folders of some routines, which all have the same source, and
/// then for files. Never makes a folder. Runs in the background.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn look(
    dir: &Path,
    before: Option<identity::Identity>,
    rules: &[Rule],
    desk: Option<Desk>,
    now: Instant,
) -> Round {
    look_with(dir, before, rules, desk, now, None)
}
fn look_with(
    dir: &Path,
    before: Option<identity::Identity>,
    rules: &[Rule],
    desk: Option<Desk>,
    now: Instant,
    reuse: Option<WatchSpec>,
) -> Round {
    let mut round = Round::default();
    let all = |t: Trouble| rules.iter().map(|r| (r.id, t.clone())).collect();
    let around = |path: &Path| {
        path.ancestors()
            .skip(1)
            .find(|p| p.is_dir())
            .map(Path::to_owned)
    };
    let source = match find(dir, before) {
        Ok(now) => now,
        Err(Some(to)) => {
            round.moved.push((dir.to_owned(), to));
            return round;
        }
        Err(None) => {
            round.trouble = all(missing(dir, Trouble::NoSource));
            if let Some(p) = around(dir) {
                if reuse
                    .as_ref()
                    .is_some_and(|w| w.root == p && w.others.is_empty())
                {
                    round.keep_watch = true;
                } else {
                    round.watch = Watch::new(&p, []).ok().map(|(w, s)| {
                        (
                            w,
                            s,
                            WatchSpec {
                                root: p,
                                others: HashSet::new(),
                            },
                        )
                    });
                }
            }
            return round;
        }
    };
    round.known.push((dir.to_owned(), source));
    let mut lost = HashSet::new();
    for rule in rules {
        match find(&rule.to, rule.known) {
            Ok(to) if to == source => round.trouble.push((rule.id, Trouble::Same)),
            Ok(to) => round.known.push((rule.to.clone(), to)),
            Err(Some(to)) => round.moved.push((rule.to.clone(), to)),
            Err(None) => {
                round
                    .trouble
                    .push((rule.id, missing(&rule.to, Trouble::NoTarget)));
                lost.extend(around(&rule.to))
            }
        }
    }
    if !round.moved.is_empty() {
        round.desk = desk;
        return round;
    }
    // Another folder in its place has files of its own, which stay.
    let same = before.is_none_or(|b| b == source);
    // Reuse the live watch when nothing about what we watch changed; otherwise
    // arm a new watch before looking so nothing falls in between.
    if same
        && reuse
            .as_ref()
            .is_some_and(|w| w.root == dir && w.others == lost)
    {
        round.keep_watch = true;
    } else {
        round.watch = Watch::new(dir, lost.iter().cloned()).ok().map(|(w, s)| {
            (
                w,
                s,
                WatchSpec {
                    root: dir.to_owned(),
                    others: lost,
                },
            )
        });
    }
    let looked = match desk.filter(|_| same) {
        None => Desk::begin(dir).map(|desk| (desk, vec![])),
        Some(mut desk) => desk.look(dir, rules, now).map(|ready| (desk, ready)),
    };
    match looked {
        Ok((desk, ready)) => (round.desk, round.ready) = (Some(desk), ready),
        Err(_) => round.trouble = all(Trouble::Closed),
    }
    round
}
async fn keep(
    place: Rc<RefCell<PathBuf>>,
    woken: async_channel::Receiver<()>,
    has_held: Rc<Cell<bool>>,
    cx: &mut AsyncApp,
) {
    let mut desk = None;
    // Complete, but what is to be done with them has to wait.
    let mut held: Vec<Ready> = vec![];
    // Kept live across timer-only wakeups so we don't respawn kqueue + OS thread.
    let mut live: Option<LiveWatch> = None;
    loop {
        if live
            .as_ref()
            .is_some_and(|l| !l.news.is_empty() || l.news.is_closed())
        {
            live = None;
        }
        let dir = place.borrow().clone();
        let (before, rules) = cx.update(|cx| cx.global::<Routines>().rules(&dir));
        let now = cx.background_executor().now();
        let here = dir.clone();
        let reuse = live.as_ref().map(|l| l.spec.clone());
        let mut round = cx
            .background_executor()
            .spawn(async move {
                held.retain(|r| {
                    let now = found_core::sys::Identity::read(&r.path);
                    rules.iter().any(|rule| rule.id == r.routine)
                        && now.is_ok_and(|now| r.id.same_document(&now))
                });
                let mut round = look_with(&dir, before, &rules, desk, now, reuse);
                held.append(&mut round.ready);
                round.ready = held;
                round
            })
            .await;
        desk = round.desk.take();
        let (mut go, wait) = round.sort();
        // Someone may have turned one off while its folder was looked at.
        cx.update(|cx| cx.global::<Routines>().keep_wanted(&mut go));
        held = wait;
        if !round.keep_watch {
            live = round.watch.take().map(|(watch, stop, spec)| LiveWatch {
                spec,
                news: watch.wait(),
                _stop: stop,
            });
        }
        let went = !round.moved.is_empty();
        let paused = !round.trouble.is_empty();
        cx.update(|cx| super::heard(&here, round, cx));
        if went {
            held.extend(go);
            has_held.set(!held.is_empty());
            // A moment, in case it goes on moving.
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            continue;
        }
        let pause = desk.as_ref().and_then(|d: &Desk| d.pause(now));
        let mut pause = pause.unwrap_or(NOW_AND_THEN);
        if paused || live.is_none() {
            pause = pause.min(AGAIN)
        }
        if !go.is_empty() {
            let window = cx.update(|cx| speaker(cx));
            match window {
                Some(window) => cx.update(|cx| set_off(&go, window, cx)),
                None => held.extend(go),
            }
        }
        has_held.set(!held.is_empty());
        let news = async {
            match &live {
                Some(l) => drop(l.news.recv().await),
                None => std::future::pending().await,
            }
        };
        let timer = cx.background_executor().timer(pause);
        let wake = first(news, timer, async { _ = woken.recv().await }).await;
        if matches!(wake, Wake::News) {
            live = None;
        }
    }
}
enum Wake {
    News,
    Timer,
    Woken,
}
/// Wait for whichever comes first.
async fn first(
    a: impl Future<Output = ()>,
    b: impl Future<Output = ()>,
    c: impl Future<Output = ()>,
) -> Wake {
    let (mut a, mut b, mut c) = (pin!(a), pin!(b), pin!(c));
    poll_fn(|cx| {
        if a.as_mut().poll(cx).is_ready() {
            Poll::Ready(Wake::News)
        } else if b.as_mut().poll(cx).is_ready() {
            Poll::Ready(Wake::Timer)
        } else if c.as_mut().poll(cx).is_ready() {
            Poll::Ready(Wake::Woken)
        } else {
            Poll::Pending
        }
    })
    .await
}
pub(super) enum Either<L, R> {
    Left(L),
    Right(R),
}
/// Wait for whichever of two futures resolves first.
pub(super) async fn either<L, R>(
    a: impl Future<Output = L>,
    b: impl Future<Output = R>,
) -> Either<L, R> {
    let (mut a, mut b) = (pin!(a), pin!(b));
    poll_fn(|cx| {
        if let Poll::Ready(l) = a.as_mut().poll(cx) {
            Poll::Ready(Either::Left(l))
        } else if let Poll::Ready(r) = b.as_mut().poll(cx) {
            Poll::Ready(Either::Right(r))
        } else {
            Poll::Pending
        }
    })
    .await
}
/// The window that says what happens: the one in front, or else the last one.
pub fn speaker(cx: &App) -> Option<Entity<Browser>> {
    let all = cx.global::<jobs::Jobs>().windows.iter();
    let mut all: Vec<_> = all
        .filter_map(|w| w.upgrade())
        .filter(|w| w.read(cx).page.is_none())
        .collect();
    let front = all.iter().position(|w| w.read(cx).front);
    match front {
        Some(i) => Some(all.swap_remove(i)),
        None => all.pop(),
    }
}
/// Move what is ready, with the same work as if it was moved by hand.
pub fn set_off(ready: &[Ready], window: Entity<Browser>, cx: &mut App) {
    let all = cx.global::<Routines>();
    let to = |id| all.list().iter().find(|r| r.id == id).map(|r| r.to.clone());
    let Some(work) = arrivals::errand(ready, to) else {
        return;
    };
    let errand = Errand::new(ready);
    window.update(cx, |app, cx| {
        let then = jobs::Then {
            routine: Some(Arc::new(errand)),
            ..Default::default()
        };
        app.perform(work, then, cx)
    })
}
