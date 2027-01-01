//! Brings what is in the folders on show, off the main thread, and again when
//! macOS says that one of them changed.
use super::tree::Listing;
use super::*;
use platform::watch::Watch;

/// Each folder that is watched stays open as a file, with those it is in. What
/// is open beyond these is read again when it is opened again.
const WATCHED: usize = 24;

pub(super) fn read(
    dir: &Path,
    hidden: listing::Hidden,
    order: Order,
    stop: &archive::Stop,
) -> Listing {
    match archive::list(dir, hidden, order, stop) {
        Ok(rows) => Listing {
            rows: Arc::new(rows),
            error: None,
            read: true,
        },
        Err(e) => Listing {
            error: Some(archive::error_code(&e)),
            read: true,
            ..Default::default()
        },
    }
}
impl Browser {
    /// Read these folders. The watch over all that is on show comes first, so
    /// that nothing is missed in between.
    pub(super) fn bar_read(&mut self, dirs: Vec<PathBuf>, cx: &mut Cx) {
        let mut shown = self.bar.tree.shown().to_vec();
        let live: HashSet<&Path> = shown.iter().map(PathBuf::as_path).collect();
        // Cancel background listings for folders that are no longer on show.
        self.bar.reading.retain(|dir, _| live.contains(dir.as_path()));
        self.bar.waiting.retain(|dir| live.contains(dir.as_path()));
        let dirs: Vec<_> = dirs
            .into_iter()
            .filter(|d| live.contains(d.as_path()))
            .collect();
        let bar = &mut self.bar;
        for dir in &dirs {
            projects::visit_passive(dir, cx);
            // What was asked for the same folder before is given up.
            bar.reading.remove(dir);
        }
        drop(live);
        shown.truncate(WATCHED);
        if bar.watched == shown {
            return self.bar_list(dirs, cx);
        }
        bar.watched.clone_from(&shown);
        bar.watch = None;
        bar.round += 1;
        let round = bar.round;
        for dir in dirs {
            if !bar.waiting.contains(&dir) {
                bar.waiting.push(dir)
            }
        }
        let mut shown = shown.into_iter();
        let Some(first) = shown.next() else {
            let waiting = std::mem::take(&mut bar.waiting);
            return self.bar_list(waiting, cx);
        };
        let watched_first = first.clone();
        let task = cx
            .background_executor()
            .spawn(async move { Watch::new(&first, shown).ok() });
        cx.spawn(async move |this, cx| {
            let (watch, stop) = task.await.unzip();
            let current = this.update(cx, |app, cx| {
                // Another one is being made, which has these waiting too.
                let current = app.bar.round == round;
                if current {
                    app.bar.watch = stop;
                    let waiting = std::mem::take(&mut app.bar.waiting);
                    app.bar_list(waiting, cx)
                }
                current
            });
            let Some(watch) = watch.filter(|_| current.unwrap_or(false)) else {
                return;
            };
            let Ok(moved) = watch.wait().recv().await else {
                return;
            };
            this.update(cx, |app, cx| {
                if app.bar.round == round {
                    // It tells once, and then is made anew.
                    app.bar.watched.clear();
                    if let Some(to) = moved
                        && app.bar.tree.at.as_ref() == Some(&watched_first)
                        && to != watched_first
                        && !load::in_trash(&to)
                    {
                        let moves = load::Moves::new(&vec![(watched_first, to)], vec![]);
                        app.bar.tree.follow(&moves);
                    }
                    app.bar_reload(cx)
                }
            })
            .ok();
        })
        .detach()
    }
    /// Each folder is read as a window shows it.
    fn bar_list(&mut self, dirs: Vec<PathBuf>, cx: &mut Cx) {
        if dirs.is_empty() {
            return;
        }
        for dir in dirs {
            if !self.bar.tree.shown().contains(&dir) {
                continue;
            }
            let o = self.settings.get(&dir);
            let hidden = self.settings.hidden_for(o);
            let bar = &mut self.bar;
            bar.serial += 1;
            let ticket = bar.serial;
            // The list of a large folder takes a while, and maybe nobody waits.
            let leash = archive::Leash::default();
            let stop = leash.stop();
            bar.reading.insert(dir.clone(), (ticket, leash));
            let from = dir.clone();
            let task = cx
                .background_executor()
                .spawn(async move { read(&from, hidden, o.order(), &stop) });
            cx.spawn(async move |this, cx| {
                let listing = task.await;
                this.update(cx, |app, cx| {
                    let bar = &mut app.bar;
                    if bar.reading.get(&dir).is_none_or(|(now, _)| *now != ticket) {
                        return;
                    }
                    bar.reading.remove(&dir);
                    let nowhere = bar.tree.cursor.is_none();
                    bar.tree.take(dir, listing);
                    if nowhere {
                        app.bar_reveal()
                    }
                    app.bar_fit(cx);
                    cx.notify()
                })
                .ok();
            })
            .detach()
        }
    }
    /// All that is on show, after a change to any of it.
    pub(crate) fn bar_reload(&mut self, cx: &mut Cx) {
        let shown = self.bar.tree.shown().to_vec();
        self.bar_read(shown, cx)
    }
    /// A folder was entered, left or closed: others are on show now.
    pub(super) fn bar_turned(&mut self, new: Option<PathBuf>, cx: &mut Cx) {
        self.bar.tree.forget();
        let known = &self.bar.tree.known;
        let unread = self
            .bar
            .tree
            .shown()
            .iter()
            .filter(|p| Some(*p) == new.as_ref() || !known.contains_key(*p))
            .cloned()
            .collect();
        self.bar_read(unread, cx);
        self.bar_fit(cx);
        cx.notify()
    }
}
