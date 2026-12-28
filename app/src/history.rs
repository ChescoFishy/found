//! Where a pane has been, and how each place looked when it was left: what was
//! chosen, how far it was scrolled, what was open and what was searched for.
//! Going back, and coming back to a tab, puts all of that where it was.
use super::*;
use serde::{Deserialize, Serialize};

/// Longer ones are not kept: nobody goes back further than this.
const MOST: usize = 200;
/// Of more than these only the one the keyboard is on is chosen again.
const CHOSEN: usize = 1000;

/// Saved as its path alone. How it looked is only known until Found quits.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(from = "PathBuf", into = "PathBuf")]
struct Stop {
    path: PathBuf,
    seen: Option<Arc<Seen>>,
}
impl From<PathBuf> for Stop {
    fn from(path: PathBuf) -> Self {
        Self { path, seen: None }
    }
}
impl From<Stop> for PathBuf {
    fn from(stop: Stop) -> Self {
        stop.path
    }
}
impl Stop {
    /// The list of projects, and not the folder it was opened over.
    fn is_projects(&self) -> bool {
        self.seen.as_ref().is_some_and(|s| s.projects)
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub struct History {
    pub path: PathBuf,
    back: Vec<Stop>,
    forward: Vec<Stop>,
    /// How `path` looks, for a moment when no pane shows it.
    #[serde(skip)]
    pub here: Option<Arc<Seen>>,
}
#[derive(Deserialize)]
struct Saved {
    path: PathBuf,
    #[serde(default)]
    back: Vec<Stop>,
    #[serde(default)]
    forward: Vec<Stop>,
}
impl From<Saved> for History {
    fn from(Saved { path, mut back, mut forward }: Saved) -> Self {
        // The list of projects is saved as the folder below it, which is the
        // stop beside it already. Going from one to the other would do nothing.
        for stops in [&mut back, &mut forward] {
            stops.dedup_by(|a, b| a.path == b.path);
            if stops.last().is_some_and(|s| s.path == path) {
                stops.pop();
            }
        }
        Self { path, back, forward, here: None }
    }
}
impl History {
    pub fn can(&self, forward: bool) -> bool {
        !if forward { &self.forward } else { &self.back }.is_empty()
    }
    /// Where back or forward leads, the nearest first.
    pub fn along(&self, forward: bool) -> impl Iterator<Item = &PathBuf> {
        let stops = if forward { &self.forward } else { &self.back };
        stops.iter().rev().map(|s| &s.path)
    }
    /// Which of those are the list of projects.
    pub fn projects_along(&self, forward: bool) -> impl Iterator<Item = bool> {
        let stops = if forward { &self.forward } else { &self.back };
        stops.iter().rev().map(Stop::is_projects)
    }
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            ..Default::default()
        }
    }
    fn leave(&mut self, to: PathBuf) -> Stop {
        Stop {
            path: std::mem::replace(&mut self.path, to),
            seen: self.here.take(),
        }
    }
    pub fn visit(&mut self, to: PathBuf) {
        // Projects are listed over a folder, which can be the one to go to.
        if to != self.path || self.here.as_ref().is_some_and(|s| s.projects) {
            self.move_on(to)
        }
    }
    /// The list of projects comes in over the folder on show.
    pub fn visit_projects(&mut self) {
        self.move_on(self.path.clone())
    }
    fn move_on(&mut self, to: PathBuf) {
        let stop = self.leave(to);
        self.back.push(stop);
        self.forward.clear();
        if self.back.len() > MOST {
            self.back.remove(0);
        }
    }
    /// Whether the folder on show moved. How it looked is about old paths.
    pub fn follow(&mut self, moves: &load::Moves) -> bool {
        // A saved column view is filed under its first folder. The
        // folder one went into can move independently of that one.
        fn shown<'a>(path: &'a Path, seen: &'a Option<Arc<Seen>>) -> &'a Path {
            seen.as_ref()
                .filter(|s| !s.columns.is_empty())
                .map_or(path, |s| &s.folder)
        }
        for stops in [&mut self.back, &mut self.forward] {
            stops.retain_mut(|stop| {
                if stop.is_projects() {
                    // They are listed whatever happens to the folder below.
                    if let Some(to) = moves.folder(&stop.path) {
                        (stop.path, stop.seen) = (to, Some(Seen::projects()));
                    }
                    return true;
                }
                let path = shown(&stop.path, &stop.seen);
                if let Some(to) = moves.place(path) {
                    (stop.path, stop.seen) = (to, None);
                    true
                } else {
                    moves.removed(path).is_none()
                }
            });
        }
        let Some(to) = moves.folder(shown(&self.path, &self.here)) else {
            return false;
        };
        (self.path, self.here) = (to, None);
        true
    }
    pub fn step(&mut self, forward: bool) -> bool {
        let next = if forward {
            self.forward.pop()
        } else {
            self.back.pop()
        };
        let Some(next) = next else { return false };
        let stop = self.leave(next.path);
        self.here = next.seen;
        if forward {
            self.back.push(stop)
        } else {
            self.forward.push(stop)
        }
        true
    }
}

