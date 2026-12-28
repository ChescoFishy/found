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
    cell::RefCell,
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
/// When there is no window to move files with, and to say so.
const NO_WINDOW: Duration = Duration::from_secs(2);

pub struct Keeper {
    place: Rc<RefCell<PathBuf>>,
    wake: async_channel::Sender<()>,
    _task: Task<()>,
}
impl Keeper {
    pub fn moved(&self, moves: &Moves) {
        let to = moves.place(&self.place.borrow());
        if let Some(to) = to {
            *self.place.borrow_mut() = to
        }
    }
    pub fn wake(&self) {
        let _ = self.wake.try_send(());
    }
}
/// Begin with folders that have a routine now, end with those that have none.
pub fn tend(cx: &mut App) {
    let wanted = cx.global::<Routines>().sources();
    cx.update_global(|all: &mut Routines, cx| {
        let on: HashSet<_> = all.list().iter().filter(|r| !r.off).map(|r| r.id).collect();
        all.trouble.retain(|id, _| on.contains(id));
        all.said.retain(|id, _| on.contains(id));
        let mut kept = HashSet::new();
        all.keepers.retain(|k| {
            k.wake();
            let dir = k.place.borrow().clone();
            wanted.contains(&dir) && kept.insert(dir)
        });
        for dir in wanted {
            if all.keepers.iter().any(|k| *k.place.borrow() == dir) {
                continue;
            }
            let place = Rc::new(RefCell::new(dir));
            let (wake, woken) = async_channel::bounded(1);
            let task = cx.spawn({
                let place = place.clone();
                async move |cx| keep(place, woken, cx).await
            });
            all.keepers.push(Keeper {
                place,
                wake,
                _task: task,
            })
        }
    })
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
    watch: Option<(Watch, Cancellation)>,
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
pub(super) fn look(
    dir: &Path,
    before: Option<identity::Identity>,
    rules: &[Rule],
    desk: Option<Desk>,
    now: Instant,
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
            round.watch = around(dir).and_then(|p| Watch::new(&p, []).ok());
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
    // Before looking, so nothing falls in between.
    round.watch = Watch::new(dir, lost).ok();
    // Another folder in its place has files of its own, which stay.
    let same = before.is_none_or(|b| b == source);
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
async fn keep(place: Rc<RefCell<PathBuf>>, woken: async_channel::Receiver<()>, cx: &mut AsyncApp) {
    let mut desk = None;
    // Complete, but what is to be done with them has to wait.
    let mut held: Vec<Ready> = vec![];
    loop {
        let dir = place.borrow().clone();
        let (before, rules) = cx.update(|cx| cx.global::<Routines>().rules(&dir));
        let now = cx.background_executor().now();
        let here = dir.clone();
        let mut round = cx
            .background_executor()
            .spawn(async move {
                held.retain(|r| {
                    let now = found_core::sys::Identity::read(&r.path);
                    rules.iter().any(|rule| rule.id == r.routine)
                        && now.is_ok_and(|now| r.id.same_document(&now))
                });
                let mut round = look(&dir, before, &rules, desk, now);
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
        let watch = round.watch.take();
        let went = !round.moved.is_empty();
        let paused = !round.trouble.is_empty();
        cx.update(|cx| super::heard(&here, round, cx));
        if went {
            held.extend(go);
            // A moment, in case it goes on moving.
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            continue;
        }
        let pause = desk.as_ref().and_then(|d: &Desk| d.pause(now));
        let mut pause = pause.unwrap_or(NOW_AND_THEN);
        if paused || watch.is_none() {
            pause = pause.min(AGAIN)
        }
        if !go.is_empty() {
            let window = cx.update(|cx| speaker(cx));
            match window {
                Some(window) => cx.update(|cx| set_off(&go, window, cx)),
                None => {
                    held.extend(go);
                    pause = NO_WINDOW
                }
            }
        }
        // Kept until something happens; letting go of it ends the watching.
        let (news, _stop) = match watch {
            Some((watch, stop)) => (Some(watch.wait()), Some(stop)),
            None => (None, None),
        };
        let news = async {
            match news {
                Some(news) => drop(news.recv().await),
                None => std::future::pending().await,
            }
        };
        let timer = cx.background_executor().timer(pause);
        first(news, timer, async { _ = woken.recv().await }).await
    }
}
/// Wait for whichever comes first.
async fn first(
    a: impl Future<Output = ()>,
    b: impl Future<Output = ()>,
    c: impl Future<Output = ()>,
) {
    let (mut a, mut b, mut c) = (pin!(a), pin!(b), pin!(c));
    poll_fn(|cx| {
        let done = a.as_mut().poll(cx).is_ready()
            || b.as_mut().poll(cx).is_ready()
            || c.as_mut().poll(cx).is_ready();
        if done { Poll::Ready(()) } else { Poll::Pending }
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
