//! Several rows of the sidebar chosen at once, with ⌘ and ⇧ as in a list. A
//! click alone goes somewhere, so what is chosen is forgotten with that.
use super::*;
use context::Choices;
use platform::{Mark, tags};

/// A row of the sidebar that something can be done to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Side {
    Place(PathBuf),
    /// A project, by its repository.
    Project(PathBuf),
    /// One of its checkouts.
    Tree(PathBuf),
}
#[derive(Default)]
pub(super) struct Marks {
    rows: Vec<Side>,
    /// What ⇧ goes on from.
    anchor: Option<Side>,
    /// The tab and the folder in it, as going elsewhere ends it.
    here: (usize, PathBuf, bool),
}
/// What is chosen after a click on `on` with ⌘ or ⇧, and what ⇧ goes on from.
fn choose(
    rows: &[Side],
    mut chosen: Vec<Side>,
    anchor: Option<Side>,
    on: &Side,
    toggles: bool,
    extends: bool,
) -> (Vec<Side>, Option<Side>) {
    let at = |side: &Side| rows.iter().position(|r| r == side);
    let Some(to) = at(on) else {
        return (chosen, anchor);
    };
    let anchor = if extends {
        let from = anchor.as_ref().and_then(at).unwrap_or(to);
        if !toggles {
            chosen.clear()
        }
        chosen.extend_from_slice(&rows[from.min(to)..=from.max(to)]);
        rows[from].clone()
    } else {
        match chosen.iter().position(|side| side == on) {
            Some(n) => drop(chosen.remove(n)),
            None => chosen.push(on.clone()),
        }
        on.clone()
    };
    // In the order they are on show, each once.
    let chosen = rows.iter().filter(|r| chosen.contains(r)).cloned().collect();
    (chosen, Some(anchor))
}
impl Layout {
    /// Put several in front of another one, in the order they have.
    pub(super) fn drop_all(&mut self, paths: Vec<PathBuf>, section: u64, before: Option<&Path>) {
        let items = self.section(section).map_or(&[][..], |s| &s.items);
        // In front of one that goes along is in front of the next that stays.
        let before = before
            .and_then(|before| items.iter().position(|p| p.path == before))
            .and_then(|at| items[at..].iter().find(|p| !paths.contains(&p.path)))
            .map(|p| p.path.clone());
        self.place(paths, section, before.as_deref())
    }
}
impl Browser {
    fn here(&self) -> (usize, PathBuf, bool) {
        let p = self.pane();
        (self.tabs.index, p.path().to_owned(), p.find.projects)
    }
    /// Those that can be clicked now, from top to bottom.
    fn side_rows(&self) -> Vec<Side> {
        let mut rows = vec![];
        let open = |s: &&Section| !s.hidden && !s.collapsed;
        for s in self.settings.layout.sections.iter().filter(open) {
            if s.id == PROJECTS {
                rows.extend(self.project_rows())
            } else {
                rows.extend(self.shown_in(s).into_iter().map(|p| Side::Place(p.path)))
            }
        }
        rows
    }
    /// Without anything chosen, a row is lit where one is.
    pub(crate) fn is_lit(&self, side: &Side, current: bool) -> bool {
        let marks = &self.custom.marks;
        if marks.rows.is_empty() || marks.here != self.here() {
            return current;
        }
        marks.rows.contains(side)
    }
    /// Several rows that are chosen, or nothing.
    pub fn marked(&self) -> Vec<Side> {
        let marks = &self.custom.marks;
        if marks.rows.is_empty() || marks.here != self.here() {
            return vec![];
        }
        let mut rows = self.side_rows();
        rows.retain(|r| marks.rows.contains(r));
        rows
    }
    /// The others that something done to this row is about too.
    fn marked_with(&self, side: &Side) -> Option<Vec<Side>> {
        let rows = self.marked();
        (rows.len() > 1 && rows.contains(side)).then_some(rows)
    }
    pub fn forget_marks(&mut self, cx: &mut Cx) -> bool {
        let marked = !self.marked().is_empty();
        self.custom.marks = Marks::default();
        if marked {
            cx.notify()
        }
        marked
    }
    /// A click on a row. Whether it only chose it.
    pub(crate) fn mark_side(&mut self, side: &Side, m: Modifiers, cx: &mut Cx) -> bool {
        if !m.platform && !m.shift {
            self.forget_marks(cx);
            return false;
        }
        let rows = self.side_rows();
        let mut chosen = self.marked();
        let mut anchor = self.custom.marks.anchor.take();
        if chosen.is_empty() {
            // The row that is lit counts as chosen, as it looks like that.
            let base = self.pane().base();
            let project = self.current_project();
            let lit = |r: &&Side| match r {
                Side::Place(path) => !self.pane().find.projects && path == base,
                _ => Some(*r) == project.as_ref(),
            };
            let same = |r: &&Side| std::mem::discriminant(*r) == std::mem::discriminant(side);
            let mut all = rows.iter().filter(lit);
            anchor = all.clone().find(same).or_else(|| all.next()).cloned();
            chosen.extend(anchor.clone())
        }
        let (rows, anchor) = choose(&rows, chosen, anchor, side, m.platform, m.shift);
        self.custom.marks = Marks {
            rows,
            anchor,
            here: self.here(),
        };
        cx.notify();
        true
    }
    /// A right click on one of several is about all of them. On another row it
    /// is about that one alone.
    pub(crate) fn marks_menu(&mut self, side: &Side, w: &Window, cx: &mut Cx) -> bool {
        let Some(rows) = self.marked_with(side) else {
            self.forget_marks(cx);
            return false;
        };
        let mut m = Choices::default();
        self.marks_lines(&mut m, rows);
        m.open(w, cx);
        true
    }
    /// What can be done to all of them.
    fn marks_lines(&self, m: &mut Choices, rows: Vec<Side>) {
        let l = &self.settings.layout;
        let (mut places, mut projects, mut roots) = (vec![], vec![], vec![]);
        for row in &rows {
            match row {
                Side::Place(path) => {
                    places.push(path.clone());
                    roots.push(path.clone())
                }
                Side::Project(id) => {
                    projects.push(id.clone());
                    roots.extend(self.project_root(id))
                }
                Side::Tree(root) => roots.push(root.clone()),
            }
        }
        // A project and its checkout can be the same folder.
        let mut seen = HashSet::new();
        roots.retain(|root| seen.insert(root.clone()));
        m.line(locale::count(rows.len()), false, None, None, |_, _, _| {}).rule();
        if !roots.is_empty() {
            let [tabs, terminal, editor] = [roots.clone(), roots.clone(), roots.clone()];
            m.add(tr("Open in New Tabs"), |app, _, cx| app.new_tabs(tabs, cx));
            m.add(tr("Open in Terminal"), |app, _, _| {
                terminal.into_iter().for_each(|dir| app.project_terminal(dir))
            });
            if places.is_empty() {
                m.add(tr("Open in Editor"), |app, _, _| app.project_editor(editor));
            }
            let lines: Vec<_> = roots.iter().map(|p| p.display().to_string()).collect();
            m.add(tr("Copy Paths"), move |app, _, cx| {
                app.copy_text(lines.join("\n"), cx)
            });
        }
        let disks = &self.custom.disks;
        let ejects = |p: &PathBuf| disks.iter().any(|d| d.path == *p && d.ejectable);
        if places.len() == rows.len() {
            if places.iter().all(ejects) {
                let disks = places.clone();
                m.add(tr("Eject"), |app, _, cx| {
                    disks.into_iter().for_each(|disk| app.eject(disk, cx))
                });
            }
            m.rule();
            self.marked_places(m, l, places)
        } else if projects.len() == rows.len() {
            m.rule();
            self.marked_projects(m, projects)
        }
    }
    fn marked_places(&self, m: &mut Choices, l: &Layout, places: Vec<PathBuf>) {
        // Most Used fills itself: what is there is in no section yet.
        let section = |path: &PathBuf| {
            let within = |s: &&Section| s.items.iter().any(|p| p.path == *path && !p.hidden);
            l.sections.iter().find(within).map(|s| s.id)
        };
        let homes: Vec<_> = places.iter().map(section).collect();
        if homes.iter().all(Option::is_some) {
            m.sub(tr("Color"), |m| {
                for id in std::iter::once(0).chain(tags::ORDER) {
                    let title = if id == 0 { "Accent Color" } else { tags::NAMES[id] };
                    let dot = (id > 0).then(|| Mark::Dot(tags::COLORS[id]));
                    let all = places.iter().all(|p| l.item(p).is_some_and(|p| p.color == id));
                    let paths = places.clone();
                    m.line(tr(title), true, Some(all), dot, move |app, _, cx| {
                        app.layout_edit(cx, |l| {
                            for path in &paths {
                                if let Some(place) = l.item_mut(path) {
                                    place.color = id
                                }
                            }
                        })
                    });
                }
            });
        }
        m.sub(tr("Move To"), |m| {
            for s in &l.sections {
                let there = homes.iter().all(|home| *home == Some(s.id));
                if !there && !matches!(s.id, MOST_USED | PROJECTS) {
                    let (to, paths) = (s.id, places.clone());
                    m.add(s.title(), move |app, _, cx| {
                        app.layout_edit(cx, |l| l.place(paths, to, None))
                    });
                }
            }
        });
        m.rule();
        m.add(tr("Remove from Sidebar"), move |app, _, cx| {
            app.layout_edit(cx, |l| {
                for (path, home) in places.into_iter().zip(homes) {
                    match home {
                        Some(id) => l.remove(&places::Selection::place(id, &path)),
                        None => drop(l.excluded.insert(path)),
                    }
                }
            })
        });
    }
    /// One of several was dragged: they all go, and land together.
    pub(super) fn drop_marked(&mut self, path: &Path, section: u64, before: Option<&Path>, cx: &mut Cx) -> bool {
        let Some(rows) = self.marked_with(&Side::Place(path.to_owned())) else {
            return false;
        };
        let places = rows.into_iter().filter_map(|row| match row {
            Side::Place(path) => Some(path),
            _ => None,
        });
        let places = places.collect();
        self.layout_edit(cx, |l| l.drop_all(places, section, before));
        true
    }
    /// How many places go along with one that is dragged.
    pub(super) fn dragged_along(&self, path: &Path) -> usize {
        let rows = self.marked_with(&Side::Place(path.to_owned())).unwrap_or_default();
        rows.iter().filter(|row| matches!(row, Side::Place(_))).count()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sides(names: &str) -> Vec<Side> {
        names.chars().map(|c| Side::Place(format!("/{c}").into())).collect()
    }
    #[::core::prelude::v1::test]
    fn command_picks_single_rows_and_shift_all_between() {
        let rows = sides("abcdef");
        let mut now = (vec![], None);
        for (on, toggles, extends, expected) in [
            ("b", true, false, "b"),
            ("e", true, false, "be"),
            ("b", true, false, "e"),
            // From where the last click was, in either direction.
            ("d", false, true, "bcd"),
            ("a", false, true, "ab"),
            ("e", true, false, "abe"),
            ("f", true, true, "abef"),
            ("c", false, true, "cde"),
        ] {
            now = choose(&rows, now.0, now.1, &sides(on)[0], toggles, extends);
            assert_eq!(now.0, sides(expected), "{on}");
        }
        // Without a place to go on from it is the row alone.
        assert_eq!(choose(&rows, vec![], None, &rows[2], false, true).0, sides("c"));
        assert_eq!(choose(&rows, sides("a"), None, &sides("x")[0], true, false).0, sides("a"));
    }
    #[::core::prelude::v1::test]
    fn several_places_land_together() {
        let mut l = Layout::default();
        let paths = |names: &str| names.chars().map(|c| PathBuf::from(format!("/{c}"))).collect::<Vec<_>>();
        l.section_mut(FAVORITES).unwrap().items.clear();
        l.place(paths("abcde"), FAVORITES, None);
        let order = |l: &Layout| {
            let items = &l.section(FAVORITES).unwrap().items;
            items.iter().map(|p| p.path.clone()).collect::<Vec<_>>()
        };
        l.drop_all(paths("ad"), FAVORITES, Some(Path::new("/c")));
        assert_eq!(order(&l), paths("badce"));
        // In front of one of themselves.
        l.drop_all(paths("bd"), FAVORITES, Some(Path::new("/d")));
        assert_eq!(order(&l), paths("abdce"));
        l.drop_all(paths("ab"), FAVORITES, None);
        assert_eq!(order(&l), paths("dceab"));
    }
}
