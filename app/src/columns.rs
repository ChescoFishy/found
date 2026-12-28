//! Columns: the folders on the way to where you are, side by side. The active
//! one is the pane itself; the others are kept to its left, and what a chosen
//! folder contains to its right.
use super::*;
use theme::look;
use view::*;

pub const WIDTH: f32 = 230.;
/// The narrowest and widest the last column gets when it has to be scrolled to.
const SHEET: [f32; 2] = [250., 340.];

#[derive(Default)]
pub struct Level {
    pub path: PathBuf,
    pub rows: Arc<Vec<Entry>>,
    /// The folder that leads to the next column.
    pub chosen: PathBuf,
    pub scroll: UniformListScrollHandle,
    pub error: Option<i32>,
    pub unseen: usize,
    pub watch: Option<platform::Cancellation>,
}
impl Pane {
    /// The folder the pane was opened at. Its view options hold for all.
    pub fn base(&self) -> &Path {
        self.before.first().map_or(self.path(), |l| &l.path)
    }
    pub fn shows_columns(&self) -> bool {
        !self.before.is_empty() || !self.rows.is_empty()
    }
    pub fn rows_at(&self, n: usize) -> Arc<Vec<Entry>> {
        if let Some(level) = self.before.get(n) {
            return level.rows.clone();
        }
        match &self.after {
            Some(level) if n > self.before.len() => level.rows.clone(),
            _ if n > self.before.len() => Arc::default(),
            _ => self.rows.clone(),
        }
    }
    pub fn is_chosen(&self, n: usize, path: &Path) -> bool {
        match self.before.get(n) {
            Some(level) => level.chosen == path,
            None => n == self.before.len() && self.selected.contains(path),
        }
    }
    /// Make another column the one with the keyboard. The path follows, but
    /// going back leads out of all of them.
    pub fn enter(&mut self, n: usize) -> bool {
        let here = self.before.len();
        let to = if n < here {
            let mut level = self.before.swap_remove(n);
            self.here_watch = level.watch.take();
            self.before.truncate(n);
            self.selected = HashSet::from([level.chosen.clone()]).into();
            self.after = None;
            self.after_watch = None;
            level
        } else if n > here
            && let Some(next) = self.after.take()
        {
            self.before.push(Level {
                chosen: next.path.clone(),
                path: self.path().to_owned(),
                rows: self.rows.clone(),
                scroll: self.scroll.clone(),
                error: self.error,
                unseen: self.unseen,
                watch: self.here_watch.take(),
            });
            self.selected.clear();
            self.here_watch = self.after_watch.take();
            next
        } else {
            return false;
        };
        self.size_task = None;
        self.history.path = to.path;
        self.rows = to.rows;
        self.scroll = to.scroll;
        self.error = to.error;
        self.unseen = to.unseen;
        self.cursor = (!self.selected.is_empty())
            .then(|| self.rows.iter().position(|e| self.selected.contains(&e.path)))
            .flatten();
        self.anchor = self.cursor;
        self.renew();
        true
    }
    /// A column that does not have the keyboard.
    pub fn level(&mut self, path: &Path) -> Option<&mut Level> {
        let mut all = self.before.iter_mut().chain(&mut self.after);
        all.find(|l| l.path == path)
    }
    /// Back to a single folder, before going elsewhere or leaving the columns.
    pub fn fold(&mut self) {
        self.history.path = self.base().to_owned();
        self.before.clear();
        self.after = None;
        self.after_watch = None
    }
    /// The only one chosen, which has something to show in the next column.
    fn sole(&self) -> Option<&Entry> {
        let one =
            self.selected.iter().next().filter(|_| {
                self.opts.mode == 2 && self.query.is_empty() && self.selected.len() == 1
            })?;
        let known = self.cursor.and_then(|j| self.rows.get(j));
        known
            .filter(|e| e.path == *one)
            .or_else(|| self.rows.iter().find(|e| e.path == *one))
    }
    /// The folder whose contents belong in the next column.
    fn next(&self) -> Option<PathBuf> {
        self.sole()
            .filter(|e| archive::leads_in(e))
            .map(|e| e.path.clone())
    }
    /// How wide the column about a chosen file is: what the others leave, and
    /// never so much that the file itself would be out of sight. A narrow pane
    /// has no room for it.
    fn sheet(&self, column: f32) -> Option<f32> {
        let room = self.room();
        let most = room - column;
        if most < SHEET[0] || !self.sole().is_some_and(|e| !archive::leads_in(e)) {
            return None;
        }
        let left = room - column * (self.before.len() + 1) as f32;
        Some(left.max(SHEET[1].min(most)).floor())
    }
}
impl Browser {
    fn column_width(&self) -> f32 {
        (WIDTH * self.settings.zoom.max(1.0)).round()
    }
    /// Whether the last column is about a file. The inspector says the same
    /// and more, so while it is open there is no need for both.
    pub fn shows_sheet(&self, i: usize) -> bool {
        let told = self.info_open > 0. && self.active == i;
        !told && self.panes[i].sheet(self.column_width()).is_some()
    }
    /// The selection changed: show what is inside it, if it is a folder.
    pub fn follow(&mut self, cx: &mut Cx) {
        self.follow_in(self.active, cx)
    }
    pub fn follow_in(&mut self, i: usize, cx: &mut Cx) {
        let p = &mut self.panes[i];
        if p.sole().is_some_and(|e| !archive::leads_in(e)) {
            // Behind the last of the columns, where the file is told about.
            p.across.scroll_to_item(p.before.len() + 1)
        }
        let next = p.next();
        if p.after.as_ref().map(|l| &l.path) != next.as_ref() {
            p.after = None;
            p.after_watch = None
        }
        p.after_leash = None;
        let Some(path) = next else { return };
        let leash = archive::Leash::default();
        let stop = leash.stop();
        p.after_leash = Some(leash);
        let o = p.opts;
        let hidden = p.hidden;
        let ticket = p.ticket;
        let folder = path.clone();
        let only = p.only_changes().then(|| self.projects.index.changed());
        let clock = cx.background_executor().clone();
        let task = cx.background_executor().spawn(async move {
            let packed = archive::around(&folder);
            let watched = packed.as_ref().unwrap_or(&folder);
            let watch = platform::watch::Watch::new(watched, []).ok();
            if packed.as_ref() == Some(&folder) {
                // Going down a list with the arrows passes many of them.
                clock.timer(std::time::Duration::from_millis(120)).await
            }
            let mut rows = archive::peek(&folder, hidden, o.order(), &stop);
            if let (Some(only), Ok(rows)) = (only, &mut rows) {
                only.keep(rows)
            }
            let empty = rows.as_ref().is_ok_and(Vec::is_empty);
            let unseen = empty.then(|| files::notice::unseen(&folder, hidden));
            (rows, unseen.unwrap_or_default(), watch, watched.clone())
        });
        cx.spawn(async move |this, cx| {
            let (rows, unseen, watch, watched) = task.await;
            let watch = this.update(cx, |app, cx| {
                let p = app.panes.iter_mut().find(|p| p.ticket == ticket)?;
                if p.next().as_ref() != Some(&path) {
                    return None;
                }
                if rows.as_ref().is_err_and(archive::is_stopped) {
                    // It is being read again, and that says what is in it.
                    return None;
                }
                let scroll = p.after.take().map(|l| l.scroll).unwrap_or_default();
                p.after = Some(Level {
                    error: rows.as_ref().err().map(archive::error_code),
                    rows: Arc::new(rows.unwrap_or_default()),
                    path: path.clone(),
                    chosen: PathBuf::new(),
                    scroll,
                    unseen,
                    watch: None,
                });
                p.across.scroll_to_item(p.before.len() + 1);
                cx.notify();
                let (watch, stop) =
                    watch.filter(|_| p.after.as_ref().is_some_and(|l| l.error.is_none()))?;
                p.after_watch = Some(stop);
                Some(watch)
            });
            let Ok(Some(watch)) = watch else { return };
            let Ok(moved) = watch.wait().recv().await else {
                return;
            };
            let entered = this.update(cx, |app, cx| {
                let i = app.panes.iter().position(|p| p.ticket == ticket)?;
                let p = &mut app.panes[i];
                if p.after.as_ref().is_some_and(|l| l.path == path) {
                    app.follow_in(i, cx);
                    return None;
                }
                (p.path() == path || p.level(&path).is_some()).then_some(())
            });
            if let Ok(Some(())) = entered {
                load::follow(this, watched, moved, ticket, cx).await
            }
        })
        .detach()
    }
    pub fn enter_column(&mut self, n: usize, cx: &mut Cx) -> bool {
        if !self.current().enter(n) {
            return false;
        }
        self.watch_pane(self.active, cx);
        true
    }
    /// The arrow keys to the sides.
    pub fn across(&mut self, right: bool, cx: &mut Cx) {
        let p = self.current();
        let here = p.before.len();
        if right {
            if p.after.as_ref().is_none_or(|l| l.rows.is_empty()) {
                return;
            }
            if self.enter_column(here + 1, cx) {
                self.current().select(0, Modifiers::default());
            }
        } else if here > 0 {
            self.enter_column(here - 1, cx);
        } else {
            return;
        }
        self.follow(cx);
        cx.notify()
    }
    /// The column about a chosen file, after all the others.
    fn sheet_view(&mut self, i: usize, cx: &mut Cx) -> Option<Stateful<Div>> {
        if !self.shows_sheet(i) {
            return None;
        }
        let width = self.panes[i].sheet(self.column_width())?;
        let view = self.details_view(i, inspector::Place::Column, width, cx);
        Some(
            div()
                .id(("sheet", i))
                .role(Role::Complementary)
                .aria_label(tr("Info"))
                .w(px(width))
                .flex_shrink_0()
                .h_full()
                .child(view)
                // It belongs to the file, so clicking it keeps that chosen.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.leave_field(w, cx);
                        app.activate(i, cx)
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.leave_field(w, cx);
                        app.activate(i, cx);
                        app.current().pick();
                        app.file_menu(w, cx)
                    }),
                ),
        )
    }
    pub fn columns_view(&mut self, i: usize, cx: &mut Cx) -> Div {
        let t = look();
        let sheet = self.sheet_view(i, cx);
        let p = &self.panes[i];
        let width = self.column_width();
        let count = p.before.len() + 1 + usize::from(p.after.is_some());
        let columns: Vec<_> = (0..count)
            .map(|n| {
                let active = n == p.before.len();
                let rows = p.rows_at(n);
                let (path, scroll, error, unseen) = match (p.before.get(n), &p.after) {
                    (Some(l), _) => (l.path.clone(), &l.scroll, l.error, l.unseen),
                    (None, Some(l)) if !active => (l.path.clone(), &l.scroll, l.error, l.unseen),
                    _ => (p.path().to_owned(), &p.scroll, p.error, p.unseen),
                };
                let inside = if rows.is_empty() {
                    let why = files::notice::Why {
                        error,
                        unseen,
                        active,
                        loading: active && p.loading,
                        narrow: true,
                    };
                    self.notice(i, &path, why, cx)
                } else {
                    let col_path = path.clone();
                    let list = uniform_list(
                        ("column", (i << 8) + n),
                        rows.len(),
                        cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                            let git_index = app.projects.index.clone();
                            let dir_git = git_index.for_dir(&col_path);
                            range
                                .map(|j| app.line_at(i, n, j, &dir_git, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(scroll)
                    .py(px(4.))
                    .size_full();
                    self.scrolled(("column-bar", n), list, scroll, cx)
                };
                drag::target(div().id(("place", n)), path, cx)
                    .w(px(width))
                    .flex_shrink_0()
                    .h_full()
                    .border_r_1()
                    .border_color(t.divider)
                    .child(inside)
                    // An empty part of a column means its folder.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.leave_field(w, cx);
                            app.activate(i, cx);
                            app.enter_column(n, cx);
                            app.current().selected.clear();
                            app.follow(cx);
                            cx.notify()
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.leave_field(w, cx);
                            app.activate(i, cx);
                            app.enter_column(n, cx);
                            app.current().selected.clear();
                            app.follow(cx);
                            app.folder_menu(w, cx);
                            cx.notify()
                        }),
                    )
            })
            .collect();
        div().size_full().child(
            row()
                .id(("columns", i))
                .size_full()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&p.across)
                .children(columns)
                .children(sheet),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn folder(name: &str) -> Arc<Vec<Entry>> {
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(dir.join("in/deep")).unwrap();
        let o = settings::Options::default();
        Arc::new(listing::list(&dir, true, o.order()).unwrap())
    }
    #[::core::prelude::v1::test]
    fn a_new_reading_stops_the_watches_passed_between_columns() {
        use std::io::Read;
        let mut p = Pane::new("/a".into());
        let mut readers = Vec::new();
        for (n, path) in ["/a/b", "/a/b/c", "/a/b/c/d"].into_iter().enumerate() {
            let (reader, stop) = platform::Cancellation::pair().unwrap();
            reader.set_nonblocking(true).unwrap();
            readers.push(reader);
            p.after_watch = Some(stop);
            p.after = Some(Level {
                path: path.into(),
                ..Default::default()
            });
            if n < 2 {
                p.enter(n + 1);
            }
        }
        p.stop();
        for mut reader in readers {
            assert_eq!(reader.read(&mut [0]).unwrap(), 0)
        }
    }
    #[::core::prelude::v1::test]
    fn columns_lead_in_and_back_out() {
        let rows = folder("found-gpui-columns");
        let root = rows[0].path.parent().unwrap().to_owned();
        let mut p = Pane::new(root.clone());
        p.opts.mode = 2;
        p.rows = rows;
        p.select(0, Modifiers::default());
        let inside = p.next().unwrap();
        p.after = Some(Level {
            path: inside.clone(),
            ..Default::default()
        });
        p.enter(1);
        assert_eq!((p.path(), p.base()), (inside.as_path(), root.as_path()));
        assert!(p.selected.is_empty() && p.is_chosen(0, &inside));
        p.enter(0);
        assert_eq!(p.path(), root);
        assert!(p.selected.contains(&inside) && p.before.is_empty());
        p.after = Some(Level {
            path: inside,
            ..Default::default()
        });
        p.enter(1);
        p.fold();
        assert_eq!(p.path(), root);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[::core::prelude::v1::test]
    fn a_file_gets_the_room_that_is_left() {
        let dir = std::env::temp_dir().join("found-gpui-sheet");
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join("one.txt"), "1").unwrap();
        let o = settings::Options::default();
        let mut p = Pane::new(dir.clone());
        p.opts.mode = 2;
        p.rows = Arc::new(listing::list(&dir, true, o.order()).unwrap());
        let file = p.rows.iter().position(|e| !e.is_dir).unwrap();
        p.fit(900.);
        assert_eq!(p.sheet(230.), None, "nothing is chosen");
        p.select(1 - file, Modifiers::default());
        assert_eq!(p.sheet(230.), None, "a folder has a column of its own");
        p.select(file, Modifiers::default());
        assert_eq!(p.sheet(230.), Some(p.room() - 230.));
        // Behind many columns it is scrolled to, and the file stays in sight.
        p.before = (0..5).map(|_| Level::default()).collect();
        assert_eq!(p.sheet(230.), Some(SHEET[1]));
        p.fit(500.);
        assert!(p.sheet(230.).unwrap() + 230. <= p.room());
        p.fit(430.);
        assert_eq!(p.sheet(230.), None, "too narrow");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
