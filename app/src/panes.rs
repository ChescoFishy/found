//! Two panes next to each other: which one has the keyboard, what one shows
//! because of the other, and what is not the same in their two folders.
use super::*;
use found_core::listing::Entry;
use locale::{count, trf};
use theme::look;
use view::{row, symbol};

/// Copying does not keep dates finer than some disks can.
const SAME_TIME: i64 = 2000;

/// How a file compares with the one of its name in the other pane.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Only,
    Newer,
    Older,
    /// As old as the other one, but of another size, or not even a file.
    Other,
}
impl Mark {
    fn symbol(self) -> &'static str {
        match self {
            Mark::Only => "plus",
            Mark::Newer => "arrow.up",
            Mark::Older => "arrow.down",
            Mark::Other => "notequal",
        }
    }
    fn words(self) -> String {
        match self {
            Mark::Only => tr("Only here"),
            Mark::Newer => tr("Newer than in the other pane"),
            Mark::Older => tr("Older than in the other pane"),
            Mark::Other => tr("Not the same as in the other pane"),
        }
    }
}
type Marks = HashMap<PathBuf, Mark>;
type Counts = [usize; 4];
fn counted(marks: &Marks) -> Counts {
    let mut n = [0; 4];
    marks.values().for_each(|m| n[*m as usize] += 1);
    n
}
/// The listings a comparison is of.
type Stamp = [(u64, PathBuf); 2];
#[derive(Default)]
pub struct Compare {
    pub on: bool,
    of: Option<Stamp>,
    marks: [Marks; 2],
    /// How many of each mark, once there is an answer: not counted to draw.
    counts: Option<[Counts; 2]>,
    /// The marks are of the listings in `of`. Until then they are only shown.
    done: bool,
    task: Option<Task<()>>,
}
fn stamp(a: &Pane, b: &Pane) -> Stamp {
    [a, b].map(|p| (p.revision, p.path().to_owned()))
}
/// What is directly inside `a`, against what is inside `b`. Nothing is read
/// for it: a folder that is in both may still have other things in it.
fn marks(a: (&Path, &[Entry]), b: (&Path, &[Entry]), hidden: bool) -> [Marks; 2] {
    let here = |(folder, rows): (&Path, &'_ [Entry])| -> Vec<usize> {
        let mut all = 0..rows.len();
        all.by_ref()
            .filter(|i| rows[*i].path.parent() == Some(folder))
            .filter(|i| hidden || !rows[*i].is_hidden)
            .collect()
    };
    let theirs: HashMap<&str, &Entry> = here(b)
        .into_iter()
        .map(|i| (b.1[i].name.as_str(), &b.1[i]))
        .collect();
    let mut both: HashSet<&str> = HashSet::new();
    let mut all = [Marks::new(), Marks::new()];
    for e in here(a).into_iter().map(|i| &a.1[i]) {
        let Some(other) = theirs.get(e.name.as_str()) else {
            all[0].insert(e.path.clone(), Mark::Only);
            continue;
        };
        both.insert(&e.name);
        let known = e.modified != i64::MIN && other.modified != i64::MIN;
        let [mine, its] = match (e.is_dir, other.is_dir) {
            (true, true) => continue,
            (false, false) if known && e.modified.saturating_sub(other.modified) > SAME_TIME => {
                [Mark::Newer, Mark::Older]
            }
            (false, false) if known && other.modified.saturating_sub(e.modified) > SAME_TIME => {
                [Mark::Older, Mark::Newer]
            }
            (false, false) if e.size == other.size => continue,
            _ => [Mark::Other; 2],
        };
        all[0].insert(e.path.clone(), mine);
        all[1].insert(other.path.clone(), its);
    }
    let rest = theirs.values().filter(|e| !both.contains(e.name.as_str()));
    all[1].extend(rest.map(|e| (e.path.clone(), Mark::Only)));
    all
}
impl Browser {
    /// Called before drawing: compares again once one of the folders changed.
    pub fn compare(&mut self, cx: &mut Cx) {
        if self.panes.len() < 2 {
            self.compare.on = false
        }
        if !self.compare.on {
            if self.compare.of.take().is_some() {
                self.compare = Compare::default()
            }
            return;
        }
        let [a, b] = &self.panes[..] else { return };
        let quiet = |p: &Pane| !p.searching() && p.error.is_none();
        let ready = |p: &Pane| quiet(p) && !p.loading;
        let of = stamp(a, b);
        if self.compare.of.as_ref() == Some(&of) {
            return;
        }
        // When a folder is only read again its marks stay until there are new
        // ones, so that they don't blink. Those of another folder are wrong.
        let old = self.compare.of.as_ref();
        let moved = old.is_some_and(|old| (0..2).any(|i| old[i].1 != of[i].1));
        if moved || !ready(a) || !ready(b) {
            self.compare.done = false;
            // The results of a search are from anywhere.
            if moved || !quiet(a) || !quiet(b) {
                self.compare.marks = Default::default();
                self.compare.counts = None
            }
        }
        if !ready(a) || !ready(b) {
            return;
        }
        let rows = [a.rows.clone(), b.rows.clone()];
        let hidden = a.hidden == b.hidden;
        let [(_, first), (_, second)] = of.clone();
        self.compare.of = Some(of);
        self.compare.done = false;
        let work = cx.background_executor().spawn(async move {
            let marks = marks((&first, &rows[0]), (&second, &rows[1]), hidden);
            let counts = [counted(&marks[0]), counted(&marks[1])];
            (marks, counts)
        });
        // In place of the one before, which is about other files.
        self.compare.task = Some(cx.spawn(async move |this, cx| {
            let (marks, counts) = work.await;
            let _ = this.update(cx, |app, cx| {
                app.compare.marks = marks;
                app.compare.counts = Some(counts);
                app.compare.done = true;
                cx.notify()
            });
        }));
    }
    /// Whether the marks are of what the folders have in them now. Something
    /// is chosen by them only then, as what is chosen is copied or deleted.
    fn is_compared(&self) -> bool {
        let [a, b] = &self.panes[..] else {
            return false;
        };
        let current = self.compare.of.as_ref() == Some(&stamp(a, b));
        self.compare.done && current && !a.loading && !b.loading
    }
    pub fn compares(&self, i: usize) -> bool {
        let quiet = self.panes.iter().all(|p| !p.searching());
        let known = self.compare.counts.is_some() && self.panes.len() == 2;
        self.compare.on && known && quiet && self.panes[i].error.is_none()
    }
    fn counts(&self, i: usize) -> Counts {
        self.compare.counts.map_or([0; 4], |c| c[i])
    }
    /// "3 only here · 2 differ", or with their marks where the path needs the room.
    pub fn compared(&self, i: usize) -> String {
        let [only, newer, older, other] = self.counts(i);
        let other = newer + older + other;
        // Some themes give it a line of its own.
        let tight = self.panes[i].width < bar::NARROW && look().theme.chrome.status_height == 0.;
        if tight && only + other > 0 {
            let said = [(only, '+'), (other, '≠')].into_iter();
            let said = said.filter(|(n, _)| *n > 0);
            let said: Vec<_> = said.map(|(n, mark)| format!("{mark}{n}")).collect();
            return said.join("  ");
        }
        let said = [
            (only > 0).then(|| trf("%@ only here", &[&only])),
            (other > 0).then(|| trf("%@ differ", &[&other])),
        ];
        let said: Vec<_> = said.into_iter().flatten().collect();
        if said.is_empty() {
            tr("No differences")
        } else {
            said.join(" · ")
        }
    }
    /// What would bring the other folder up to date.
    fn to_copy(&self) -> impl Iterator<Item = &PathBuf> {
        let marks = self.compare.marks[self.active].iter();
        marks
            .filter(|(_, m)| **m != Mark::Older)
            .map(|(path, _)| path)
    }
    pub fn has_differences(&self) -> bool {
        self.has_differences_in(self.active)
    }
    pub fn has_differences_in(&self, i: usize) -> bool {
        let [only, newer, _, other] = self.counts(i);
        self.is_compared() && self.compares(i) && only + newer + other > 0
    }
    pub fn mark_of(&self, i: usize, path: &Path, chosen: bool) -> Option<Stateful<Div>> {
        if !self.compares(i) {
            return None;
        }
        let t = look();
        let mark = *self.compare.marks[i].get(path)?;
        let ink = match mark {
            _ if chosen => t.chosen,
            Mark::Older => t.soft,
            _ => t.accent_text,
        };
        Some(
            row()
                .id("mark")
                .role(Role::Image)
                .aria_label(mark.words())
                .flex_shrink_0()
                .child(symbol(mark.symbol(), 9., ink))
                .tooltip(view::tip(mark.words())),
        )
    }
    /// The other pane, with the keyboard staying where it is.
    fn show_beside(&mut self, path: PathBuf, w: &mut Window, cx: &mut Cx) {
        self.leave_field(w, cx);
        let here = self.active;
        if self.panes.len() == 2 {
            self.active = 1 - here;
            self.go(path, cx);
            self.active = here;
        } else {
            self.panes.push(Pane::new(path));
            self.load(1, cx);
        }
        self.persist(cx);
        cx.notify()
    }
    pub fn pane_action(&mut self, cmd: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let two = self.panes.len() == 2;
        match cmd {
            "Switch Pane" if two => {
                self.leave_field(w, cx);
                self.activate(1 - self.active, cx);
                self.persist(cx)
            }
            "Swap Panes" if two => {
                self.leave_field(w, cx);
                self.panes.swap(0, 1);
                self.active = 1 - self.active;
                self.split = 1. - self.split;
                for p in &mut self.panes {
                    // They only change places.
                    p.heading = theme::Heading::Elsewhere
                }
                self.active_slider = None;
                self.compare.of = None;
                self.compare.marks.swap(0, 1);
                self.compare.counts = self.compare.counts.map(|[a, b]| [b, a]);
                self.persist(cx)
            }
            "Same Folder in Other Pane" => {
                let path = self.pane().path().to_owned();
                self.show_beside(path, w, cx)
            }
            "Open in Other Pane" => {
                let p = self.pane();
                let folder = p.chosen().find(|e| archive::leads_in(e));
                if let Some(path) = folder.map(|e| e.path.clone()) {
                    self.show_beside(path, w, cx)
                }
            }
            "Compare Panes" if two => self.compare.on = !self.compare.on,
            "Select Differences" if two && !self.has_differences() => w.play_system_bell(),
            "Select Differences" if two => {
                let all: HashSet<_> = self.to_copy().cloned().collect();
                let p = self.current();
                p.cursor = p.rows.iter().position(|e| all.contains(&e.path));
                p.anchor = p.cursor;
                p.selected = all.into();
                p.reveal = false;
                if let Some(first) = p.cursor {
                    // Leave room below for the rest of the selection.
                    p.scroll
                        .scroll_to_item(first / p.columns.max(1), ScrollStrategy::Top);
                } else {
                    w.play_system_bell()
                }
                self.follow(cx)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    pub fn compared_words(&self, i: usize) -> String {
        let n = self.counts(i);
        let kinds = [Mark::Only, Mark::Newer, Mark::Older, Mark::Other];
        let lines = kinds.iter().zip(n).filter(|(_, n)| *n > 0);
        let mut lines: Vec<_> = lines
            .map(|(m, n)| format!("{}: {}", m.words(), count(n)))
            .collect();
        lines.push(tr("By name, date and size. Folders are not opened."));
        if n[0] + n[1] + n[3] > 0 {
            lines.push(tr("Click to select what is only here or newer"))
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn a_comparison_goes_by_name_date_and_size() {
        let dir = std::env::temp_dir().join(format!("found-compare-{}", std::process::id()));
        let [a, b] = ["a", "b"].map(|n| dir.join(n));
        for folder in [&a, &b] {
            std::fs::create_dir_all(folder.join("both")).unwrap()
        }
        let write = |to: PathBuf, text: &str, age: u64| {
            std::fs::write(&to, text).unwrap();
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 - age);
            let file = std::fs::File::options().write(true).open(to).unwrap();
            file.set_modified(time).unwrap()
        };
        write(a.join("same"), "x", 5);
        write(b.join("same"), "y", 6);
        write(a.join("new"), "x", 0);
        write(b.join("new"), "x", 60);
        write(a.join("long"), "xx", 0);
        write(b.join("long"), "x", 0);
        write(a.join("mine"), "x", 0);
        write(b.join("yours"), "x", 0);
        write(b.join("both/inside"), "x", 0);
        write(a.join(".quiet"), "x", 0);
        let list = |p: &Path| {
            let order = settings::Options::default().order();
            found_core::listing::list(p, true, order).unwrap()
        };
        let mut rows = [list(&a), list(&b)];
        // A folder opened in the list brings files from further down.
        let more = list(&b.join("both"));
        rows[1].extend(more);
        let said = |m: &Marks| {
            let mut all: Vec<_> = m.iter().map(|(p, m)| (name(p), *m)).collect();
            all.sort_by(|a, b| a.0.cmp(&b.0));
            all
        };
        let named = |all: &[(&str, Mark)]| -> Vec<(String, Mark)> {
            all.iter().map(|(n, m)| (n.to_string(), *m)).collect()
        };
        let [ours, theirs] = marks((&a, &rows[0]), (&b, &rows[1]), false);
        std::fs::remove_dir_all(dir).unwrap();
        use Mark::*;
        assert_eq!(
            said(&ours),
            named(&[("long", Other), ("mine", Only), ("new", Newer)])
        );
        assert_eq!(
            said(&theirs),
            named(&[("long", Other), ("new", Older), ("yours", Only)])
        );
    }
    #[::core::prelude::v1::test]
    fn undated_archive_entries_do_not_overflow_or_invert_newer() {
        let dir = PathBuf::from("/tmp/found-panes-undated");
        let make = |name: &str, modified: i64, size: u64| {
            let mut e = Entry::made(dir.join(name), name.into(), false, Some(size));
            e.modified = modified;
            e
        };
        let a = [make("same.txt", i64::MIN, 10), make("diff.txt", i64::MIN, 10)];
        let b = [
            make("same.txt", 1_700_000_000_000, 10),
            make("diff.txt", 1_700_000_000_000, 20),
        ];
        let [ours, theirs] = marks((&dir, &a), (&dir, &b), false);
        assert_eq!(ours.get(&dir.join("same.txt")), None);
        assert_eq!(ours.get(&dir.join("diff.txt")), Some(&Mark::Other));
        assert_eq!(theirs.get(&dir.join("diff.txt")), Some(&Mark::Other));
    }
}