/// How a pane looked. Files are kept by their path, so whatever came or went
/// meanwhile, it is about the same ones.
#[derive(Clone, Default)]
pub struct Seen {
    mode: usize,
    selected: HashSet<PathBuf>,
    cursor: Option<PathBuf>,
    top: Pixels,
    side: Pixels,
    expanded: HashSet<PathBuf>,
    /// The columns before the last: folder, what leads on, how far down.
    columns: Vec<(PathBuf, PathBuf, Pixels)>,
    /// The folder of the last column.
    pub folder: PathBuf,
    query: String,
    find: [bool; 3],
    pub projects: bool,
    /// How the folder was before that search.
    under: Option<Arc<Seen>>,
}
/// What to put back once the files are there, and the revision of the
/// selection until then: with another one somebody has chosen something else.
pub struct Return {
    seen: Arc<Seen>,
    revision: u64,
}
fn top(scroll: &UniformListScrollHandle) -> Pixels {
    scroll.0.borrow().base_handle.offset().y
}
fn scrolled_to(top: Pixels) -> UniformListScrollHandle {
    let scroll = UniformListScrollHandle::default();
    let handle = scroll.0.borrow().base_handle.clone();
    handle.set_offset(point(px(0.), top));
    scroll
}
impl Seen {
    fn projects() -> Arc<Self> {
        Arc::new(Self { projects: true, ..Default::default() })
    }
}
impl Pane {
    pub fn seen(&self) -> Arc<Seen> {
        // Left again before it was back.
        if let Some(back) = &self.back {
            return back.seen.clone();
        }
        let many = self.selected.len() > CHOSEN;
        let cursor = self.cursor.and_then(|j| self.rows.get(j));
        let cursor = cursor.map(|e| e.path.clone());
        Arc::new(Seen {
            mode: self.opts.mode,
            selected: if many {
                let one = cursor.iter().filter(|p| self.selected.contains(*p));
                one.cloned().collect()
            } else {
                self.selected.iter().cloned().collect()
            },
            cursor,
            top: top(&self.scroll),
            side: self.sideways.offset().x,
            expanded: self.expanded.clone(),
            columns: self
                .before
                .iter()
                .map(|l| (l.path.clone(), l.chosen.clone(), top(&l.scroll)))
                .collect(),
            folder: self.path().to_owned(),
            query: self.query.clone(),
            find: self.find.ways(),
            projects: self.find.projects,
            under: self.find.before(),
        })
    }
    /// Before the folder is read: what has to be known for that. `mode` is how
    /// the folder is shown now.
    pub fn come_back(&mut self, seen: Arc<Seen>, mode: usize) {
        if seen.projects || !seen.query.is_empty() {
            self.query = seen.query.clone();
            self.find = search::Find::again(seen.find, seen.under.clone());
            self.find.projects = seen.projects;
            if seen.projects {
                self.expanded = seen.expanded.clone()
            }
            self.selected.clear();
        } else if mode == 2 && !seen.columns.is_empty() {
            let columns = seen.columns.iter().cloned();
            self.before = columns
                .map(|(path, chosen, top)| columns::Level {
                    path,
                    chosen,
                    scroll: scrolled_to(top),
                    ..Default::default()
                })
                .collect();
            self.history.path = seen.folder.clone();
            self.selected.clear();
            self.across.scroll_to_item(self.before.len())
        } else if mode == 1 && seen.mode == 1 {
            self.expanded = seen.expanded.clone()
        }
        self.sideways.set_offset(point(seen.side, px(0.)));
        let revision = self.selected.revision;
        self.back = Some(Return { seen, revision })
    }
    /// The files are there: choose the same ones and scroll to where it was.
    pub fn settle(&mut self, index: &load::Index) {
        let Some(Return { seen, revision }) = self.back.take() else {
            return;
        };
        if self.selected.revision != revision {
            return;
        }
        let there = seen.selected.iter().filter(|p| index.contains_key(*p));
        let there: HashSet<_> = there.cloned().collect();
        if !there.is_empty() {
            self.selected = there.into();
            let place = seen.cursor.as_ref().and_then(|p| index.get(p));
            self.cursor = place.copied();
            self.anchor = self.cursor
        }
        if seen.mode == self.opts.mode {
            self.scroll = scrolled_to(seen.top);
            // Unless what is chosen is something else than it was.
            self.reveal &= self.selected.iter().any(|p| !seen.selected.contains(p))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(path: &str) -> History {
        History::at(path.into())
    }
    fn look(p: &History) -> Option<Pixels> {
        p.here.as_ref().map(|s| s.top)
    }
    fn seen(top: f32) -> Option<Arc<Seen>> {
        let top = px(top);
        Some(Arc::new(Seen {
            top,
            ..Default::default()
        }))
    }
    #[::core::prelude::v1::test]
    fn each_place_keeps_how_it_looked() {
        let mut h = at("/a");
        h.here = seen(1.);
        h.visit("/a/b".into());
        assert_eq!(look(&h), None);
        h.here = seen(2.);
        h.visit("/a/b/c".into());
        h.here = seen(3.);
        // Two at once: the one in between keeps its own.
        assert!(h.step(false) && h.step(false) && !h.step(false));
        assert_eq!(
            (h.path.as_path(), look(&h)),
            (Path::new("/a"), Some(px(1.)))
        );
        assert!(h.step(true));
        assert_eq!(look(&h), Some(px(2.)));
        assert!(h.step(true));
        assert_eq!(look(&h), Some(px(3.)));
        // The same place again is no step.
        h.visit("/a/b/c".into());
        assert_eq!(h.along(false).count(), 2);
    }
    #[::core::prelude::v1::test]
    fn history_follows_each_original_name_once() {
        let mut h = at("/a/child");
        h.visit("/b".into());
        h.visit("/c".into());
        h.step(false);
        let pairs = [("/a", "/b"), ("/b", "/a"), ("/c", "/C")].map(|(a, b)| (a.into(), b.into()));
        let moves = load::Moves::new(&pairs.into(), vec![]);
        assert!(h.follow(&moves));
        assert_eq!(h.path, Path::new("/a"));
        assert_eq!(h.along(false).next().unwrap(), Path::new("/b/child"));
        assert_eq!(h.along(true).next().unwrap(), Path::new("/C"));
    }
    #[::core::prelude::v1::test]
    fn projects_are_a_stop_like_any_folder() {
        let mut h = at("/a");
        h.visit_projects();
        h.here = Some(Seen::projects());
        // Even to open the folder they were listed over.
        h.visit("/a".into());
        assert_eq!(h.projects_along(false).collect::<Vec<_>>(), [true, false]);
        assert!(h.step(false) && h.here.as_ref().unwrap().projects);
        assert!(h.step(false) && h.here.is_none() && !h.can(false));
        assert!(h.step(true) && h.here.as_ref().unwrap().projects);
        // Nothing is left of the folder below, and they are still there.
        h.step(false);
        let gone = load::Moves::new(&vec![], vec!["/a".into()]);
        assert!(h.follow(&gone));
        assert!(h.step(true) && h.here.as_ref().unwrap().projects);
        assert_eq!(h.path, Path::new("/"));
    }
    #[::core::prelude::v1::test]
    fn projects_leave_no_empty_step_when_saved() {
        let mut h = at("/a");
        h.visit_projects();
        h.here = Some(Seen::projects());
        let again = |h: &History| -> History {
            serde_json::from_str(&serde_json::to_string(h).unwrap()).unwrap()
        };
        assert!(!again(&h).can(false));
        h.visit("/b".into());
        let saved = again(&h);
        assert_eq!(saved.along(false).collect::<Vec<_>>(), [Path::new("/a")]);
        h.step(false);
        h.step(false);
        let saved = again(&h);
        assert_eq!(saved.along(true).collect::<Vec<_>>(), [Path::new("/b")]);
    }
    #[::core::prelude::v1::test]
    fn it_is_saved_as_before() {
        let old = r#"{"path":"/a/b","back":["/","/a"],"forward":["/c"]}"#;
        let mut h: History = serde_json::from_str(old).unwrap();
        assert_eq!(h.along(false).next(), Some(&PathBuf::from("/a")));
        h.here = seen(1.);
        assert_eq!(serde_json::to_string(&h).unwrap(), old);
    }
    #[::core::prelude::v1::test]
    fn a_choice_made_meanwhile_is_left_alone() {
        let index: load::Index = [("/a/x".into(), 0), ("/a/y".into(), 1)].into();
        let seen = Arc::new(Seen {
            mode: 1,
            selected: ["/a/x".into(), "/a/gone".into()].into(),
            cursor: Some("/a/x".into()),
            top: px(-40.),
            ..Default::default()
        });
        let mut p = Pane::new("/a".into());
        p.opts.mode = 1;
        p.come_back(seen.clone(), 1);
        p.settle(&index);
        assert_eq!((p.selected.len(), p.cursor), (1, Some(0)));
        assert_eq!(top(&p.scroll), px(-40.));
        let mut p = Pane::new("/a".into());
        p.come_back(seen, 1);
        p.selected.insert("/a/y".into());
        p.settle(&index);
        assert!(p.selected.contains(Path::new("/a/y")) && p.selected.len() == 1);
    }
}
