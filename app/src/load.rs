//! Reading folders, off the main thread. A pane takes a reading only if it is
//! the last one it asked for; its ticket says which that is.
use super::*;
use platform::watch::Watch;
use projects::{changed::Changed, is_first_place};
use settings::{FolderSizes, Options};
use std::time::{Duration, Instant};

/// Where each path sits in a pane's rows, built off the main thread.
pub type Index = HashMap<PathBuf, usize>;
pub fn index(rows: &[Entry]) -> Index {
    rows.iter()
        .enumerate()
        .map(|(i, e)| (e.path.clone(), i))
        .collect()
}

/// The rows of a folder, with those of the folders opened inside it.
fn tree(
    root: &Path,
    o: Options,
    hidden: listing::Hidden,
    expanded: &HashSet<PathBuf>,
    stop: &archive::Stop,
    only: &Option<Changed>,
) -> std::io::Result<Vec<Entry>> {
    let mut rows = archive::list(root, hidden, o.order(), stop)?;
    if let Some(only) = only {
        only.keep(&mut rows)
    }
    if expanded.is_empty() {
        return Ok(rows);
    }
    let mut flat = Vec::with_capacity(rows.len());
    for r in rows {
        let inside = (expanded.contains(&r.path) && archive::leads_in(&r))
            .then(|| tree(&r.path, o, hidden, expanded, stop, only).unwrap_or_default());
        flat.push(r);
        flat.extend(inside.into_iter().flatten())
    }
    Ok(flat)
}
fn apply_sizes(
    prev: &[Entry],
    root: &Path,
    o: Options,
    hidden: listing::Hidden,
    open: &HashSet<PathBuf>,
    only: &Option<Changed>,
) -> Option<Arc<Vec<Entry>>> {
    if !open.is_empty() && o.order().by == SortBy::Size {
        let rows = tree(root, o, hidden, open, &Default::default(), only).ok()?;
        let changed = rows.len() != prev.len()
            || rows
                .iter()
                .zip(prev)
                .any(|(a, b)| a.path != b.path || a.size != b.size || a.size_estimated != b.size_estimated);
        return changed.then(|| Arc::new(rows));
    }
    let children = open
        .is_empty()
        .then(|| found_core::size::cached_children(root))
        .flatten();
    let mut changed = false;
    for e in prev {
        if !e.is_dir {
            continue;
        }
        let found = if let Some(ref map) = children {
            e.path.file_name().and_then(|n| map.get(n)).copied()
        } else {
            found_core::size::cached_info(&e.path)
        };
        if let Some(m) = found
            && (e.size != Some(m.bytes) || e.size_estimated != m.estimated)
        {
            changed = true;
            break;
        }
    }
    if !changed {
        return None;
    }
    let mut rows = prev.to_vec();
    for e in &mut rows {
        if !e.is_dir {
            continue;
        }
        let found = if let Some(ref map) = children {
            e.path.file_name().and_then(|n| map.get(n)).copied()
        } else {
            found_core::size::cached_info(&e.path)
        };
        if let Some(m) = found {
            e.size = Some(m.bytes);
            e.size_estimated = m.estimated;
        }
    }
    if o.order().by == SortBy::Size {
        listing::sort(&mut rows, o.order());
    }
    Some(Arc::new(rows))
}
/// After a folder moved away: where it is now, or the nearest that is left.
fn nearest(path: &Path) -> PathBuf {
    if let Some(place) = archive::nearest(path) {
        return place;
    }
    path.ancestors()
        .find(|p| p.is_dir())
        .unwrap_or(Path::new("/"))
        .to_owned()
}
/// A move into the Trash takes a folder away, even on a different disk.
pub fn in_trash(path: &Path) -> bool {
    path.components()
        .any(|c| c.as_os_str() == ".Trash" || c.as_os_str() == ".Trashes")
}
/// What some work did to folders that may be on show somewhere.
pub struct Moves {
    to: HashMap<PathBuf, PathBuf>,
    gone: HashSet<PathBuf>,
}
impl Moves {
    pub fn new(moved: &operations::Pairs, gone: Vec<PathBuf>) -> Self {
        let mut gone: HashSet<_> = gone.into_iter().collect();
        let mut to = HashMap::with_capacity(moved.len());
        for (from, dest) in moved {
            if in_trash(dest) && !in_trash(from) {
                gone.insert(from.clone());
            } else {
                to.insert(from.clone(), dest.clone());
            }
        }
        Self { to, gone }
    }
    pub fn is_empty(&self) -> bool {
        self.to.is_empty() && self.gone.is_empty()
    }
    /// Where something is now, if it moved or a folder it is in did.
    pub fn place(&self, path: &Path) -> Option<PathBuf> {
        let (from, to) = path.ancestors().find_map(|p| self.to.get_key_value(p))?;
        let rest = path.strip_prefix(from).ok()?;
        // Joining nothing would add a slash at the end.
        Some(if rest.as_os_str().is_empty() {
            to.clone()
        } else {
            to.join(rest)
        })
    }
    pub fn removed<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        if self.gone.is_empty() {
            return None;
        }
        // The job knows which folders went away. No need to ask a
        // possibly remote disk on the main thread for every tab.
        path.ancestors().filter(|p| self.gone.contains(*p)).last()
    }
    /// The same for a folder on show, which cannot stay where nothing is.
    pub fn folder(&self, path: &Path) -> Option<PathBuf> {
        self.place(path)
            .or_else(|| self.removed(path)?.parent().map(Path::to_owned))
    }
}
/// Which row comes where the one at `i` was, or after it.
fn after(old: &[Entry], i: usize, index: &Index) -> usize {
    let next = old.iter().skip(i).find_map(|e| index.get(&e.path));
    next.copied().unwrap_or(index.len())
}
impl Pane {
    fn follow(&mut self, moves: &Moves) -> bool {
        let shown = self.history.path.clone();
        let above = self.before.iter().any(|l| moves.folder(&l.path).is_some());
        let went = self.history.follow(moves) || above;
        if went {
            self.back = None;
            self.before.clear();
            self.after = None
        }
        let inside = |p: &PathBuf| moves.place(p).unwrap_or_else(|| p.clone());
        if went || self.expanded.iter().any(|p| moves.place(p).is_some()) {
            self.expanded = self.expanded.iter().map(inside).collect()
        }
        if went || self.selected.iter().any(|p| moves.place(p).is_some()) {
            let left = self.selected.iter().map(inside);
            let left = left.filter(|p| !p.starts_with(&shown) || *shown == self.history.path);
            self.selected = left.collect::<HashSet<_>>().into()
        }
        went
    }
    /// Show other rows and keep to the same files: selection, cursor and the
    /// other end of a range stay with their paths.
    pub fn show(&mut self, rows: Arc<Vec<Entry>>, index: &Index, cx: &mut Cx) {
        // Of two rows for one folder, the index knows the last.
        let title = |j: usize| j - usize::from(self.find.projects && is_first_place(&rows, j));
        let place = |i: usize| {
            let j = index.get(&self.rows.get(i)?.path).copied()?;
            Some(match self.find.projects && is_first_place(&self.rows, i) {
                true => j,
                false => title(j),
            })
        };
        let was = self.cursor.or(self.gap).filter(|_| !self.rows.is_empty());
        self.gap = was.map(|i| after(&self.rows, i, index));
        self.cursor = self.cursor.and_then(place);
        self.anchor = self.anchor.and_then(place);
        if self.selected.iter().any(|p| !index.contains_key(p)) {
            self.selected.retain(|p| index.contains_key(p))
        }
        if self.cursor.is_none() {
            self.cursor = self
                .selected
                .iter()
                .filter_map(|p| index.get(p))
                .min()
                .map(|j| title(*j));
        }
        self.anchor = self.anchor.or(self.cursor);
        self.gap = self.gap.filter(|_| self.cursor.is_none());
        browser::replace_rows(self, rows, cx);
        if !self.loading {
            self.settle(index)
        }
        if std::mem::take(&mut self.reveal)
            && let Some(i) = self.cursor
        {
            self.scroll
                .scroll_to_item(i / self.columns.max(1), ScrollStrategy::Nearest)
        }
    }
    /// A reading of this folder alone, finished and kept up to date: another
    /// view or order can use its rows. With folder sizes it is read again, as
    /// they come in later and in the order asked for at first.
    pub fn is_whole(&self) -> bool {
        !self.loading
            && self.sizes == FolderSizes::Off
            && self.error.is_none()
            && self.watch.is_some()
            && !self.searching()
            && self.before.is_empty()
            && self.expanded.is_empty()
            && self.only.is_none()
    }
    /// Stop following the folder and measuring what is in it.
    pub fn stop(&mut self) {
        self.watch = None;
        self.after_watch = None;
        self.here_watch = None;
        self.leash = None;
        // The next reading watches the earlier columns together.
        for level in &mut self.before {
            level.watch = None;
        }
        self.search_task = None;
        self.size_task = None;
    }
}
struct Reading {
    rows: Result<Arc<Vec<Entry>>, std::io::Error>,
    index: Index,
    /// The folders of the columns before this one.
    above: Vec<(PathBuf, Arc<Vec<Entry>>)>,
    watch: Option<(Watch, platform::Cancellation)>,
    /// The folder, or the archive it is in.
    watched: PathBuf,
    /// Folders whose size is still to be added up.
    dirs: Vec<PathBuf>,
    /// Why there may be no rows at all.
    unseen: usize,
}
impl Browser {
    /// Folders were moved, renamed or thrown away, here or in another window.
    /// Every tab that shows one goes with it, and says whether one did.
    pub fn follow_moves(&mut self, moves: &Moves, cx: &mut Cx) -> Vec<usize> {
        if moves.is_empty() {
            return vec![];
        }
        let mut found = self.tabs.follow(moves);
        let mut panes = vec![];
        for (i, p) in self.panes.iter_mut().enumerate() {
            if p.follow(moves) {
                panes.push(i)
            }
        }
        found |= !panes.is_empty();
        if found {
            self.persist(cx);
            cx.notify()
        }
        panes
    }
    /// The same after work in another window. What was found by a search can be
    /// anywhere and is not watched, nor is a folder that was not there.
    pub fn changed_elsewhere(&mut self, moves: &Moves, cx: &mut Cx) {
        if self.page.is_some() {
            return self.bar_follow(moves, cx);
        }
        let went = self.follow_moves(moves, cx);
        for i in 0..self.panes.len() {
            let p = &self.panes[i];
            if went.contains(&i) || p.searching() || p.error.is_some() {
                self.load(i, cx)
            }
        }
    }
    pub fn load(&mut self, i: usize, cx: &mut Cx) {
        // The one row there is not one of its folder.
        if self.is_about_git() {
            return;
        }
        if self.panes[i].searching() {
            return self.refresh_search(i, cx);
        }
        projects::visit_passive(self.panes[i].path(), cx);
        self.watch_git(cx);
        self.serial += 1;
        let ticket = self.serial;
        let p = &mut self.panes[i];
        p.stop();
        p.ticket = ticket;
        p.loading = true;
        let path = p.path().to_owned();
        let o = self.settings.get(p.base());
        if o.mode != 2 {
            p.before.clear();
            p.after = None
        }
        p.take_view(o, &self.settings.project_list);
        let only = p.changes_to_keep(&self.projects.index, o.mode == 1);
        p.hidden = if only.is_some() {
            listing::Hidden::All
        } else {
            self.settings.hidden_for(o)
        };
        p.sizes = self.settings.folder_sizes();
        let hidden = p.hidden;
        let sizes = p.sizes;
        let expanded = p.expanded.clone();
        let above: Vec<_> = p.before.iter().map(|l| l.path.clone()).collect();
        let (root, open) = (path.clone(), expanded.clone());
        // The list of a large archive takes a while, and maybe nobody waits.
        let leash = archive::Leash::default();
        let stop = leash.stop();
        p.leash = Some(leash);
        let kept = only.clone();
        let task = cx.background_executor().spawn(async move {
            // What is in an archive changes when the archive does.
            let packed = archive::around(&path);
            let watched = packed.clone().unwrap_or_else(|| path.clone());
            let around = expanded.iter().chain(&above).cloned();
            let watch = Watch::new(&watched, around).ok();
            let rows = tree(&path, o, hidden, &expanded, &stop, &only);
            // The columns that led here may have changed too.
            let above = above
                .into_iter()
                .map(|dir| {
                    let rows = tree(&dir, o, hidden, &HashSet::new(), &stop, &only);
                    (dir, rows.map(Arc::new).unwrap_or_default())
                })
                .collect();
            let list = rows.as_deref().unwrap_or_default();
            let show_sizes = sizes != FolderSizes::Off;
            let dirs = list
                .iter()
                // Those in an archive have theirs already.
                .filter(|e| show_sizes && e.is_dir && !e.is_symlink && e.size.is_none())
                .map(|e| e.path.clone())
                .collect();
            let empty = rows.is_ok() && list.is_empty();
            Reading {
                above,
                unseen: if empty {
                    files::notice::unseen(&path, hidden)
                } else {
                    0
                },
                index: index(list),
                // A folder that can't be read is not watched either: each
                // failed try could look like a change. An archive only changes
                // when someone writes it, perhaps to finish it.
                watch: watch.filter(|_| rows.is_ok() || packed.is_some()),
                watched,
                rows: rows.map(Arc::new),
                dirs,
            }
        });
        cx.spawn(async move |this, cx| {
            let Reading {
                rows,
                index,
                above,
                watch,
                watched,
                dirs,
                unseen,
            } = task.await;
            let base_rows = rows.as_ref().ok().cloned().unwrap_or_default();
            let watch = this.update(cx, |app, cx| {
                let i = app.panes.iter().position(|p| p.ticket == ticket)?;
                let p = &mut app.panes[i];
                p.loading = false;
                if p.path() != root {
                    // Another column has the keyboard by now.
                    app.load(i, cx);
                    return None;
                }
                if !p.before.is_empty()
                    && rows
                        .as_ref()
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                {
                    // One of the columns one came back to is not there any more.
                    p.fold();
                    app.load(i, cx);
                    return None;
                }
                p.unseen = unseen;
                for (dir, rows) in above {
                    if let Some(level) = p.before.iter_mut().find(|l| l.path == dir) {
                        level.rows = rows
                    }
                }
                p.error = rows.as_ref().err().map(archive::error_code);
                p.show(rows.unwrap_or_default(), &index, cx);
                let watch = watch.map(|(watch, stop)| {
                    p.watch = Some(stop);
                    watch
                });
                if !dirs.is_empty() {
                    let mut latest = base_rows.clone();
                    let (root, shown) = (root.clone(), root.clone());
                    let (open, kept) = (open.clone(), kept.clone());
                    p.size_task = Some(cx.spawn(async move |this, cx| {
                        let (tx, rx) = async_channel::bounded(1);
                        let _worker = cx.background_executor().spawn(async move {
                            let job = match sizes {
                                FolderSizes::Estimated => found_core::size::start_estimated(dirs),
                                _ => found_core::size::start(dirs),
                            };
                            let (notifier, news) = operations::notifier();
                            job.set_notifier(notifier);
                            let mut last = Instant::now();
                            while news.recv().await.is_ok() {
                                let done = job.0.is_finished();
                                if !done && last.elapsed() < Duration::from_millis(80) {
                                    continue;
                                }
                                last = Instant::now();
                                if let Some(snap) = apply_sizes(&latest, &root, o, hidden, &open, &kept) {
                                    let idx = self::index(&snap);
                                    latest = snap.clone();
                                    if tx.send((snap, idx)).await.is_err() {
                                        break;
                                    }
                                }
                                if done {
                                    break;
                                }
                            }
                        });
                        while let Ok((rows, idx)) = rx.recv().await {
                            let current = this.update(cx, |app, cx| {
                                let Some(p) = app.panes.iter_mut().find(|p| p.ticket == ticket)
                                else {
                                    return false;
                                };
                                if p.path() == shown {
                                    p.show(rows, &idx, cx)
                                } else if let Some(level) = p.level(&shown) {
                                    // It is one of the other columns by now.
                                    level.rows = rows
                                } else {
                                    return false;
                                }
                                cx.notify();
                                true
                            });
                            if !current.unwrap_or(false) {
                                break;
                            }
                        }
                    }));
                }
                app.follow_in(i, cx);
                app.free_space(cx);
                cx.notify();
                Some(watch)
            });
            let Ok(Some(watch)) = watch else { return };
            if let Some(watch) = watch {
                let this = this.clone();
                cx.spawn(async move |cx| {
                    if let Ok(moved) = watch.wait().recv().await {
                        follow(this, watched, moved, ticket, cx).await
                    }
                })
                .detach();
            }
        })
        .detach();
        cx.notify();
    }
    /// A project in several places, which are below it when it is open.
    pub fn is_heading(&self, i: usize, j: usize) -> bool {
        let p = &self.panes[i];
        let row = p.find.projects.then(|| self.projects.index.row_of(&p.rows, j));
        row.flatten().is_some_and(|row| row.part == projects::Part::Title)
    }
    /// Open or close a folder in the list. Closing also closes those inside.
    pub fn expand(&mut self, i: usize, j: usize, cx: &mut Cx) {
        let p = &mut self.panes[i];
        if p.find.projects {
            let Some(e) = p.rows.get(j) else { return };
            let row = self.projects.index.project_row(&e.path);
            if row.is_some_and(|row| row.worktrees > 0) {
                if !p.expanded.remove(&e.path) {
                    p.expanded.insert(e.path.clone());
                }
                self.refresh_search(i, cx)
            }
            return;
        }
        if let Some(e) = p.rows.get(j).filter(|e| archive::leads_in(e))
            && !p.searching()
        {
            if !p.expanded.insert(e.path.clone()) {
                p.expanded.retain(|path| !path.starts_with(&e.path))
            }
            self.load(i, cx)
        }
    }
    /// Re-arm the folder watcher after stepping between columns.
    pub fn watch_pane(&mut self, i: usize, cx: &mut Cx) {
        let Some(p) = self.panes.get_mut(i) else {
            return;
        };
        let path = p.path().to_owned();
        let watched = path.clone();
        let above: Vec<_> = p.before.iter().map(|l| l.path.clone()).collect();
        let ticket = p.ticket;
        p.watch = None;
        let task = cx
            .background_executor()
            .spawn(async move { Watch::new(&path, above).ok() });
        cx.spawn(async move |this, cx| {
            let Some((watch, stop)) = task.await else {
                return;
            };
            let ok = this.update(cx, |app, _| {
                let p = app.panes.iter_mut().find(|p| p.ticket == ticket)?;
                p.watch = Some(stop);
                Some(())
            });
            if matches!(ok, Ok(Some(())))
                && let Ok(moved) = watch.wait().recv().await
            {
                follow(this, watched, moved, ticket, cx).await;
            }
        })
        .detach();
    }
    pub fn free_space(&self, cx: &mut Cx) {
        let p = self.pane();
        let path = p.path().to_owned();
        let ticket = p.ticket;
        let task = cx.background_executor().spawn(async move {
            // An archive is on a disk like any file.
            platform::free_space(&archive::around(&path).unwrap_or(path))
        });
        cx.spawn(async move |this, cx| {
            let free = task.await;
            this.update(cx, |app, cx| {
                if app.pane().ticket == ticket && app.free != free {
                    app.free = free;
                    cx.notify()
                }
            })
            .ok();
        })
        .detach()
    }
}
/// Read again after a change, once what caused it had a moment to finish.
pub async fn follow(
    this: WeakEntity<Browser>,
    watched: PathBuf,
    moved: Option<PathBuf>,
    ticket: u64,
    cx: &mut AsyncApp,
) {
    let Ok(Some(old)) = this.update(cx, |app, _| {
        let p = app.panes.iter().find(|p| p.ticket == ticket)?;
        Some(p.path().to_owned())
    }) else {
        return;
    };
    // The keyboard can have moved on to another column since this
    // watch began. Follow the folder on show relative to the one watched.
    let moved = moved
        .filter(|p| in_trash(&old) || !in_trash(p))
        .and_then(|to| {
            let rest = old.strip_prefix(&watched).ok()?;
            Some(if rest.as_os_str().is_empty() {
                to
            } else {
                to.join(rest)
            })
        });
    let renamed = moved.is_some();
    let target = moved.unwrap_or_else(|| old.clone());
    let renamed = renamed && target != old;
    // Its disk may be gone, or the folder deleted.
    let (place, followed) = cx
        .background_executor()
        .spawn(async move {
            let place = nearest(&target);
            let followed = renamed && place == target;
            (place, followed)
        })
        .await;
    this.update(cx, |app, cx| {
        let Some(i) = app.panes.iter().position(|p| p.ticket == ticket) else {
            return;
        };
        let p = &mut app.panes[i];
        if p.path() != old {
            return app.load(i, cx);
        }
        if place != old {
            // A surviving parent can contain unrelated items of the same name.
            let there = |path: &Path| {
                path.strip_prefix(&old)
                    .ok()
                    .filter(|_| followed)
                    .map(|rest| place.join(rest))
            };
            p.expanded = p.expanded.iter().filter_map(|p| there(p)).collect();
            p.selected = p
                .selected
                .iter()
                .filter_map(|p| there(p))
                .collect::<HashSet<_>>()
                .into();
            p.before.clear();
            p.history.path = place;
            app.persist(cx);
        }
        app.load(i, cx)
    })
    .ok();
}

#[::core::prelude::v1::test]
fn a_lost_folder_leads_to_what_is_left_of_it() {
    let dir = std::env::temp_dir().canonicalize().unwrap();
    assert_eq!(nearest(&dir.join("not/here")), dir);
    assert_eq!(nearest(Path::new("/")), Path::new("/"));
}
#[::core::prelude::v1::test]
fn what_follows_takes_the_place_of_what_is_gone() {
    let dir = std::env::temp_dir().join(format!("found-gap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["a", "b", "c", "d", "e"] {
        std::fs::write(dir.join(name), "").unwrap()
    }
    let old = listing::list(&dir, true, Options::default().order()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let left = |names: &str| {
        let kept = old.iter().filter(|e| names.contains(e.name.as_str()));
        index(&kept.cloned().collect::<Vec<_>>())
    };
    assert_eq!(after(&old, 1, &left("acde")), 1);
    // The ones above it and the one after it went too.
    assert_eq!(after(&old, 2, &left("ae")), 1);
    assert_eq!(after(&old, 4, &left("abcd")), 4);
}
