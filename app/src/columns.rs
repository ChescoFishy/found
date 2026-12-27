//! Columns: the folders on the way to where you are, side by side. The active
//! one is the pane itself; the others are kept to its left, and what a chosen
//! folder contains to its right.
use super::*;
use theme::look;
use view::*;

pub const WIDTH: f32 = 230.;

#[derive(Default)]
pub struct Level {
    pub path: PathBuf,
    pub rows: Arc<Vec<Entry>>,
    /// The folder that leads to the next column.
    pub chosen: PathBuf,
    pub scroll: UniformListScrollHandle,
    pub error: Option<i32>,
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
    pub fn enter(&mut self, n: usize) {
        let here = self.before.len();
        let to = if n < here {
            let level = self.before.swap_remove(n);
            self.before.truncate(n);
            self.selected = HashSet::from([level.chosen.clone()]).into();
            self.after = None;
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
            });
            self.selected.clear();
            next
        } else {
            return;
        };
        self.history.path = to.path;
        self.rows = to.rows;
        self.scroll = to.scroll;
        self.error = to.error;
        self.cursor = self
            .rows
            .iter()
            .position(|e| self.selected.contains(&e.path));
        self.anchor = self.cursor;
        self.renew()
    }
    /// Back to a single folder, before going elsewhere or leaving the columns.
    pub fn fold(&mut self) {
        self.history.path = self.base().to_owned();
        self.before.clear();
        self.after = None
    }
    /// The folder whose contents belong in the next column.
    fn next(&self) -> Option<PathBuf> {
        let one =
            self.selected.iter().next().filter(|_| {
                self.opts.mode == 2 && self.query.is_empty() && self.selected.len() == 1
            })?;
        let known = self.cursor.and_then(|j| self.rows.get(j));
        let e = known
            .filter(|e| e.path == *one)
            .or_else(|| self.rows.iter().find(|e| e.path == *one))?;
        e.is_folder().then(|| one.clone())
    }
}
impl Browser {
    /// The selection changed: show what is inside it, if it is a folder.
    pub fn follow(&mut self, cx: &mut Cx) {
        self.follow_in(self.active, cx)
    }
    pub fn follow_in(&mut self, i: usize, cx: &mut Cx) {
        let p = &mut self.panes[i];
        let next = p.next();
        if p.after.as_ref().map(|l| &l.path) != next.as_ref() {
            p.after = None;
            p.after_watch = None
        }
        let Some(path) = next else { return };
        let o = p.opts;
        let hidden = p.hidden;
        let ticket = p.ticket;
        let folder = path.clone();
        let task = cx.background_executor().spawn(async move {
            let watch = platform::watch::Watch::new(&folder, []).ok();
            (listing::list_with_hidden(&folder, hidden, o.order()), watch)
        });
        cx.spawn(async move |this, cx| {
            let (rows, watch) = task.await;
            let watch = this.update(cx, |app, cx| {
                let p = app.panes.iter_mut().find(|p| p.ticket == ticket)?;
                if p.next().as_ref() != Some(&path) {
                    return None;
                }
                let scroll = p.after.take().map(|l| l.scroll).unwrap_or_default();
                p.after = Some(Level {
                    error: rows.as_ref().err().map(found_core::job::error_code),
                    rows: Arc::new(rows.unwrap_or_default()),
                    path: path.clone(),
                    chosen: PathBuf::new(),
                    scroll,
                });
                cx.notify();
                let (watch, stop) =
                    watch.filter(|_| p.after.as_ref().is_some_and(|l| l.error.is_none()))?;
                p.after_watch = Some(stop);
                p.across.scroll_to_item(p.before.len() + 1);
                Some(watch)
            });
            let Ok(Some(watch)) = watch else { return };
            if watch.wait().recv().await.is_err() {
                return;
            }
            cx.background_executor()
                .timer(std::time::Duration::from_millis(70))
                .await;
            this.update(cx, |app, cx| {
                let still = |p: &Pane| {
                    p.ticket == ticket && p.after.as_ref().is_some_and(|l| l.path == path)
                };
                if let Some(i) = app.panes.iter().position(still) {
                    app.follow_in(i, cx)
                }
            })
            .ok();
        })
        .detach()
    }
    /// The arrow keys to the sides.
    pub fn across(&mut self, right: bool, cx: &mut Cx) {
        let p = self.current();
        let here = p.before.len();
        if right {
            if p.after.as_ref().is_none_or(|l| l.rows.is_empty()) {
                return;
            }
            p.enter(here + 1);
            p.select(0, Modifiers::default())
        } else if here > 0 {
            p.enter(here - 1)
        } else {
            return;
        }
        self.follow(cx);
        cx.notify()
    }
    pub fn columns_view(&self, i: usize, cx: &mut Cx) -> Div {
        let t = look();
        let p = &self.panes[i];
        let count = p.before.len() + 1 + usize::from(p.after.is_some());
        let columns: Vec<_> = (0..count)
            .map(|n| {
                let active = n == p.before.len();
                let rows = p.rows_at(n);
                let (path, scroll, error) = match (p.before.get(n), &p.after) {
                    (Some(l), _) => (l.path.clone(), &l.scroll, l.error),
                    (None, Some(l)) if !active => (l.path.clone(), &l.scroll, l.error),
                    _ => (p.path().to_owned(), &p.scroll, p.error),
                };
                let inside = if rows.is_empty() {
                    self.notice(i, error, active && p.loading, cx)
                } else {
                    let list = uniform_list(
                        ("column", (i << 8) + n),
                        rows.len(),
                        cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                            range.map(|j| app.line_at(i, n, j, cx)).collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(scroll)
                    .py(px(4.))
                    .size_full();
                    self.scrolled(("column-bar", n), list, scroll, cx)
                };
                drag::target(div().id(("place", n)), path, cx)
                    .w(px((WIDTH * self.settings.zoom.max(1.0)).round()))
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
                            app.current().enter(n);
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
                            app.current().enter(n);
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
                .children(columns),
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
}
