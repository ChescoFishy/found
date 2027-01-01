//! Running work, and taking it back. Shared by all windows: undo follows the
//! order things happened in, wherever that was, and outlives a closed window.
use super::*;
use found_core::{
    job::State,
    ops::{Action, Conflict},
};
use load::Moves;
use locale::{count, trf};
use operations::{Outcome, Question, Work};
use std::{sync::atomic::Ordering::Relaxed, time::Duration};
use view::{col, row};

#[derive(Clone, Copy, PartialEq)]
pub enum Step {
    New,
    Undo,
    Redo,
}
struct Running {
    id: u64,
    window: WindowId,
    title: String,
    step: Step,
    since: Instant,
    state: Option<Arc<State>>,
    done: bool,
}
#[derive(Default)]
pub struct Jobs {
    /// With what each is called: what takes a copy back is a move to the Trash.
    undo: Vec<(Work, String)>,
    redo: Vec<(Work, String)>,
    running: Vec<Running>,
    /// Undo pressed again while the last one is still at work.
    waiting: std::collections::VecDeque<bool>,
    next: u64,
    pub windows: Vec<WeakEntity<Browser>>,
    /// Goes up whenever undo would take back something else than before.
    turn: u64,
}
impl Global for Jobs {}
impl Jobs {
    /// Work in any window can move what this one shows.
    pub fn tell(&mut self, window: WeakEntity<Browser>) {
        self.windows.retain(|w| w.upgrade().is_some());
        self.windows.push(window)
    }
    /// Editing the sidebar or the toolbar must never undo a file operation.
    pub fn layout_edit(&self, name: &str, redo: bool) -> bool {
        let stack = if redo { &self.redo } else { &self.undo };
        self.running.iter().all(|j| j.done || j.step == Step::New)
            && matches!(stack.last(), Some((Work::Layout(kept), _)) if kept.name() == name)
    }
    /// Two jobs that never end, for pictures of the card.
    #[cfg(feature = "snapshots")]
    pub fn pretend(&mut self, window: WindowId, done: bool) {
        let gb = |n: f64| (n * 1e9) as u64;
        let work = |title: &str, n, part: f64, total: f64, file: &str| {
            let state = State::default();
            state.bytes_done.store(gb(part), Relaxed);
            state.bytes_total.store(gb(total), Relaxed);
            *state.current.lock().unwrap() = file.into();
            (trf(title, &[&count(n)]), state)
        };
        let all = [
            work("Copying %@", 1284, 3.1, 8.4, "/a/IMG_2041.HEIC"),
            work(
                "Moving %@",
                1,
                0.2,
                5.8,
                "/a/a very long name of a recording.mov",
            ),
        ];
        for (id, (title, state)) in (1000..).zip(all) {
            let since = Instant::now() - Duration::from_secs(20);
            self.running.push(Running {
                id,
                window,
                title,
                step: Step::New,
                since,
                state: Some(Arc::new(state)),
                done: done && id == 1000,
            })
        }
    }
    /// Nothing is running or waits to be undone, however short it is.
    #[cfg(feature = "snapshots")]
    pub fn is_idle(&self) -> bool {
        self.running.is_empty() && self.waiting.is_empty()
    }
    /// How much was begun so far, to tell whether something began.
    #[cfg(feature = "snapshots")]
    pub fn begun(&self) -> u64 {
        self.next
    }
    /// What a window does that takes a while: what it is, how far along, and
    /// what stops it, as far as that is known.
    pub fn of_window(&self, window: WindowId) -> Option<(String, Option<f32>, Option<Arc<State>>)> {
        let job = self.running.iter().find(|j| j.window == window && !j.done)?;
        let part = job.state.as_ref().and_then(|s| {
            let of = |n: &std::sync::atomic::AtomicU64| n.load(Relaxed) as f32;
            let (done, all) = match of(&s.bytes_total) {
                0. => (of(&s.items_done), of(&s.items_total)),
                all => (of(&s.bytes_done), all),
            };
            (all > 0.).then(|| (done / all).min(1.))
        });
        Some((job.title.clone(), part, job.state.clone()))
    }
    /// Something is still being done to files.
    pub fn is_busy(&self) -> bool {
        self.running.iter().any(|j| !j.done)
    }
    pub fn can(&self, redo: bool) -> bool {
        self.running.iter().any(|j| !j.done && j.step != Step::New)
            || !if redo { &self.redo } else { &self.undo }.is_empty()
    }
    /// Whether undo still takes back what it did when this was handed out.
    fn is_offered(&self, turn: u64) -> bool {
        self.turn == turn && self.can(false) && self.running.iter().all(|j| j.step == Step::New)
    }
    fn remember(&mut self, work: Work, name: String, step: Step) {
        self.turn += 1;
        let work = (work, name);
        match step {
            Step::Undo => self.redo.push(work),
            Step::Redo => self.undo.push(work),
            Step::New => {
                self.redo.clear();
                self.undo.push(work)
            }
        }
        // Each holds every path it touched; nobody goes back further than this.
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
    }
    /// Something moved. Layouts to go back to have to know where it is now.
    pub fn follow(&mut self, moves: &Moves) {
        for (work, _) in self.undo.iter_mut().chain(&mut self.redo) {
            match work {
                Work::Layout(kept) => kept.moved(moves),
                Work::Views(views) => views.moved(moves),
                _ => {}
            }
        }
    }
}

