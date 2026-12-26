//! Work owns its paths. Neither an intervening selection change nor a new
//! folder listing can retarget a confirmation, progress panel, or undo.
use super::*;
use found_core::{
    batch_rename,
    job::{Job, State},
    ops::{self, Action, Conflict},
};
use platform::tags;
use std::sync::atomic::Ordering::Relaxed;
pub type Pairs = Vec<(PathBuf, PathBuf)>;
type TagList = Vec<(PathBuf, Vec<String>)>;
#[derive(Clone)]
pub enum Work {
    Transfer(Action, Pairs, Option<Conflict>),
    Trash(Vec<PathBuf>),
    Delete(Vec<PathBuf>),
    Empty,
    Rename(Pairs),
    Create(PathBuf, bool),
    Compress(Vec<PathBuf>),
    Tags(Vec<PathBuf>, usize),
    Restore(TagList),
    Preferences(Box<Settings>),
}
#[derive(Default)]
pub struct Ops {
    pub undo: Vec<Work>,
    pub redo: Vec<Work>,
    pub pending: Option<Work>,
    pub busy: bool,
    pub progress: Option<Arc<State>>,
    pub clear_cut: Option<isize>,
    pub detail: String,
    pub deferred_undo: bool,
}
#[derive(Default)]
struct Outcome {
    select: Vec<PathBuf>,
    inverse: Option<Work>,
    ask: Option<Work>,
    detail: String,
    errors: Vec<String>,
    moved: Pairs,
}
impl Outcome {
    fn created(path: PathBuf) -> Self {
        Self {
            select: vec![path.clone()],
            inverse: Some(Work::Trash(vec![path])),
            ..Self::default()
        }
    }
    fn record(&mut self, path: &Path, e: impl std::fmt::Display) {
        self.errors.push(format!("{} — {e}", name(path)))
    }
    fn run(job: Job, tx: async_channel::Sender<Arc<State>>) -> Self {
        let mut out = Self::default();
        let state = &job.0;
        let _ = tx.try_send(state.clone());
        let (notifier, rx) = notifier();
        job.set_notifier(notifier);
        while !state.is_finished() {
            if rx.recv_blocking().is_err() {
                break;
            }
            let _ = tx.try_send(state.clone());
        }
        for f in state.failures.lock().unwrap().iter() {
            out.record(
                &f.path,
                match f.code {
                    -2 => "Cannot put a folder inside itself".into(),
                    -3 => "Would replace a source folder".into(),
                    -4 => "Unsupported file".into(),
                    n => std::io::Error::from_raw_os_error(n).to_string(),
                },
            )
        }
        let mut restore = vec![];
        let mut remove = vec![];
        for r in state.results.lock().unwrap().iter() {
            out.select.push(r.to.clone());
            if !r.replaced {
                restore.push((r.to.clone(), r.from.clone()));
                remove.push(r.to.clone())
            }
        }
        if !remove.is_empty() {
            out.inverse = Some(Work::Trash(remove))
        }
        out.moved = restore;
        out
    }
}
// The core retains exactly one owned sender until it releases the notifier.
// Coalescing is safe because we always consume the latest atomic counters.
pub fn notifier() -> (found_core::job::Notifier, async_channel::Receiver<()>) {
    type Sender = async_channel::Sender<()>;
    extern "C" fn fire(p: *mut std::ffi::c_void) {
        let _ = unsafe { &*p.cast::<Sender>() }.try_send(());
    }
    extern "C" fn release(p: *mut std::ffi::c_void) {
        drop(unsafe { Box::from_raw(p.cast::<Sender>()) });
    }
    let (tx, rx) = async_channel::bounded(1);
    let ptr = Box::into_raw(Box::new(tx)).cast();
    (
        unsafe { found_core::job::Notifier::new(fire, release, ptr) },
        rx,
    )
}
fn transfer(
    action: Action,
    items: Pairs,
    policy: Option<Conflict>,
    tx: async_channel::Sender<Arc<State>>,
) -> Outcome {
    if policy.is_none() {
        let conflicts = items
            .iter()
            .filter(|(a, b)| a != b && b.symlink_metadata().is_ok())
            .collect::<Vec<_>>();
        if let Some((a, b)) = conflicts.first() {
            let info = |p: &Path| {
                Entry::read(p.into())
                    .map(|e| {
                        format!(
                            "{}  ·  {}",
                            view::bytes(e.size),
                            platform::date(e.modified, 3)
                        )
                    })
                    .unwrap_or_default()
            };
            let detail = format!(
                "{} existing item(s), including “{}”.\nExisting    {}\nIncoming   {}\nReplacing deletes the existing item and can’t be undone. Merge combines folders and keeps both files on conflicts.",
                conflicts.len(),
                name(b),
                info(b),
                info(a)
            );
            return Outcome {
                ask: Some(Work::Transfer(action, items, None)),
                detail,
                ..Default::default()
            };
        }
    }
    let mut out = Outcome::run(
        ops::transfer(
            action,
            items,
            policy.unwrap_or(Conflict::KeepBoth),
            "copy".into(),
        ),
        tx,
    );
    if action == Action::Move {
        if !out.moved.is_empty() {
            out.inverse = Some(Work::Transfer(
                Action::Move,
                out.moved.clone(),
                Some(Conflict::KeepBoth),
            ))
        }
        for (a, b) in &mut out.moved {
            std::mem::swap(a, b)
        }
    } else {
        out.moved.clear()
    }
    out
}
fn execute(
    work: Work,
    tx: async_channel::Sender<Arc<State>>,
    undo: bool,
) -> Result<Outcome, String> {
    let mut out = Outcome::default();
    match work {
        Work::Transfer(action, items, policy) => {
            if undo && action == Action::Move {
                for (_, to) in &items {
                    if let Some(parent) = to.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?
                    }
                }
            }
            out = transfer(action, items, policy, tx)
        }
        Work::Trash(paths) => {
            let mut restore = vec![];
            for path in paths {
                match platform::trash(&path) {
                    Ok(to) => restore.push((to, path)),
                    Err(e) => out.record(&path, e),
                }
            }
            if !restore.is_empty() {
                out.inverse = Some(Work::Transfer(
                    Action::Move,
                    restore,
                    Some(Conflict::KeepBoth),
                ))
            }
        }
        Work::Empty => {
            let entries = listing::list(
                &home().join(".Trash"),
                true,
                settings::Options::default().order(),
            )
            .map_err(|e| e.to_string())?;
            let files = entries
                .into_iter()
                .filter(|e| e.name != ".DS_Store")
                .map(|e| e.path)
                .collect::<Vec<_>>();
            if !files.is_empty() {
                out.detail = format!(
                    "Empty the Trash? Delete {} items permanently? You can’t undo this action.",
                    files.len()
                );
                out.ask = Some(Work::Delete(files))
            }
        }
        Work::Delete(paths) => out = Outcome::run(ops::delete(paths), tx),
        Work::Rename(items) => {
            if items.len() == 1 {
                ops::rename(&items[0].0, &items[0].1).map_err(|e| e.to_string())?
            } else {
                batch_rename::apply(&items).map_err(|(p, e)| format!("{} — {e}", name(&p)))?;
            }
            out.select = items.iter().map(|(_, b)| b.clone()).collect();
            out.inverse = Some(Work::Rename(
                items.iter().map(|(a, b)| (b.clone(), a.clone())).collect(),
            ));
            out.moved = items;
        }
        Work::Create(path, dir) => {
            out = Outcome::created(ops::create(&path, dir).map_err(|e| e.to_string())?)
        }
        Work::Compress(paths) => out = Outcome::created(platform::compress(&paths)?),
        Work::Tags(paths, id) => {
            let before = paths
                .into_iter()
                .map(|p| tags::read(&p).map(|v| (p, v)))
                .collect::<Result<Vec<_>, _>>()?;
            let has = |v: &Vec<String>| v.iter().any(|s| tags::index(s) == id);
            let remove = before.iter().all(|(_, v)| has(v));
            let after = before
                .into_iter()
                .map(|(path, mut v)| {
                    if id == 0 {
                        v.clear()
                    } else if remove {
                        v.retain(|s| tags::index(s) != id)
                    } else if !has(&v) {
                        v.push(format!("{}\n{id}", tags::NAMES[id]))
                    }
                    (path, v)
                })
                .collect();
            return execute(Work::Restore(after), tx, undo);
        }
        Work::Restore(entries) => {
            let mut inverse = vec![];
            for (path, tags) in entries {
                match tags::read(&path).and_then(|before| tags::write(&path, &tags).map(|_| before))
                {
                    Ok(before) => inverse.push((path, before)),
                    Err(e) => out.record(&path, e),
                }
            }
            if !inverse.is_empty() {
                out.inverse = Some(Work::Restore(inverse))
            }
        }
        Work::Preferences(_) => unreachable!(),
    }
    Ok(out)
}
impl Browser {
    pub fn undo(&mut self, redo: bool, cx: &mut Cx) {
        if self.ops.busy {
            self.ops.deferred_undo = !redo;
            return;
        }
        if let Some(work) = if redo {
            self.ops.redo.pop()
        } else {
            self.ops.undo.pop()
        } {
            self.perform(work, if redo { 1 } else { -1 }, cx)
        }
    }
    pub fn remember(&mut self, work: Work, step: i8) {
        if step == 0 {
            self.ops.redo.clear()
        }
        if step < 0 {
            self.ops.redo.push(work)
        } else {
            self.ops.undo.push(work)
        }
    }
    pub fn perform(&mut self, work: Work, step: i8, cx: &mut Cx) {
        if self.ops.busy {
            return;
        }
        if let Work::Preferences(settings) = work {
            let old = std::mem::replace(&mut self.settings, *settings);
            self.remember(Work::Preferences(Box::new(old)), step);
            self.save(cx);
            return;
        }
        self.ops.busy = true;
        self.message = "Working…".into();
        let create = matches!(work, Work::Create(..));
        let pasted = if matches!(work, Work::Transfer(..)) {
            self.ops.clear_cut.take()
        } else {
            None
        };
        let retry = (step != 0).then(|| work.clone());
        let (tx, rx) = async_channel::bounded(1);
        // Waiting on a core job must not occupy gpui's shared executor.
        let (done, result) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = done.try_send(execute(work, tx, step != 0));
        });
        cx.spawn(async move |this, cx| {
            while let Ok(state) = rx.recv().await {
                this.update(cx, |app, cx| {
                    app.ops.progress = Some(state);
                    cx.notify()
                })
                .ok();
            }
            let answer = result
                .recv()
                .await
                .unwrap_or_else(|_| Err("Operation interrupted".into()));
            this.update(cx, |app, cx| {
                app.ops.progress = None;
                app.ops.busy = false;
                app.message.clear();
                let out = answer.unwrap_or_else(|e| Outcome {
                    errors: vec![e],
                    ..Default::default()
                });
                if let Some(ask) = out.ask {
                    app.ops.clear_cut = pasted;
                    app.confirm(ask, out.detail, cx);
                    return;
                }
                if let Some(inverse) = out.inverse {
                    app.remember(inverse, step)
                } else if let Some(retry) = retry {
                    if step > 0 {
                        app.ops.redo.push(retry)
                    } else {
                        app.ops.undo.push(retry)
                    }
                }
                if let Some(stamp) = pasted
                    && !out.select.is_empty()
                {
                    platform::finish_cut(stamp);
                    app.check_clip(cx)
                }
                for (a, b) in &out.moved {
                    app.settings.moved(a, b);
                }
                if !out.moved.is_empty() {
                    app.save(cx)
                }
                app.tags.clear();
                for i in 0..app.panes.len() {
                    let p = &mut app.panes[i];
                    let made = out
                        .select
                        .iter()
                        .filter(|s| s.parent() == Some(p.path()))
                        .cloned()
                        .collect::<HashSet<_>>();
                    if !made.is_empty() {
                        p.selected = made;
                        p.cursor = None;
                    }
                    app.load(i, cx)
                }
                if !out.errors.is_empty() {
                    app.fail(
                        out.errors
                            .into_iter()
                            .take(6)
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )
                } else if create && let Some(path) = out.select.first() {
                    app.rename_after = Some(path.clone())
                }
                if std::mem::take(&mut app.ops.deferred_undo) {
                    app.undo(false, cx)
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
    pub fn confirm(&mut self, work: Work, detail: String, cx: &mut Cx) {
        self.ops.pending = Some(work);
        self.ops.detail = detail;
        self.panel = "Confirm";
        cx.notify();
    }
    pub fn fail(&mut self, detail: String) {
        self.ops.detail = detail;
        self.panel = "Error";
    }
    pub fn transfer(&mut self, paths: Vec<PathBuf>, dir: PathBuf, moving: bool, cx: &mut Cx) {
        if paths.is_empty() {
            return;
        }
        let items = paths
            .into_iter()
            .filter_map(|a| Some((a.clone(), dir.join(a.file_name()?))))
            .collect();
        self.perform(
            Work::Transfer(
                if moving { Action::Move } else { Action::Copy },
                items,
                None,
            ),
            0,
            cx,
        );
    }
    pub fn progress_bar(&self, cx: &mut Cx) -> Div {
        let mut bar = view::row()
            .h(px(38.))
            .px_4()
            .gap_3()
            .child(self.message.clone());
        if let Some(s) = &self.ops.progress {
            let text = format!(
                "{} / {}   ·   {} / {}",
                s.items_done.load(Relaxed),
                s.items_total.load(Relaxed),
                view::bytes(Some(s.bytes_done.load(Relaxed))),
                view::bytes(Some(s.bytes_total.load(Relaxed)))
            );
            bar = bar
                .child(text)
                .child(view::button("Cancel", "Cancel Job", cx))
        }
        bar
    }
}