/// What to do in the window once the work is done.
#[derive(Clone, Default)]
pub struct Then {
    /// Forget what was cut, if nothing else was copied since.
    pub cut: Option<isize>,
    pub rename: bool,
    /// Take away from the shelf what is no longer there.
    pub shelf: bool,
    /// Where files went, to say so if it is not the folder on show.
    pub place: Option<PathBuf>,
    /// It is what a routine does, so nobody waits for it.
    pub routine: Option<Arc<routines::Errand>>,
}

impl Browser {
    /// Remember something undoable that is already done.
    pub fn remember(&mut self, work: Work, cx: &mut Cx) {
        let name = work.name();
        cx.global_mut::<Jobs>().remember(work, name, Step::New)
    }
    pub fn undo(&mut self, redo: bool, cx: &mut Cx) {
        let jobs = cx.global_mut::<Jobs>();
        if jobs.running.iter().any(|j| !j.done && j.step != Step::New) {
            jobs.waiting.push_back(redo);
            return;
        }
        let from = if redo { &mut jobs.redo } else { &mut jobs.undo };
        let Some((work, name)) = from.pop() else {
            return;
        };
        jobs.turn += 1;
        let step = if redo { Step::Redo } else { Step::Undo };
        self.start(work, name.clone(), step, Then::default(), cx);
        self.announce(
            trf(if redo { "Redone: %@" } else { "Undone: %@" }, &[&name]),
            if redo {
                "arrow.uturn.forward"
            } else {
                "arrow.uturn.backward"
            },
            cx,
        )
    }
    pub fn perform(&mut self, work: Work, then: Then, cx: &mut Cx) {
        let name = work.name();
        self.start(work, name, Step::New, then, cx)
    }
    /// Say what just happened, for a moment, where the count usually is.
    pub fn announce(&mut self, text: String, symbol: &'static str, cx: &mut Cx) {
        self.tell(text, symbol, None, cx)
    }
    /// The same with a button to take it back, if `offer` is what undo is at.
    fn tell(&mut self, text: String, symbol: &'static str, offer: Option<u64>, cx: &mut Cx) {
        platform::say(&text);
        self.news += 1;
        let news = self.news;
        self.message = Some((text, symbol));
        self.offer = offer;
        if self.page == Some(menubar_panel::PAGE) {
            self.bar_fit(cx);
        }
        // Long enough to see that it was the wrong file, and to get there.
        let ms = if offer.is_some() { 7000 } else { 2400 };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(ms))
                .await;
            this.update(cx, |app, cx| {
                if app.news == news {
                    app.message = None;
                    app.offer = None;
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
        cx.notify()
    }
    /// Whether the message on show can be taken back with its button. Never
    /// true once undo would work on something else.
    pub fn offers_undo(&self, cx: &App) -> bool {
        let jobs = cx.global::<Jobs>();
        self.message.is_some() && self.offer.is_some_and(|turn| jobs.is_offered(turn))
    }
    pub fn take_offer(&mut self, cx: &mut Cx) {
        if self.offers_undo(cx) {
            self.undo(false, cx)
        }
    }
    fn start(&mut self, work: Work, name: String, step: Step, then: Then, cx: &mut Cx) {
        let work = match work {
            Work::Layout(kept) => {
                let now = kept.restore(&mut self.settings.layout);
                cx.global_mut::<Jobs>()
                    .remember(Work::Layout(Box::new(now)), name, step);
                self.save(cx);
                return self.scan_places(cx);
            }
            Work::Views(views) => {
                let now = self.settings.swap(*views);
                cx.global_mut::<Jobs>()
                    .remember(Work::Views(Box::new(now)), name, step);
                return self.save(cx);
            }
            work => work,
        };
        self.vanish.show_all();
        let leaving = work.deleted();
        let spots = leaving.map_or_default(|(paths, _)| self.vanish.seen(paths));
        let placed = || work.places().then_some(platform::sound::Sound::Placed);
        let sound = leaving.map(|(_, sound)| sound).or_else(placed);
        let sound = sound.filter(|_| then.routine.is_none());
        if sound.is_some() {
            platform::sound::prepare()
        }
        let jobs = cx.global_mut::<Jobs>();
        jobs.next += 1;
        let id = jobs.next;
        jobs.running.push(Running {
            id,
            window: self.window_id,
            title: work.title(),
            step,
            since: Instant::now(),
            state: None,
            done: false,
        });
        let (tx, progress) = async_channel::bounded(1);
        // Waiting for a job of the engine must not hold up gpui's own threads.
        let (answer, result) = async_channel::bounded(1);
        let doing = work.clone();
        let stay = routines::stay(&work, step, then.routine.as_ref(), cx);
        std::thread::spawn(move || {
            let _ = answer.try_send(objc2::rc::autoreleasepool(|_| {
                routines::staying(doing, stay, |work| {
                    operations::execute(work, step == Step::Undo, &tx)
                })
            }));
        });
        let window = self.window_id;
        cx.spawn(async move |this, cx| {
            // Short work shows no card at all.
            let card = cx.spawn({
                let this = this.clone();
                async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(600))
                        .await;
                    this.update(cx, |_, cx| cx.notify()).ok();
                }
            });
            while let Ok(state) = progress.recv().await {
                cx.update(|cx| {
                    if let Some(job) = running(id, cx) {
                        job.state = Some(state)
                    }
                });
                this.update(cx, |_, cx| cx.notify()).ok();
            }
            let Ok(mut out) = result.recv().await else {
                // The thread died. It said why on its way out.
                cx.update(|cx| forget(id, cx));
                this.update(cx, |_, cx| cx.notify()).ok();
                return;
            };
            drop(card);
            let mut spots = spots;
            if !spots.is_empty() {
                let gone: HashSet<_> = out.gone.iter().collect();
                spots.retain(|path, _| gone.contains(path))
            }
            let done = if work.places() { &out.made } else { &out.gone };
            if let Some(sound) = sound.filter(|_| !done.is_empty() && !out.cancelled) {
                platform::sound::play(sound)
            }
            let moves = Moves::new(&out.moved, std::mem::take(&mut out.gone));
            let mut offer = None;
            let shown = cx.update(|cx| {
                let shown = running(id, cx).is_some_and(|j| j.since.elapsed().as_millis() > 600);
                let jobs = cx.global_mut::<Jobs>();
                if let Some(inverse) = out.inverse.take() {
                    let whole = takes_back(&inverse, &work, &out);
                    jobs.remember(inverse, name, step);
                    offer = whole.then_some(jobs.turn)
                } else if step == Step::New && out.ask.is_none() && out.errors.is_empty() {
                    // What was deleted or replaced could be what redo works on.
                    jobs.redo.clear()
                }
                if !out.moved.is_empty() {
                    jobs.follow(&moves);
                    cx.global_mut::<run::Runs>().follow(&moves);
                    let settings = cx.global_mut::<Settings>();
                    settings.moved(&moves);
                    settings.store();
                }
                routines::done(&work, step, then.routine.as_ref(), &out, &moves, &this, cx);
                let ticks = shown && out.errors.is_empty() && !out.cancelled && out.ask.is_none();
                if let Some(job) = running(id, cx) {
                    job.done = ticks
                }
                if !ticks {
                    forget(id, cx)
                }
                ticks
            });
            cx.update(|cx| {
                for w in cx.global::<Jobs>().windows.clone() {
                    if w != this {
                        w.update(cx, |app, cx| {
                            app.changed_elsewhere(&moves, cx);
                            // The folder is only read again once macOS says so.
                            app.show_placed(&work, &out, Duration::from_millis(1500), cx)
                        })
                        .ok();
                    }
                }
            });
            let next = match this.update(cx, |app, cx| {
                if app.page == Some(menubar_panel::PAGE) {
                    app.bar_follow_moves(&moves);
                } else {
                    app.follow_moves(&moves, cx);
                }
                if !spots.is_empty() {
                    if shown {
                        // Whoever waited for it may be elsewhere by now.
                        let now = app.vanish.seen(spots.keys());
                        spots.retain(|path, _| now.contains_key(path))
                    }
                    let to_bin = sound == Some(platform::sound::Sound::Trash);
                    let flies = app.deleted_fly();
                    app.vanish.leave(spots, to_bin, flies, Duration::from_millis(400))
                }
                app.show_placed(&work, &out, Duration::from_millis(400), cx);
                app.finished(&work, step, then, out, offer, cx);
                let jobs = cx.global_mut::<Jobs>();
                if step == Step::New {
                    None
                } else {
                    jobs.waiting.pop_front()
                }
            }) {
                Ok(next) => next,
                Err(_) => {
                    cx.update(|cx| cx.global_mut::<Jobs>().waiting.clear());
                    None
                }
            };
            if shown {
                // A tick for a moment: finishing looks different from giving up.
                cx.background_executor()
                    .timer(Duration::from_millis(800))
                    .await;
                cx.update(|cx| {
                    forget(id, cx);
                    for w in cx.windows() {
                        if w.window_id() == window {
                            w.update(cx, |_, w, _| w.refresh()).ok();
                        }
                    }
                });
            }
            if let Some(redo) = next {
                this.update(cx, |app, cx| app.undo(redo, cx)).ok();
            }
        })
        .detach();
        cx.notify();
    }
    fn finished(
        &mut self,
        work: &Work,
        step: Step,
        then: Then,
        out: Outcome,
        offer: Option<u64>,
        cx: &mut Cx,
    ) {
        if let Some(ask) = out.ask {
            return self.ask(ask, then, cx);
        }
        if let Some(errand) = &then.routine {
            return self.routine_finished(errand, &out, offer, cx);
        }
        if self.offer.is_some() && !self.offers_undo(cx) {
            // It was about something before this.
            (self.message, self.offer) = (None, None)
        }
        self.settings = cx.global::<Settings>().clone();
        if !out.moved.is_empty() {
            self.save(cx)
        }
        if let Some(stamp) = then.cut
            && !out.made.is_empty()
        {
            platform::finish_cut(stamp);
            self.check_clip(cx)
        }
        if then.shelf {
            session::prune_shelf(cx)
        }
        self.tags.clear();
        let made = out.made.len();
        let gone = work.len().saturating_sub(out.errors.len());
        if out.cancelled {
            // Giving up is not going back, so say how far it got.
            let text = if made > 0 {
                trf("Stopped after %@", &[&count(made)])
            } else {
                tr("Stopped")
            };
            self.tell(text, "stop.circle", offer, cx)
        } else if step == Step::New && made > 0 {
            let n = count(made);
            let here = then.place.as_ref().is_none_or(|p| {
                if self.page == Some(menubar_panel::PAGE) {
                    self.bar.tree.at.as_deref() == Some(p.as_path())
                } else {
                    self.pane().path() == p || self.target(self.active) == *p
                }
            });
            let (text, symbol) = match work {
                work if work.duplicates() => (trf("Duplicated %@", &[&n]), "plus.square.on.square"),
                Work::Transfer(action, ..) | Work::Replace(action, ..) => {
                    let moved = *action == Action::Move;
                    let text = match then.place.as_deref().filter(|_| !here) {
                        None if moved => trf("Moved %@ here", &[&n]),
                        None => trf("Copied %@ here", &[&n]),
                        Some(p) if moved => trf("Moved %1$@ to “%2$@”", &[&n, &paths::shown(p)]),
                        Some(p) => trf("Copied %1$@ to “%2$@”", &[&n, &paths::shown(p)]),
                    };
                    (text, "checkmark.circle")
                }
                Work::Compress(_) => (tr("Compressed"), "archivebox"),
                Work::Extract(..) => {
                    let text = match then.place.as_deref().filter(|_| !here) {
                        None => trf("Extracted %@ here", &[&n]),
                        Some(p) => trf("Extracted %1$@ to “%2$@”", &[&n, &paths::shown(p)]),
                    };
                    (text, "archivebox")
                }
                Work::Rename(items) if items.len() > 1 => {
                    (trf("Renamed %@", &[&n]), "character.cursor.ibeam")
                }
                _ => (String::new(), ""),
            };
            if !text.is_empty() {
                self.tell(text, symbol, offer, cx)
            }
        } else if step == Step::New && gone > 0 {
            match work {
                Work::Trash(_) => {
                    let text = trf("Moved %@ to the Trash", &[&count(gone)]);
                    self.tell(text, "trash", offer, cx)
                }
                Work::Delete(..) => {
                    let text = trf("Deleted %@", &[&count(gone)]);
                    self.announce(text, "checkmark.circle", cx)
                }
                _ => {}
            }
        }
        // The panel of the menu bar has files, but none in a pane.
        if self.page == Some(menubar_panel::PAGE) {
            self.bar_reload(cx);
        }
        let shown = if self.page.is_some() { 0 } else { self.panes.len() };
        for i in 0..shown {
            let p = &mut self.panes[i];
            // An open folder inside this one counts as shown too.
            let here: HashSet<_> = out
                .made
                .iter()
                .filter(|path| {
                    path.parent()
                        .is_some_and(|dir| dir == p.path() || p.expanded.contains(dir))
                })
                .cloned()
                .collect();
            if !here.is_empty() && !p.searching() {
                p.selected = here.into();
                p.cursor = None;
                p.anchor = None;
                p.reveal = true;
                // A new folder has nothing yet that Git could know about.
                if then.rename {
                    p.show_all()
                }
            }
            self.load(i, cx)
        }
        if !out.errors.is_empty() {
            self.report(work, out.errors, !out.cancelled)
        } else if then.rename
            && let Some(path) = out.made.into_iter().next()
        {
            self.rename_after = Some(path)
        }
        self.scan_places(cx);
        cx.notify()
    }
    /// `whole` is false if it was stopped, so that nothing is said to be done
    /// that is not.
    pub fn report(&mut self, work: &Work, errors: Vec<(PathBuf, String)>, whole: bool) {
        let mut detail = operations::reasons(&errors);
        // A batch rename goes back to the start instead of stopping halfway, and
        // an archive is one thing.
        let one = matches!(work.operation(), Work::Rename(_) | Work::Compress(_));
        if whole && errors.len() < work.len() && !one {
            detail = format!("{detail}\n\n{}", tr("Everything else is done."))
        }
        self.fail(work.failed(&errors), detail)
    }
    pub fn fail(&mut self, title: String, detail: String) {
        // A question that is open keeps its place, and its answer.
        if self.panel != "Confirm" {
            self.trouble = (title, detail);
            self.panel = "Error"
        }
    }
    /// Questions wait for each other: an answer belongs to exactly one of them.
    pub fn ask(&mut self, question: Box<Question>, then: Then, cx: &mut Cx) {
        if self.questions.is_empty() {
            self.answering = None
        }
        self.questions.push_back((question, then));
        self.panel = "Confirm";
        cx.notify()
    }
    pub fn answer(&mut self, cmd: &str, cx: &mut Cx) {
        let Some((question, then)) = self.questions.pop_front() else {
            return;
        };
        self.answering = None;
        self.panel = if self.questions.is_empty() {
            ""
        } else {
            "Confirm"
        };
        let work = match (question.work, cmd) {
            (work @ Work::Delete(..), "Delete Permanently") => work,
            (work @ Work::Replace(..), "Replace") => work,
            (Work::Replace(action, items, _), cmd) => {
                let policy = match cmd {
                    "Keep Both" => Conflict::KeepBoth,
                    "Merge" if question.merge => Conflict::Merge,
                    "Skip" => Conflict::Skip,
                    _ => return,
                };
                Work::Transfer(action, items, Some(policy))
            }
            _ => return,
        };
        self.perform(work, then, cx)
    }
    pub fn transfer(
        &mut self,
        paths: Vec<PathBuf>,
        dir: PathBuf,
        moving: bool,
        mut then: Then,
        cx: &mut Cx,
    ) {
        if archive::covers(&dir) {
            return self.announce(tr("Archives can only be read here"), "lock", cx);
        }
        // Nothing leaves an archive, so all that can be had is a copy.
        let moving = moving && !paths.iter().any(|p| archive::is_inside(p));
        let items: operations::Pairs = operations::outermost(paths)
            .into_iter()
            .filter_map(|a| {
                let to = dir.join(a.file_name()?);
                Some((a, to))
            })
            // Where it already is, there is nothing to move.
            .filter(|(a, b)| !moving || a != b)
            .collect();
        if items.is_empty() {
            return;
        }
        let action = if moving { Action::Move } else { Action::Copy };
        then.place = Some(dir);
        self.perform(Work::Transfer(action, items, None), then, cx)
    }
    /// A card in the corner for each job that takes a while.
    pub fn progress(&self, w: &mut Window, cx: &mut Cx) -> Option<Div> {
        let t = theme::look();
        let jobs: Vec<_> = cx
            .global::<Jobs>()
            .running
            .iter()
            .filter(|j| {
                j.window == self.window_id && !j.title.is_empty() && {
                    j.done || j.since.elapsed().as_millis() >= 600
                }
            })
            .map(|j| {
                let of = |done: &std::sync::atomic::AtomicU64| done.load(Relaxed);
                let (mut part, mut detail) = (None, String::new());
                if let Some(s) = j.state.as_ref().filter(|_| !j.done) {
                    let cur = s.current.lock().unwrap_or_else(|e| e.into_inner());
                    if !cur.as_os_str().is_empty() {
                        detail = name(&cur);
                    }
                    drop(cur);
                    if s.is_cancelled() {
                        detail = tr("Stopping…")
                    } else if of(&s.bytes_total) > 0 {
                        part = Some(of(&s.bytes_done) as f32 / of(&s.bytes_total) as f32);
                        detail = trf(
                            "%1$@ of %2$@",
                            &[
                                &platform::bytes(Some(of(&s.bytes_done))),
                                &platform::bytes(Some(of(&s.bytes_total))),
                            ],
                        )
                    } else if of(&s.items_total) > 1 {
                        part = Some(of(&s.items_done) as f32 / of(&s.items_total) as f32)
                    }
                }
                // Some work of macOS says nothing about how far it is, and
                // can't be stopped either.
                let way = if j.done {
                    Way::Done
                } else {
                    match &j.state {
                        None => Way::Blind,
                        Some(s) if s.is_cancelled() => Way::Stopping(part.unwrap_or(0.).min(1.)),
                        Some(_) => Way::At(part.unwrap_or(0.).min(1.)),
                    }
                };
                if detail.is_empty() && !j.done {
                    detail = tr("This can take a moment.")
                }
                let left = match way {
                    Way::At(part) => remaining(j.since.elapsed(), part),
                    _ => String::new(),
                };
                (j.id, j.title.clone(), detail, left, way)
            })
            .collect();
        let mut news: Vec<_> = self.update_card(cx).into_iter().collect();
        news.extend(self.clean_card(cx));
        news.extend(self.routine_card(cx));
        if jobs.is_empty() && news.is_empty() {
            return None;
        }
        let busy = !jobs.is_empty();
        let small = || div().text_size(px(11.)).text_color(t.soft);
        let lines = jobs.into_iter().map(|(id, title, detail, left, way)| {
            let done = way == Way::Done;
            let part = match way {
                Way::Blind => None,
                Way::Done => Some(1.),
                Way::At(part) | Way::Stopping(part) => Some(part),
            };
            let bar = part.map(|part| {
                let part = theme::distance(("job-progress", id), part, w);
                div()
                    .h(px(4.))
                    .w_full()
                    .rounded_full()
                    .bg(t.button)
                    .child(div().h_full().w(relative(part)).rounded_full().bg(t.accent))
            });
            let end = view::symbol(
                if done {
                    "checkmark.circle.fill"
                } else {
                    "xmark.circle.fill"
                },
                16.,
                if done { rgb(0x34c759) } else { t.soft },
            );
            row()
                .gap_3()
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(5.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .children(bar)
                        .when(!detail.is_empty(), |d| {
                            d.child(
                                row()
                                    .gap_2()
                                    .child(small().flex_1().min_w_0().truncate().child(detail))
                                    .child(small().flex_shrink_0().child(left)),
                            )
                        }),
                )
                .when(matches!(way, Way::Done | Way::At(_)), |d| {
                    d.child(
                        div()
                            .id(("job", id as usize))
                            .role(if done { Role::Status } else { Role::Button })
                            .aria_label(tr(if done { "Done" } else { "Stop" }))
                            .child(end)
                            .when(!done, |d| {
                                d.tooltip(view::tip(tr("Stop. What is done stays done.")))
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        if let Some(s) =
                                            running(id, cx).and_then(|j| j.state.clone())
                                        {
                                            s.cancelled.store(true, Relaxed);
                                            cx.notify()
                                        }
                                    }))
                            }),
                    )
                })
        });
        let card = col()
            .w(px(300.))
            .px_4()
            .py_3()
            .gap(px(14.))
            .rounded(theme::round(18.))
            .bg(t.panel)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .occlude()
            .children(lines.collect::<Vec<_>>());
        let card = theme::arrive(card, "progress", point(0., 7.), t.theme.standard);
        Some(
            col()
                .absolute()
                .right(px(14.))
                // Above the bars at the bottom, and the shelf if it is out.
                .bottom(px(42.
                    + t.theme.chrome.status_height
                    + if self.shelf > 0 { 42. } else { 0. }))
                .gap(px(8.))
                .children(news)
                .when(busy, |d| d.child(card)),
        )
    }
}
/// How far a job is, as its card shows it.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Blind,
    At(f32),
    Stopping(f32),
    Done,
}
/// Whether undoing this would take back all of what was done. A replaced item
/// can't come back, so then undo is only in its menu.
fn takes_back(inverse: &Work, work: &Work, out: &Outcome) -> bool {
    let done = match work.operation() {
        Work::Trash(paths) => paths.len().saturating_sub(out.errors.len()),
        _ => out.made.len(),
    };
    done > 0 && inverse.len() == done
}
fn running(id: u64, cx: &mut App) -> Option<&mut Running> {
    cx.global_mut::<Jobs>()
        .running
        .iter_mut()
        .find(|j| j.id == id)
}
fn forget(id: u64, cx: &mut App) {
    cx.global_mut::<Jobs>().running.retain(|j| j.id != id)
}
/// Said only once there is enough behind it to go by.
fn remaining(elapsed: Duration, part: f32) -> String {
    let s = elapsed.as_secs_f32();
    if s < 1.5 || part <= 0.02 || part >= 1. {
        return String::new();
    }
    let left = (s / part - s).max(1.) as u64;
    let text = match left {
        0..60 => format!("{left} s"),
        60..3600 => format!("{} min", left.div_ceil(60)),
        _ => format!("{} h", left.div_ceil(3600)),
    };
    trf("%@ left", &[&text])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rename(a: &str, b: &str) -> Work {
        Work::Rename(vec![(a.into(), b.into())])
    }
    #[::core::prelude::v1::test]
    fn new_work_ends_what_could_be_redone() {
        let mut jobs = Jobs::default();
        assert!(!jobs.can(false));
        jobs.remember(rename("/b", "/a"), String::new(), Step::New);
        let undone = jobs.undo.pop();
        assert!(undone.is_some());
        jobs.remember(rename("/a", "/b"), String::new(), Step::Undo);
        assert!(jobs.can(true) && !jobs.can(false));
        jobs.redo.pop();
        jobs.remember(rename("/b", "/a"), String::new(), Step::Redo);
        assert!(jobs.can(false) && !jobs.can(true));
        jobs.remember(rename("/a", "/b"), String::new(), Step::Undo);
        jobs.remember(rename("/d", "/c"), String::new(), Step::New);
        assert!(!jobs.can(true));
    }
    #[::core::prelude::v1::test]
    fn an_offer_to_undo_ends_with_what_it_was_for() {
        let mut jobs = Jobs::default();
        jobs.remember(rename("/b", "/a"), String::new(), Step::New);
        let turn = jobs.turn;
        assert!(jobs.is_offered(turn));
        // Undo would now take back the second one.
        jobs.remember(rename("/d", "/c"), String::new(), Step::New);
        assert!(!jobs.is_offered(turn) && jobs.is_offered(jobs.turn));
        let turn = jobs.turn;
        jobs.undo.clear();
        assert!(!jobs.is_offered(turn));
    }
    #[::core::prelude::v1::test]
    fn undo_is_offered_only_for_the_whole() {
        let pair = |n: u8| {
            (
                PathBuf::from(format!("/a/{n}")),
                PathBuf::from(format!("/b/{n}")),
            )
        };
        let work = Work::Transfer(Action::Move, vec![pair(1), pair(2)], None);
        let mut out = Outcome {
            made: vec![pair(1).1, pair(2).1],
            ..Default::default()
        };
        assert!(takes_back(&work, &work, &out));
        // One of them replaced something, so only the other can go back.
        let half = Work::Transfer(Action::Move, vec![pair(1)], None);
        assert!(!takes_back(&half, &work, &out));
        out.made.clear();
        let trashed = Work::Trash(vec!["/a/1".into(), "/a/2".into()]);
        assert!(takes_back(&work, &trashed, &out));
        out.errors.push(("/a/2".into(), String::new()));
        assert!(!takes_back(&work, &trashed, &out) && takes_back(&half, &trashed, &out));
    }
    #[::core::prelude::v1::test]
    fn time_left_waits_until_it_means_something() {
        assert_eq!(remaining(Duration::from_secs(1), 0.5), "");
        assert!(remaining(Duration::from_secs(10), 0.5).contains("10 s"));
        assert!(remaining(Duration::from_secs(100), 0.5).contains("2 min"));
    }
}
