//! Info about a project: its history as a map. It is moved like one, with the
//! fingers or by dragging, and tells more about what is clicked.
pub mod avatars;
mod changes;
mod graph;
mod log;
mod paint;
use super::*;
use context::Choices;
pub use graph::View;
use graph::{APART, CARD, Card, DOT, History, Plan, Scope, Sum, TOP};
use locale::trf;
use paint::{Palette, Trace};
use std::{cell::Cell, ops::Range, rc::Rc};
use theme::{look, over, part};
use ui::{UNCOMMITTED, brief, counted, told, worktree_name};
use view::*;

/// How large it can be drawn, and from where on the names can be read.
const ZOOM: std::ops::RangeInclusive<f32> = 0.2..=2.;
const READABLE: f32 = 0.7;
/// Commits whose changes are added up at a time, until something else is chosen.
const PART: usize = 60;
const LINE: f32 = 38.;
const PULSE: f32 = 0.44;

/// Kept by what they are, since the next plan has others in their places.
#[derive(Clone, PartialEq, Debug)]
enum Pick {
    Node(Box<str>),
    Edge(Box<str>, Box<str>),
}
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Node(usize),
    Edge(usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Camera {
    at: (f32, f32),
    zoom: f32,
}
impl Camera {
    // Blend screen coordinates so the anchor of a zoom never drifts.
    fn toward(self, end: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let zoom = mix(self.zoom, end.zoom);
        let axis = |a, b| mix(a * self.zoom, b * end.zoom) / zoom;
        Self {
            zoom,
            at: (axis(self.at.0, end.at.0), axis(self.at.1, end.at.1)),
        }
    }
}
struct Flight {
    from: Camera,
    to: Camera,
    since: Instant,
}

/// The commit flyout wing that unfolds to the right of a map edge's "commits" pill.
struct Wing {
    edge: usize,
    pinned: bool,
    pill_hovered: bool,
    card_hovered: bool,
    scroll: UniformListScrollHandle,
    close: Option<Task<()>>,
}

pub struct Map {
    /// The project, and what its branches were at.
    of: Option<(PathBuf, u64)>,
    root: PathBuf,
    history: Option<Arc<History>>,
    log: log::Log,
    working: changes::ChangesView,
    plan: Option<(View, Arc<Plan>)>,
    error: Option<String>,
    /// The place on the map in the upper left corner.
    at: (f32, f32),
    zoom: f32,
    placed: bool,
    room: Rc<Cell<Bounds<Pixels>>>,
    chosen: Option<Pick>,
    over: Option<Target>,
    wing: Option<Wing>,
    pulse: Option<Instant>,
    flight: Option<Flight>,
    sums: HashMap<Box<str>, Sum>,
    reading: Option<Task<()>>,
    adding: Option<Task<()>>,
    adding_leash: Option<archive::Leash>,
    /// How much room there was when what is chosen was last brought into view.
    looked: (f32, f32),
    scroll: UniformListScrollHandle,
}
impl Default for Map {
    fn default() -> Self {
        Self {
            of: None,
            root: PathBuf::new(),
            history: None,
            log: Default::default(),
            working: Default::default(),
            plan: None,
            error: None,
            at: (0., 0.),
            zoom: 1.,
            placed: false,
            room: Default::default(),
            chosen: None,
            over: None,
            wing: None,
            pulse: None,
            flight: None,
            sums: HashMap::new(),
            reading: None,
            adding: None,
            adding_leash: None,
            looked: (0., 0.),
            scroll: Default::default(),
        }
    }
}
impl Map {
    pub(crate) fn history_editor(&self) -> Option<&Entity<inspector::editor::TextEditor>> {
        self.log.editor.as_ref()
    }
    pub(crate) fn history_file_path(&self) -> Option<PathBuf> {
        self.log.selected_file_path(&self.root)
    }
    pub(crate) fn set_history_editor(
        &mut self,
        path: PathBuf,
        ed: Entity<inspector::editor::TextEditor>,
        sub: Subscription,
    ) {
        self.log.editor_path = Some(path);
        self.log.editor = Some(ed);
        self.log.editor_sub = Some(sub);
        self.log.saving = false;
    }
    pub(crate) fn clear_history_editor(&mut self) {
        self.log.clear_editor();
    }
    pub(crate) fn begin_history_save(&mut self) -> bool {
        if self.log.saving {
            return false;
        }
        self.log.saving = true;
        true
    }
    pub(crate) fn end_history_save(&mut self) {
        self.log.saving = false;
    }
    pub(crate) fn changes_editor(&self) -> Option<&Entity<inspector::editor::TextEditor>> {
        self.working.editor.as_ref()
    }
    pub(crate) fn changes_file_path(&self) -> Option<PathBuf> {
        self.working.selected_file_path(&self.root)
    }
    pub(crate) fn set_changes_editor(
        &mut self,
        path: PathBuf,
        ed: Entity<inspector::editor::TextEditor>,
        sub: Subscription,
    ) {
        self.working.editor_path = Some(path);
        self.working.editor = Some(ed);
        self.working.editor_sub = Some(sub);
        self.working.saving = false;
    }
    pub(crate) fn clear_changes_editor(&mut self) {
        self.working.clear_editor();
    }
    pub(crate) fn begin_changes_save(&mut self) -> bool {
        if self.working.saving {
            return false;
        }
        self.working.saving = true;
        true
    }
    pub(crate) fn end_changes_save(&mut self) {
        self.working.saving = false;
    }
    pub(crate) fn close_wing(&mut self) {
        self.wing = None;
    }
    pub(crate) fn stop_adding(&mut self) {
        self.adding = None;
        self.adding_leash = None;
    }
    fn hover(&mut self, target: Option<Target>, cx: &mut Cx) {
        let valid = target.filter(|t| {
            self.plan().is_some_and(|plan| match *t {
                Target::Node(n) => n < plan.nodes.len(),
                Target::Edge(e) => e < plan.edges.len(),
            })
        });
        if self.over != valid {
            self.over = valid;
            self.pulse = valid.map(|_| Instant::now());
            cx.notify();
        }
    }
    fn camera(&self) -> Camera {
        Camera {
            at: self.at,
            zoom: self.zoom,
        }
    }
    fn jump(&mut self, camera: Camera) {
        self.at = camera.at;
        self.zoom = camera.zoom;
    }
    fn interrupt(&mut self) {
        self.flight = None;
        self.over = None;
        self.pulse = None;
        self.wing = None;
    }
    /// Repeated button presses accumulate, even before the first zoom lands.
    fn navigate(&mut self, action: impl FnOnce(&mut Self)) {
        let from = self.camera();
        if let Some(flight) = self.flight.take() {
            self.jump(flight.to);
        }
        self.over = None;
        action(self);
        let to = self.camera();
        if theme::moves() && from != to {
            self.flight = Some(Flight {
                from,
                to,
                since: Instant::now(),
            });
            self.jump(from);
        }
    }
    fn advance(&mut self) {
        if let Some(flight) = &self.flight {
            let t = flight.since.elapsed().as_secs_f32() / 0.27;
            if t >= 1. || !theme::moves() {
                self.jump(flight.to);
                self.flight = None;
            } else {
                self.jump(flight.from.toward(flight.to, 1. - (1. - t).powi(3)));
            }
        }
        if !theme::moves()
            || self
                .pulse
                .is_some_and(|p| p.elapsed().as_secs_f32() >= PULSE)
        {
            self.pulse = None;
        }
    }
    fn size(&self) -> (f32, f32) {
        let room = self.room.get().size;
        (room.width.into(), room.height.into())
    }
    fn plan(&self) -> Option<&Arc<Plan>> {
        self.plan.as_ref().map(|(_, plan)| plan)
    }
    /// Where on the map something in the window is.
    fn under(&self, p: Point<Pixels>) -> (f32, f32) {
        let zoom = if self.zoom.is_finite() && self.zoom > 0. {
            self.zoom
        } else {
            1.
        };
        let p = p - self.room.get().origin;
        (
            self.at.0 + f32::from(p.x) / zoom,
            self.at.1 + f32::from(p.y) / zoom,
        )
    }
    /// Some of it always stays in sight.
    fn move_to(&mut self, x: f32, y: f32) {
        if !x.is_finite() || !y.is_finite() || !self.zoom.is_finite() || self.zoom <= 0. {
            return;
        }
        let Some(size) = self.plan().map(|p| p.size) else {
            return;
        };
        let room = self.size();
        let within = |at: f32, size: f32, room: f32| {
            let room = room / self.zoom;
            let lo = -room * 0.6;
            let hi = (size - room * 0.4).max(lo);
            at.clamp(lo, hi)
        };
        self.at = (within(x, size.0, room.0), within(y, size.1, room.1))
    }
    /// What is under `p` stays there.
    fn zoom_to(&mut self, zoom: f32, p: Point<Pixels>) {
        if !zoom.is_finite() || zoom <= 0. {
            return;
        }
        let held = self.under(p);
        self.zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
        let now = self.under(p);
        self.move_to(self.at.0 + held.0 - now.0, self.at.1 + held.1 - now.1)
    }
    /// As much as there is room for, without space that could show something.
    fn show(&mut self, zoom: f32, middle: (f32, f32)) {
        if !zoom.is_finite() || zoom <= 0. || !middle.0.is_finite() || !middle.1.is_finite() {
            return;
        }
        let Some(size) = self.plan().map(|p| p.size) else {
            return;
        };
        let room = self.size();
        self.zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
        let place = |middle: f32, size: f32, room: f32, start: bool| {
            let room = room / self.zoom;
            match size > room {
                true => (middle - room / 2.).clamp(0., size - room),
                // Below what floats over it, which does not get smaller.
                false if start => {
                    let top = (TOP - DOT - 39. / self.zoom).min(0.);
                    if self.fitting() >= self.zoom {
                        top.min((size - room) / 2.)
                    } else {
                        top
                    }
                }
                false => (size - room) / 2.,
            }
        };
        self.at = (
            place(middle.0, size.0, room.0, false),
            place(middle.1, size.1, room.1, true),
        )
    }
    fn fitting(&self) -> f32 {
        let (room, size) = (self.size(), self.plan().map_or((1., 1.), |p| p.size));
        (room.0 / size.0).min((room.1 - 40.) / size.1).min(1.)
    }
    /// The one the checkout is at.
    fn home(&self, branch: &str) -> Option<usize> {
        let nodes = &self.plan()?.nodes;
        let with =
            |found: &dyn Fn(&Card) -> bool| nodes.iter().position(|n| n.cards.iter().any(found));
        with(&|c| matches!(c, Card::Tree(root) if *root == self.root))
            .or_else(|| with(&|c| matches!(c, Card::Branch(name, true, _) if *name == *branch)))
            .or_else(|| with(&|c| matches!(c, Card::Branch(name, ..) if *name == *branch)))
            .or_else(|| nodes.iter().rposition(|n| !n.cards.is_empty()))
    }
    fn go_home(&mut self, branch: &str, zoom: f32) {
        let middle = self
            .home(branch)
            .and_then(|n| Some(self.plan()?.nodes[n].middle));
        self.show(zoom, middle.unwrap_or_default())
    }
    /// The room gets smaller when something is told about what was clicked.
    fn look_after(&mut self) {
        let room = self.size();
        if std::mem::replace(&mut self.looked, room) == room {
            return;
        }
        let Some(plan) = self.plan() else { return };
        let node = match &self.chosen {
            Some(Pick::Node(hash)) => plan.nodes.iter().find(|n| self.hash(n.commit) == *hash),
            _ => None,
        };
        let edge = self.chosen_edge().and_then(|n| plan.edges[n].points.last());
        let Some((x, y)) = node.map(|n| n.middle).or(edge.map(|p| (p.0, p.1 - 20.))) else {
            return;
        };
        let within = |at: f32, place: f32, room: f32, before: f32, after: f32| {
            let least = place + after - room / self.zoom;
            at.max(least).min(place - before)
        };
        let at = (
            within(self.at.0, x, room.0, CARD.0 / 2. + 8., CARD.0 / 2. + 8.),
            within(self.at.1, y, room.1, 70., 50.),
        );
        if self.at != at {
            self.navigate(|map| map.move_to(at.0, at.1))
        }
    }
    fn hash(&self, commit: u32) -> Box<str> {
        let history = self.history.as_ref();
        history.map_or_default(|h| h.commits[commit as usize].hash.clone())
    }
    fn pick_of(&self, edge: usize) -> Option<Pick> {
        let plan = self.plan()?;
        let edge = plan.edges.get(edge)?;
        let hash = |n: usize| self.hash(plan.nodes[n].commit);
        Some(Pick::Edge(hash(edge.from), hash(edge.to)))
    }
    /// The commits that are chosen, the newest first.
    fn picked(&self) -> Option<Vec<u32>> {
        let plan = self.plan()?;
        match self.chosen.as_ref()? {
            Pick::Node(hash) => {
                let mut commits = plan.nodes.iter().map(|n| n.commit);
                Some(vec![commits.find(|&c| self.hash(c) == *hash)?])
            }
            Pick::Edge(..) => {
                let edge = self.chosen_edge()?;
                Some(plan.edges[edge].commits.clone())
            }
        }
    }
    fn chosen_edge(&self) -> Option<usize> {
        let Pick::Edge(from, to) = self.chosen.as_ref()? else {
            return None;
        };
        let plan = self.plan()?;
        let history = self.history.as_ref()?;
        let hash = |n: usize| &history.commits[plan.nodes[n].commit as usize].hash;
        plan.edges
            .iter()
            .position(|e| hash(e.to) == to && hash(e.from) == from)
    }
    /// The same history seen another way: what was in the middle stays there.
    fn replan(&mut self, view: View) {
        let Some(history) = &self.history else { return };
        let plan = Arc::new(history.plan(view));
        if let Some((_, old)) = &self.plan
            && self.placed
        {
            let room = self.size();
            let middle = (
                self.at.0 + room.0 / self.zoom / 2.,
                self.at.1 + room.1 / self.zoom / 2.,
            );
            let now: HashMap<u32, (f32, f32)> =
                plan.nodes.iter().map(|n| (n.commit, n.middle)).collect();
            let off = |at: (f32, f32)| (at.0 - middle.0).hypot(at.1 - middle.1);
            let both = old.nodes.iter();
            let both = both.filter_map(|n| Some((n.middle, *now.get(&n.commit)?)));
            let nearest = both.min_by(|a, b| off(a.0).total_cmp(&off(b.0)));
            if let Some((before, now)) = nearest {
                self.at.0 += now.0 - before.0;
                self.at.1 += now.1 - before.1
            }
        }
        self.plan = Some((view, plan));
        self.interrupt();
        let (x, y) = self.at;
        if self.placed {
            self.move_to(x, y)
        }
        if self.picked().is_none() {
            self.chosen = None
        }
    }
}
/// Letting go where it was pressed. Otherwise the map was moved.
fn is_still(e: &ClickEvent) -> bool {
    match e {
        ClickEvent::Mouse(e) => {
            let way = e.up.position - e.down.position;
            f32::from(way.x).hypot(way.y.into()) < 4.
        }
        _ => true,
    }
}
fn commits(n: usize) -> String {
    counted(n, "1 commit", "%d commits")
}

impl Index {
    /// The main folder of a project is called like it.
    fn checkout_name(&self, root: &Path) -> String {
        match self.at(root) {
            Some((repo, _)) if repo.root() == root => self.prefs.title(repo),
            Some((repo, _)) => worktree_name(repo, root),
            None => name(root),
        }
    }
}
impl Browser {
    /// The checkout this pane shows a map of, if what it is about is one.
    fn mapped(&self, i: usize) -> Option<(&Repo, &Tree)> {
        let p = &self.panes[i];
        let path = match p.selected.len() {
            0 if !p.searching() && p.error.is_none() => p.path(),
            1 => p.selected.iter().next()?,
            _ => return None,
        };
        let (repo, tree) = self.projects.index.at(path)?;
        (tree.root == path && tree.available()).then_some((repo, tree))
    }
    /// Whether it is on show, and not what is in the folder.
    pub fn shows_map(&self, i: usize) -> bool {
        !self.projects.index.prefs.map_hidden && self.mapped(i).is_some()
    }
    /// Stop in-flight diff-tree batches for this pane's map.
    pub fn stop_map(&mut self, i: usize) {
        self.projects.maps[i].stop_adding();
    }
    /// Called while drawing, for each pane whose details are on show.
    pub fn chart(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        let tab = self.projects.index.prefs.project_tab();
        let history_mode = tab == ProjectTab::History;
        let changes_mode = tab == ProjectTab::Changes;
        if history_mode {
            self.history_motion(i, w);
            self.projects.maps[i].stop_adding();
        } else {
            self.restore_history(i);
        }
        if !changes_mode {
            self.restore_changes(i);
        }
        if !self.shows_map(i) {
            self.restore_history(i);
            self.restore_changes(i);
            self.projects.maps[i].stop_adding();
            return;
        }
        let Some((repo, tree)) = self.mapped(i) else {
            return;
        };
        let key = (repo.id.clone(), repo.refs);
        let root = tree.root.clone();
        let trees = repo.trees.iter().filter(|t| t.available());
        let trees: Vec<_> = trees.map(|t| (t.root.clone(), t.head.clone())).collect();
        let view = self.projects.index.prefs.map;
        let map = &mut self.projects.maps[i];
        if map.of.as_ref().is_none_or(|of| of.0 != key.0) {
            *map = Map {
                zoom: 1.,
                room: map.room.clone(),
                ..Default::default()
            }
        }
        if map.root != root {
            map.root = root.clone();
            map.log = Default::default();
            map.working.reset();
            map.interrupt();
            map.placed = false
        }
        if map.of.as_ref() != Some(&key) {
            map.of = Some(key.clone());
            let task = cx
                .background_executor()
                .spawn(async move { graph::read(&root, &trees) });
            map.reading = Some(cx.spawn(async move |this, cx| {
                let found = task.await;
                this.update(cx, |app, cx| {
                    let view = app.projects.index.prefs.map;
                    let in_map = app.projects.index.prefs.project_tab() == ProjectTab::Map;
                    let map = &mut app.projects.maps[i];
                    if map.of.as_ref() != Some(&key) {
                        return;
                    }
                    map.reading = None;
                    match found {
                        Ok(history) => {
                            map.error = None;
                            // The numbers of commits are other ones from here on.
                            let old = map.plan.take();
                            let old = old.zip(map.history.take());
                            let kept = old.and_then(|((_, plan), old)| {
                                let home = map.at;
                                let near = plan.nodes.iter().min_by(|a, b| {
                                    let off = |n: &graph::Node| {
                                        (n.middle.0 - home.0).hypot(n.middle.1 - home.1)
                                    };
                                    off(a).total_cmp(&off(b))
                                })?;
                                let hash = old.commits[near.commit as usize].hash.clone();
                                Some((hash, near.middle))
                            });
                            map.log.refresh();
                            map.history = Some(Arc::new(history));
                            if in_map {
                                map.replan(view);
                                if let Some((hash, before)) = kept
                                    && let Some(plan) = map.plan().cloned()
                                    && let Some(n) =
                                        plan.nodes.iter().find(|n| map.hash(n.commit) == hash)
                                {
                                    let (x, y) = map.at;
                                    map.move_to(
                                        x + n.middle.0 - before.0,
                                        y + n.middle.1 - before.1,
                                    )
                                }
                                app.add_up(i, cx)
                            }
                        }
                        Err(e) => {
                            map.plan = None;
                            map.error = Some(e);
                        }
                    }
                    cx.notify()
                })
                .ok();
            }))
        }
        if tab == ProjectTab::Map
            && map.history.is_some()
            && map.plan.as_ref().is_none_or(|(of, _)| *of != view)
        {
            map.replan(view);
            if map.chosen.is_some() {
                self.add_up(i, cx);
            }
        }
    }
    fn pick(&mut self, i: usize, what: Option<Pick>, cx: &mut Cx) {
        let map = &mut self.projects.maps[i];
        map.chosen = if map.chosen == what { None } else { what };
        map.pulse = map.chosen.as_ref().map(|_| Instant::now());
        map.scroll = Default::default();
        if !matches!(map.chosen, Some(Pick::Edge(..))) {
            map.close_wing();
        }
        self.add_up(i, cx);
        cx.notify()
    }
    fn open_wing(&mut self, i: usize, edge: usize, pinned: bool, pill_hovered: bool, cx: &mut Cx) {
        let map = &mut self.projects.maps[i];
        if map
            .plan()
            .is_none_or(|plan| edge >= plan.edges.len() || plan.edges[edge].commits.is_empty())
        {
            return;
        }
        let same = map.wing.as_ref().is_some_and(|w| w.edge == edge);
        if same {
            if let Some(w) = &mut map.wing {
                w.pinned |= pinned;
                w.pill_hovered |= pill_hovered;
                w.close = None;
            }
        } else {
            // Do not yank away a wing the user explicitly pinned unless they click another pill.
            if !pinned && map.wing.as_ref().is_some_and(|w| w.pinned) {
                return;
            }
            map.wing = Some(Wing {
                edge,
                pinned,
                pill_hovered,
                card_hovered: false,
                scroll: Default::default(),
                close: None,
            });
        }
        let hashes: Vec<Box<str>> = {
            let map = &self.projects.maps[i];
            map.plan()
                .and_then(|p| p.edges.get(edge))
                .map(|e| {
                    e.commits
                        .iter()
                        .map(|&c| map.hash(c))
                        .filter(|h| !map.sums.contains_key(h))
                        .collect()
                })
                .unwrap_or_default()
        };
        if !hashes.is_empty() {
            self.add_up_hashes(i, hashes, cx);
        }
        cx.notify();
    }
    fn schedule_wing_close(&mut self, i: usize, cx: &mut Cx) {
        let Some(w) = &mut self.projects.maps[i].wing else {
            return;
        };
        if w.pinned || w.pill_hovered || w.card_hovered {
            w.close = None;
            return;
        }
        let edge = w.edge;
        w.close = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(220))
                .await;
            this.update(cx, |app, cx| {
                if let Some(w) = &app.projects.maps[i].wing
                    && w.edge == edge
                    && !w.pinned
                    && !w.pill_hovered
                    && !w.card_hovered
                {
                    app.projects.maps[i].wing = None;
                    cx.notify();
                }
            })
            .ok();
        }));
    }
    fn wing_pill_hover(&mut self, i: usize, edge: usize, on: bool, cx: &mut Cx) {
        if on {
            self.open_wing(i, edge, false, true, cx);
        } else {
            if let Some(w) = &mut self.projects.maps[i].wing
                && w.edge == edge
            {
                w.pill_hovered = false;
            }
            self.schedule_wing_close(i, cx);
        }
    }
    fn wing_card_hover(&mut self, i: usize, on: bool, cx: &mut Cx) {
        if let Some(w) = &mut self.projects.maps[i].wing {
            w.card_hovered = on;
            if on {
                w.close = None;
            }
        }
        if !on {
            self.schedule_wing_close(i, cx);
        }
    }
    /// What the chosen commits changed, a part at a time.
    fn add_up(&mut self, i: usize, cx: &mut Cx) {
        let map = &mut self.projects.maps[i];
        map.stop_adding();
        let all = map.picked().unwrap_or_default().into_iter();
        let mut hashes: Vec<_> = all.map(|c| map.hash(c)).collect();
        hashes.retain(|h| !map.sums.contains_key(h));
        if hashes.is_empty() {
            return;
        }
        self.add_up_hashes(i, hashes, cx);
    }
    fn add_up_hashes(&mut self, i: usize, hashes: Vec<Box<str>>, cx: &mut Cx) {
        let map = &mut self.projects.maps[i];
        map.stop_adding();
        let root = map.root.clone();
        let leash = archive::Leash::default();
        let stop = leash.stop();
        map.adding_leash = Some(leash);
        map.adding = Some(cx.spawn(async move |this, cx| {
            for part in hashes.chunks(PART) {
                if stop.is_asked() {
                    return;
                }
                let (root, part, stop_part) = (root.clone(), part.to_vec(), stop.clone());
                let task = cx
                    .background_executor()
                    .spawn(async move { graph::sums_with_stop(&root, &part, &stop_part) });
                let Ok(sums) = task.await else { break };
                if stop.is_asked() {
                    return;
                }
                let still = this.update(cx, |app, cx| {
                    app.projects.maps[i].sums.extend(sums);
                    cx.notify()
                });
                if still.is_err() {
                    return;
                }
            }
            this.update(cx, |app, cx| {
                if !stop.is_asked() {
                    app.projects.maps[i].stop_adding();
                    cx.notify()
                }
            })
            .ok();
        }))
    }
    /// The map follows the pointer that holds it.
    pub fn drag_map(&mut self, i: usize, from: Point<Pixels>, at: (f32, f32), now: Point<Pixels>) {
        let map = &mut self.projects.maps[i];
        map.interrupt();
        let way = now - from;
        map.move_to(
            at.0 - f32::from(way.x) / map.zoom,
            at.1 - f32::from(way.y) / map.zoom,
        )
    }
    /// For what is tried without a window.
    #[cfg(feature = "snapshots")]
    pub fn map_told(&self, i: usize) -> Option<String> {
        if !self.shows_map(i) {
            return None;
        }
        let map = &self.projects.maps[i];
        match self.projects.index.prefs.project_tab() {
            ProjectTab::History => return map.log.told(map.history.as_ref()?),
            ProjectTab::Changes => {
                let (_, tree) = self.mapped(i)?;
                return Some(map.working.told(tree));
            }
            ProjectTab::Contents => return None,
            ProjectTab::Map => {}
        }
        let (view, plan) = map.plan.as_ref()?;
        let picked = map.picked().unwrap_or_default();
        let sums = picked.iter().filter_map(|&c| map.sums.get(&map.hash(c)));
        let sum = sums.fold([0; 2], |sum, one| [sum[0] + one[0], sum[1] + one[1]]);
        Some(format!(
            "map {:?} of {} nodes {} edges at {:.0},{:.0} zoom {:.2} picked {} +{} -{}",
            view.scope,
            plan.nodes.len(),
            plan.edges.len(),
            map.at.0,
            map.at.1,
            map.zoom,
            picked.len(),
            sum[0],
            sum[1]
        ))
    }

    /// Rich, interactive header for a project checkout in the inspector.
    /// Keeps the exact same 2-line vertical footprint as the standard folder header.
    pub fn project_header(
        &self,
        i: usize,
        title: &str,
        size: &str,
        note: &str,
        cx: &mut Cx,
    ) -> Option<Div> {
        let (repo, tree) = self.mapped(i)?;
        let t = look();
        let hover = t.hover;
        let root = tree.root.clone();
        // The project heading and its first checkout share a folder path.
        let pane = &self.panes[i];
        let worktree = repo.root() != root.as_path()
            || (pane.find.projects
                && pane.cursor.is_some_and(|j| {
                    pane.rows.get(j).is_some_and(|row| row.path == root)
                        && is_first_place(&pane.rows, j)
                }));
        let in_here = !self.panes[i].find.projects && self.panes[i].path() == root.as_path();
        let open_root = root.clone();
        let title_el = row()
            .id(("proj-head-title", i))
            .flex_initial()
            .min_w_0()
            .h(px(19.))
            .when(!in_here, |d| {
                d.role(Role::Button)
                    .aria_label(format!("{} {title}", tr("Open")))
                    .px(px(4.))
                    .mx(px(-4.))
                    .rounded(theme::round(5.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .tooltip(tip(format!("{}\n{}", tr("Open"), tr("⌘-click to open a tab"))))
                    .on_click(cx.listener(move |app, e: &ClickEvent, w, cx| {
                        cx.stop_propagation();
                        let mode = if e.modifiers().platform { "tab" } else { "here" };
                        app.activate(i, cx);
                        app.open_tree(open_root.clone(), mode, w, cx);
                    }))
            })
            .child(
                div()
                    .truncate()
                    .text_size(px(15.))
                    .line_height(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.to_owned()),
            );

        let term_root = root.clone();
        let edit_root = root.clone();
        let menu_root = root.clone();
        let remote_url = repo.remote.clone();
        let quick = row()
            .flex_shrink_0()
            .gap(px(2.))
            .child(
                tool_button("head-term", "terminal", tr("Open in Terminal"), false).on_click(
                    cx.listener(move |app, _, _, _| {
                        app.project_terminal(term_root.clone());
                    }),
                ),
            )
            .child(
                tool_button(
                    "head-editor",
                    "chevron.left.forwardslash.chevron.right",
                    tr("Open in Editor"),
                    false,
                )
                .on_click(cx.listener(move |app, _, _, _| {
                    platform::open_with(
                        app.projects.index.prefs.editor.clone().into(),
                        vec![edit_root.clone()],
                    );
                })),
            )
            .when_some(remote_url, |d, url| {
                d.child(
                    tool_button("head-remote", "globe", tr("Open Remote"), false).on_click(
                        cx.listener(move |_, _, _, cx| {
                            cx.open_url(&url);
                        }),
                    ),
                )
            })
            .child(
                tool_button("head-more", "ellipsis", tr("More"), false).on_click(cx.listener(
                    move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.activate(i, cx);
                        if worktree {
                            app.inspector_worktree_menu(&menu_root, w, cx);
                        } else {
                            app.tree_menu(&menu_root, w, cx);
                        }
                    },
                )),
            );

        let line1 = row()
            .h(px(19.))
            .gap(px(6.))
            .child(row().flex_1().min_w_0().child(title_el))
            .child(quick);

        let branch_root = root.clone();
        let branch_name = tree.branch.clone();
        let branch_btn = row()
            .id(("proj-head-branch", i))
            .role(Role::Button)
            .aria_label(format!("{}: {branch_name}", tr("Branch")))
            .flex_initial()
            .min_w_0()
            .h(px(16.))
            .px(px(4.))
            .mx(px(-4.))
            .gap(px(3.))
            .rounded(theme::round(4.))
            .cursor_pointer()
            .text_color(t.accent_text)
            .font_weight(FontWeight::MEDIUM)
            .hover(move |s| s.bg(hover))
            .child(symbol(BRANCH, 10.5, t.accent_text))
            .child(div().min_w_0().truncate().child(branch_name.clone()))
            .child(symbol("chevron.down", 7.5, t.soft))
            .tooltip(tip(format!("{branch_name}\n{}", tr("Switch Branch"))))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.branch_quick_menu(i, &branch_root, w, cx);
            }));

        let push_root = root.clone();
        let pull_root = root.clone();
        let push_chip = (tree.ahead > 0).then(|| {
            let tip_text = format!(
                "{}\n{}",
                counted(tree.ahead, "1 commit to push", "%d commits to push"),
                tr("Push…")
            );
            row()
                .id(("head-push", i))
                .role(Role::Button)
                .aria_label(tip_text.clone())
                .flex_shrink_0()
                .h(px(16.))
                .px(px(3.))
                .rounded(theme::round(4.))
                .cursor_pointer()
                .text_color(t.git_arrow)
                .font_features(files::even_digits())
                .hover(move |s| s.bg(hover))
                .child(format!("↑{}", tree.ahead))
                .tooltip(tip(tip_text))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.target_tree(&push_root);
                    app.tree_action("Push", w, cx);
                }))
        });
        let pull_chip = (tree.behind > 0).then(|| {
            let tip_text = format!(
                "{}\n{}",
                counted(tree.behind, "1 commit to pull", "%d commits to pull"),
                tr("Pull…")
            );
            row()
                .id(("head-pull", i))
                .role(Role::Button)
                .aria_label(tip_text.clone())
                .flex_shrink_0()
                .h(px(16.))
                .px(px(3.))
                .rounded(theme::round(4.))
                .cursor_pointer()
                .text_color(t.git_arrow)
                .font_features(files::even_digits())
                .hover(move |s| s.bg(hover))
                .child(format!("↓{}", tree.behind))
                .tooltip(tip(tip_text))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.target_tree(&pull_root);
                    app.tree_action("Pull", w, cx);
                }))
        });

        let kind_word = worktree.then(|| tr("Worktree"));
        let meta = [
            kind_word.as_deref(),
            (!size.is_empty()).then_some(size),
            (!note.is_empty()).then_some(note),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");

        let line2 = row()
            .h(px(16.))
            .gap(px(5.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(t.soft)
            .child(branch_btn)
            .children(push_chip)
            .children(pull_chip)
            .when(!meta.is_empty(), |d| {
                d.child(div().flex_shrink_0().child("·"))
                    .child(div().flex_1().min_w_0().truncate().child(meta))
            });

        Some(col().flex_shrink_0().gap(px(3.)).child(line1).child(line2))
    }

    /// Jump from History (or anywhere) straight to the Map, focusing and highlighting
    /// the node or edge that contains `commit_hash`.
    pub(super) fn show_on_map(&mut self, i: usize, commit_hash: Box<str>, cx: &mut Cx) {
        self.restore_history(i);
        self.restore_changes(i);
        self.projects.maps[i].close_wing();
        self.configure(cx, |p| p.set_project_tab(ProjectTab::Map));

        let view = self.projects.index.prefs.map;
        let map = &mut self.projects.maps[i];
        let Some(history) = map.history.clone() else {
            cx.notify();
            return;
        };
        let Some(commit_id) = history.commit_for_hash(&commit_hash) else {
            cx.notify();
            return;
        };
        if map.plan.as_ref().is_none_or(|(of, _)| *of != view) {
            map.replan(view);
        }
        let found_in = |plan: &Plan| -> Option<(Pick, (f32, f32))> {
            if let Some(node) = plan.nodes.iter().find(|n| n.commit == commit_id) {
                return Some((Pick::Node(commit_hash.clone()), node.middle));
            }
            if let Some(edge) = plan.edges.iter().find(|e| e.commits.contains(&commit_id)) {
                let from = history.commits[plan.nodes[edge.from].commit as usize]
                    .hash
                    .clone();
                let to = history.commits[plan.nodes[edge.to].commit as usize]
                    .hash
                    .clone();
                let mid = edge
                    .points
                    .last()
                    .copied()
                    .unwrap_or(plan.nodes[edge.to].middle);
                return Some((Pick::Edge(from, to), (mid.0, mid.1 - 20.)));
            }
            None
        };
        let mut target = map.plan().and_then(|p| found_in(p));
        // If hidden by scope/toggles (e.g. remote branch while in Local scope), widen to Both.
        if target.is_none() && (view.scope != Scope::Both || !view.trees || !view.versions) {
            let full = View {
                scope: Scope::Both,
                trees: true,
                versions: true,
            };
            self.configure(cx, |p| p.map = full);
            let map = &mut self.projects.maps[i];
            map.replan(full);
            target = map.plan().and_then(|p| found_in(p));
        }
        if let Some((pick, center)) = target {
            let map = &mut self.projects.maps[i];
            map.chosen = Some(pick);
            map.pulse = Some(Instant::now());
            map.scroll = Default::default();
            map.placed = true;
            map.navigate(|m| m.show(m.zoom.max(0.88), center));
            self.add_up(i, cx);
        }
        cx.notify();
    }

    /// Unified right-click context menu for any commit row (Map wing, Map details, or History).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn commit_menu(
        &mut self,
        i: usize,
        commit_hash: Box<str>,
        subject: String,
        branch: Option<graph::Branch>,
        from_map: bool,
        w: &Window,
        cx: &mut Cx,
    ) {
        let root = self.projects.maps[i].root.clone();
        let remote = self.mapped(i).and_then(|(r, _)| r.remote.clone());
        let short: String = commit_hash.chars().take(7).collect();
        let mut m = Choices::default();
        if from_map {
            let hash = commit_hash.clone();
            let b = branch.clone();
            m.add(tr("Open in History"), move |app, _, cx| {
                app.open_in_history(i, b, hash, cx);
            });
        } else {
            let hash = commit_hash.clone();
            m.add(tr("Show on Map"), move |app, _, cx| {
                app.show_on_map(i, hash, cx);
            });
        }
        m.rule();
        let copy_hash = commit_hash.to_string();
        m.add(tr("Copy Commit ID"), move |app, _, cx| {
            app.copy_commit(copy_hash, cx);
        });
        let copy_msg = subject;
        m.add(tr("Copy Commit Message"), move |app, _, cx| {
            app.copy_told(vec![copy_msg], cx);
        });
        m.rule();
        let nb_root = root.clone();
        let nb_base = short.clone();
        m.add(tr("New Branch from Commit…"), move |app, w, cx| {
            app.new_branch_from(nb_root, nb_base, w, cx);
        });
        let wt_root = root;
        let wt_base = short;
        m.add(tr("New Worktree from Commit…"), move |app, w, cx| {
            app.new_worktree_from(wt_root, wt_base, false, w, cx);
        });
        if let Some(url) = remote
            .as_deref()
            .and_then(|r| git::commit_url(r, &commit_hash))
        {
            m.rule().add(tr("Open Commit in Browser"), move |_, _, cx| {
                cx.open_url(&url);
            });
        }
        m.open(w, cx);
    }

    /// Context menu when right-clicking a node/card on the Map.
    fn node_menu(&mut self, i: usize, node_idx: usize, w: &Window, cx: &mut Cx) {
        let map = &self.projects.maps[i];
        let Some(plan) = map.plan().cloned() else {
            return;
        };
        let Some(history) = map.history.clone() else {
            return;
        };
        let Some(node) = plan.nodes.get(node_idx) else {
            return;
        };
        let commit_id = node.commit;
        let commit = &history.commits[commit_id as usize];
        let hash = commit.hash.clone();
        let short: String = hash.chars().take(7).collect();
        let root = map.root.clone();
        let branch = history.branch_for(&root, commit_id, &plan, Some(node_idx));
        let current_branch = self
            .projects
            .index
            .at(&root)
            .map(|(_, t)| t.branch.clone())
            .unwrap_or_default();
        let remote_url = self.mapped(i).and_then(|(r, _)| r.remote.clone());

        let mut m = Choices::default();
        let hist_hash = hash.clone();
        let hist_branch = branch.clone();
        m.add(tr("Open in History"), move |app, _, cx| {
            app.open_in_history(i, hist_branch, hist_hash, cx);
        });

        // Worktree actions if this node has worktree cards.
        let mut added_section = false;
        for card in &node.cards {
            if let Card::Tree(wt_root) = card {
                if !added_section {
                    m.rule();
                    added_section = true;
                }
                let wt_name = self.projects.index.checkout_name(wt_root);
                let wt = wt_root.clone();
                m.add(trf("Open “%@”", &[&wt_name]), move |app, w, cx| {
                    app.activate(i, cx);
                    app.open_tree(wt, "here", w, cx);
                });
                let wt_tab = wt_root.clone();
                m.add(tr("Open in New Tab"), move |app, w, cx| {
                    app.activate(i, cx);
                    app.open_tree(wt_tab, "tab", w, cx);
                });
                if self
                    .projects
                    .index
                    .at(wt_root)
                    .is_some_and(|(_, t)| !t.changes.is_empty())
                {
                    let wt_ch = wt_root.clone();
                    m.add(tr("View Changes"), move |app, w, cx| {
                        app.open_inspector_tab(i, wt_ch, ProjectTab::Changes, w, cx);
                    });
                }
            }
        }

        // Branch actions for local and remote branch cards on this node.
        let mut branch_section = false;
        for card in &node.cards {
            if let Card::Branch(label, local, _remote) = card {
                if *local {
                    let bname = label.to_string();
                    if bname != current_branch {
                        if !branch_section {
                            m.rule();
                            branch_section = true;
                        }
                        let other_wt = self
                            .projects
                            .index
                            .at(&root)
                            .and_then(|(r, _)| r.checkout_of(&bname))
                            .filter(|t| t.root != root)
                            .map(|t| (t.root.clone(), self.projects.index.checkout_name(&t.root)));
                        if let Some((wt_path, wt_name)) = other_wt {
                            m.add(
                                trf("Open Worktree “%@”", &[&wt_name]),
                                move |app, w, cx| {
                                    app.activate(i, cx);
                                    app.open_tree(wt_path, "here", w, cx);
                                },
                            );
                        } else {
                            let sw_root = root.clone();
                            let sw_b = bname.clone();
                            m.add(trf("Switch to “%@”", &[&bname]), move |app, w, cx| {
                                app.switch_branch_now(sw_root, sw_b, w, cx);
                            });
                            let wt_root = root.clone();
                            let wt_b = bname.clone();
                            m.add(
                                trf("New Worktree for “%@”…", &[&bname]),
                                move |app, w, cx| {
                                    app.new_worktree_from(wt_root, wt_b, true, w, cx);
                                },
                            );
                            let del_root = root.clone();
                            let del_b = bname.clone();
                            m.add(
                                trf("Delete Branch “%@”…", &[&bname]),
                                move |app, w, cx| {
                                    app.delete_branch_prompt(del_root, del_b, w, cx);
                                },
                            );
                        }
                    }
                } else if let Some(remote_ref) = history.remote_ref_for(commit_id, label) {
                    if !branch_section {
                        m.rule();
                        branch_section = true;
                    }
                    let short_b = remote_ref
                        .split_once('/')
                        .map_or(remote_ref.as_str(), |(_, b)| b)
                        .to_owned();
                    let co_root = root.clone();
                    let co_ref = remote_ref;
                    m.add(trf("Checkout “%@”", &[&short_b]), move |app, w, cx| {
                        app.checkout_remote_now(co_root, co_ref, w, cx);
                    });
                }
            }
        }

        // Branch/Worktree creation from this commit/tag/branch.
        m.rule();
        let base_ref = node
            .cards
            .iter()
            .find_map(|c| match c {
                Card::Branch(n, true, _) => Some(n.to_string()),
                Card::Tag(n, _) => Some(n.to_string()),
                _ => None,
            })
            .unwrap_or_else(|| short.clone());
        let nb_root = root.clone();
        let nb_base = base_ref.clone();
        m.add(tr("New Branch from Here…"), move |app, w, cx| {
            app.new_branch_from(nb_root, nb_base, w, cx);
        });
        let wt_root = root;
        let wt_base = base_ref;
        m.add(tr("New Worktree from Here…"), move |app, w, cx| {
            app.new_worktree_from(wt_root, wt_base, false, w, cx);
        });

        // Copy & web links.
        m.rule();
        if let Some(Card::Branch(name, ..)) = node
            .cards
            .iter()
            .find(|c| matches!(c, Card::Branch(..)))
        {
            let b = name.to_string();
            m.add(tr("Copy Branch Name"), move |app, _, cx| {
                app.copy_told(vec![b], cx);
            });
        }
        if let Some(Card::Tag(name, _)) = node.cards.iter().find(|c| matches!(c, Card::Tag(..))) {
            let tag = name.to_string();
            m.add(tr("Copy Tag Name"), move |app, _, cx| {
                app.copy_told(vec![tag], cx);
            });
        }
        let copy_hash = hash.to_string();
        m.add(tr("Copy Commit ID"), move |app, _, cx| {
            app.copy_commit(copy_hash, cx);
        });
        if let Some(url) = remote_url
            .as_deref()
            .and_then(|r| git::commit_url(r, &hash))
        {
            m.rule().add(tr("Open Commit in Browser"), move |_, _, cx| {
                cx.open_url(&url);
            });
        }
        m.open(w, cx);
    }

    /// The map, history, contents, or uncommitted changes of a checkout.
    pub fn map_switch(&self, i: usize, width: f32, cx: &mut Cx) -> Option<Div> {
        let (repo, tree) = self.mapped(i)?;
        let t = look();
        let tab = self.projects.index.prefs.project_tab();
        let (root, remote, change_count) = (
            tree.root.clone(),
            repo.remote.is_some()
                || tree.ahead > 0
                || tree.behind > 0
                || self.projects.maps[i]
                    .history
                    .as_ref()
                    .is_some_and(|h| h.has_remote),
            tree.changes.len(),
        );
        let compact = width < 310.;
        let pad = if width < 260. {
            5.
        } else if compact {
            6.
        } else {
            8.
        };
        let choice = |label: &'static str, target: ProjectTab, badge: Option<usize>, cx: &mut Cx| {
            let on = tab == target;
            self.map_choice(label, on, pad, badge, cx, move |p| p.set_project_tab(target))
        };
        let badge = (change_count > 0 && width >= 290.).then_some(change_count);
        let choices = row()
            .p(px(2.))
            .gap(px(2.))
            .rounded(theme::round(7.))
            .bg(t.button)
            .child(choice("Map", ProjectTab::Map, None, cx))
            .child(choice("History", ProjectTab::History, None, cx))
            .child(choice("Contents", ProjectTab::Contents, None, cx))
            .child(choice("Changes", ProjectTab::Changes, badge, cx));
        let fetching = self.projects.fetching.as_deref() == Some(root.as_path());
        let fetch = remote.then(|| {
            let fill = t.button;
            let hover = t.pressed;
            let border = t.divider;
            let ink = if fetching { t.soft } else { t.ink };
            let icon = if fetching {
                row()
                    .size(px(12.))
                    .justify_center()
                    .child(theme::Turning {
                        id: ("map-fetch-spin", i).into(),
                        busy: true,
                        color: t.soft,
                    })
                    .into_any_element()
            } else {
                symbol("arrow.triangle.2.circlepath", 11., ink).into_any_element()
            };
            let label = tr(if fetching { "Fetching…" } else { "Fetch" });
            let min_w = if badge.is_some() { 340. } else { 325. };
            let show_fetch_label = width >= min_w && label.chars().count() <= 10;
            row()
                .id("map-fetch")
                .role(Role::Button)
                .aria_label(label.clone())
                .h(px(24.))
                .when(show_fetch_label, |d| d.px(px(8.)).gap(px(5.)))
                .when(!show_fetch_label, |d| d.w(px(24.)).justify_center())
                .flex_shrink_0()
                .rounded(theme::round(7.))
                .bg(fill)
                .border_1()
                .border_color(border)
                .text_color(ink)
                .font_weight(FontWeight::MEDIUM)
                .when(!fetching, |d| {
                    d.cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .active(move |s| s.bg(fill))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.fetch_now(root.clone(), w, cx);
                        }))
                })
                .child(icon)
                .when(show_fetch_label, |d| d.child(label.clone()))
                .tooltip(tip(label))
        });
        Some(
            row()
                .flex_shrink_0()
                .justify_between()
                .gap(px(4.))
                .text_size(px(11.5))
                .child(choices)
                .children(fetch),
        )
    }
    fn map_choice(
        &self,
        label: &'static str,
        on: bool,
        pad: f32,
        badge: Option<usize>,
        cx: &mut Cx,
        change: impl Fn(&mut Preferences) + 'static,
    ) -> Stateful<Div> {
        let t = look();
        let title = match badge {
            Some(n) => format!("{} ({n})", tr(label)),
            None => tr(label),
        };
        row()
            .id(label)
            .role(Role::RadioButton)
            .aria_label(title)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .h(px(20.))
            .px(px(pad))
            .gap(px(4.))
            .rounded(theme::round(5.))
            .cursor_pointer()
            .when(!on, |d| d.hover(|s| s.bg(look().hover)))
            .text_color(if on { t.ink } else { t.soft })
            .when(on, |d| d.bg(t.pressed))
            .child(tr(label))
            .when_some(badge, |d, n| {
                d.child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .font_features(files::even_digits())
                        .text_color(t.accent_text)
                        .child(brief(n)),
                )
            })
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.configure(cx, &change);
                cx.notify()
            }))
    }
    pub fn map_view(&mut self, i: usize, place: inspector::Place, width: f32, cx: &mut Cx) -> Div {
        match self.projects.index.prefs.project_tab() {
            ProjectTab::History => return self.history_view(i, place, width, cx),
            ProjectTab::Changes => return self.changes_view(i, place, width, cx),
            ProjectTab::Map | ProjectTab::Contents => {}
        }
        let t = look();
        let back = theme::over(
            t.button,
            theme::over(if t.theme.modern { t.list } else { t.window }, t.panel),
        );
        let branch = self
            .mapped(i)
            .map_or_default(|(_, tree)| tree.branch.clone());
        let map = &mut self.projects.maps[i];
        let room = map.size();
        if !map.placed && room.1 > 0. && map.plan.is_some() {
            map.placed = true;
            let fits = map.fitting();
            if fits >= READABLE {
                map.show(fits, (0., 0.))
            } else {
                map.go_home(&branch, if room.0 < 320. { 0.8 } else { 0.9 })
            }
        }
        map.advance();
        map.look_after();
        let moving = map.flight.is_some() || map.pulse.is_some();
        let map = &self.projects.maps[i];
        let (seen, app) = (map.room.clone(), cx.entity());
        let measure = canvas(
            move |b, w, cx| {
                if moving {
                    w.request_animation_frame();
                }
                if seen.replace(b) != b {
                    w.defer(cx, move |_, cx| app.update(cx, |_, cx| cx.notify()))
                }
            },
            |_, _, _, _| {},
        );
        let sheet = div()
            .id(("map", i))
            .role(Role::Document)
            .aria_label(tr("Map"))
            .relative()
            .flex_1()
            .min_h(px(80.))
            .w_full()
            .rounded(theme::round(6.))
            .overflow_hidden()
            .bg(back)
            .child(measure.absolute().size_full());
        let words = |text: String| {
            row()
                .absolute()
                .inset_0()
                .p(px(16.))
                .justify_center()
                .text_center()
                .text_size(px(12.))
                .text_color(t.soft)
                .child(div().min_w_0().child(text))
        };
        if let Some(error) = &map.error {
            return col().size_full().child(sheet.child(words(error.clone())));
        }
        let Some(plan) = map.plan().cloned() else {
            return col()
                .size_full()
                .child(sheet.child(words(tr("Reading history…"))));
        };
        if plan.nodes.is_empty() {
            let why = tr("No commits yet");
            return col()
                .size_full()
                .child(sheet.child(words(why)).children(self.map_scope(i, cx)));
        }
        let held = matches!(self.grab, Some(Grab::Map(of, ..)) if of == i);
        let sheet = sheet
            .on_scroll(cx.listener(move |app, e: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let map = &mut app.projects.maps[i];
                map.interrupt();
                let way = e.delta.pixel_delta(px(20.));
                if e.modifiers.platform {
                    map.zoom_to(map.zoom * (f32::from(way.y) / 200.).exp(), e.position)
                } else {
                    let (x, y) = map.at;
                    let zoom = map.zoom;
                    map.move_to(x - f32::from(way.x) / zoom, y - f32::from(way.y) / zoom)
                }
                cx.notify()
            }))
            .on_pinch(cx.listener(move |app, e: &PinchEvent, _, cx| {
                cx.stop_propagation();
                let map = &mut app.projects.maps[i];
                map.interrupt();
                map.zoom_to(map.zoom * (1. + e.delta).clamp(0.5, 2.), e.position);
                cx.notify()
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    app.projects.maps[i].flight = None;
                    app.grab = Some(Grab::Map(i, e.position, app.projects.maps[i].at));
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(move |app, e: &MouseMoveEvent, _, cx| {
                let map = &mut app.projects.maps[i];
                if e.pressed_button.is_none() {
                    let (x, y) = map.under(e.position);
                    let over = map.plan().and_then(|p| p.edge_at(x, y, 7. / map.zoom));
                    map.hover(over.map(Target::Edge), cx);
                }
            }))
            .on_hover(cx.listener(move |app, on: &bool, _, cx| {
                if !on {
                    app.projects.maps[i].hover(None, cx);
                }
            }))
            .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                if is_still(e) {
                    let map = &app.projects.maps[i];
                    let (x, y) = map.under(e.position());
                    let edge = map.plan().and_then(|p| p.edge_at(x, y, 7. / map.zoom));
                    let pick = edge.and_then(|n| map.pick_of(n));
                    app.pick(i, pick, cx)
                }
            }))
            .map(|d| match (held, map.over) {
                (true, _) => d.cursor_grabbing(),
                (_, Some(_)) => d.cursor_pointer(),
                _ => d.cursor_grab(),
            });
        let edge = map.chosen_edge();
        let colors = Palette::new(back);
        let trace = Trace::new(map, &plan, edge);
        // Only what can be seen is made.
        let (at, zoom) = (map.at, map.zoom);
        let (right, below) = (at.0 + room.0 / zoom, at.1 + room.1 / zoom);
        let seen = |x: Range<f32>, y: Range<f32>| {
            x.start < right && at.0 < x.end && y.start < below && at.1 < y.end
        };
        let mut things = vec![];
        for (n, e) in plan.edges.iter().enumerate() {
            let Some(&(x, y)) = e.points.last() else {
                continue;
            };
            let half = CARD.0 / 2.;
            if zoom >= 0.46 && seen(x - half..x + half, y - 40f32..y) {
                things.push(self.edge_label(i, n, e, &trace, colors, cx))
            }
        }
        for (n, node) in plan.nodes.iter().enumerate() {
            let (x, y) = node.middle;
            let (w, h) = (CARD.0 / 2., node.height / 2.);
            if seen(x - w..x + w + 60., y - h..y + h) {
                things.push(self.node_view(i, n, node, &trace, colors, cx))
            }
        }
        let view = self.projects.index.prefs.map;
        let layout =
            (view.scope as usize) * 4 + 2 * usize::from(view.trees) + usize::from(view.versions);
        let drawing = div()
            .size_full()
            .child(paint::lines(map, plan.clone(), colors, trace))
            .children(things);
        let sheet = sheet
            .child(theme::arrive(
                drawing,
                ("map-layout", layout),
                point(0., -6.),
                t.theme.standard,
            ))
            .children(self.map_scope(i, cx))
            .child(self.map_tools(i, branch, cx))
            .children(self.map_wing(i, &plan, colors, cx));
        col()
            .size_full()
            .gap(px(8.))
            .child(sheet)
            .children(self.map_details(i, &plan, cx).map(|details| {
                theme::arrive(
                    details,
                    ("map-details", i),
                    point(0., 10.),
                    t.theme.standard,
                )
            }))
    }
    fn map_hover(
        &self,
        i: usize,
        target: Target,
        cx: &mut Cx,
    ) -> impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |app, e: &MouseMoveEvent, _, cx| {
            if e.pressed_button.is_none() {
                cx.stop_propagation();
                app.projects.maps[i].hover(Some(target), cx);
            }
        })
    }
    fn edge_label(
        &self,
        i: usize,
        n: usize,
        e: &graph::Edge,
        trace: &Trace,
        colors: Palette,
        cx: &mut Cx,
    ) -> AnyElement {
        let t = look();
        let map = &self.projects.maps[i];
        let (at, zoom) = (map.at, map.zoom);
        let (x, y) = e.points[e.points.len() - 1];
        let on = trace.chosen == Some(n);
        let lit = trace.path.contains(&n);
        let color = colors.lane(map.plan().unwrap().nodes[e.to].lane);
        let said = commits(e.commits.len());
        let (sign, hint) = match (e.unpushed, e.away) {
            (true, _) => ("↑ ", Some("Not pushed yet")),
            (_, true) => ("↓ ", Some("Only on the remote")),
            _ => ("", None),
        };
        let bg = if on {
            color
        } else {
            over(part(color, if lit { 0.13 } else { 0.035 }), colors.paper)
        };
        let ink = if on {
            theme::foreground(color)
        } else if lit || e.unpushed {
            theme::readable(color, &[bg], 4.5)
        } else {
            t.soft
        };
        let compact = zoom < READABLE;
        let hint = hint.map(tr);
        let label = hint
            .iter()
            .fold(said.clone(), |said, hint| format!("{said}. {hint}"));
        row()
            .absolute()
            .left(px((x - CARD.0 / 2. - at.0) * zoom))
            .top(px((y - 31. - at.1) * zoom))
            .w(px(CARD.0 * zoom))
            .h(px(20. * zoom))
            .justify_center()
            .child(
                row()
                    .id(("map-edge", n))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .h_full()
                    .px(px(6. * zoom))
                    .rounded_full()
                    .whitespace_nowrap()
                    .border_1()
                    .border_color(if lit || on { color } else { part(color, 0.23) })
                    .bg(bg)
                    .text_color(ink)
                    .text_size(px((11. * zoom).max(8.)))
                    .font_weight(FontWeight::MEDIUM)
                    .font_features(files::even_digits())
                    .cursor_pointer()
                    .child(if compact {
                        format!("{sign}{}", e.commits.len())
                    } else {
                        format!("{sign}{said}")
                    })
                    .when_some(if compact { Some(label) } else { hint }, |d, hint| {
                        d.tooltip(tip(hint))
                    })
                    .on_mouse_move(self.map_hover(i, Target::Edge(n), cx))
                    .on_hover(cx.listener(move |app, &on, _, cx| {
                        app.wing_pill_hover(i, n, on, cx);
                    }))
                    .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if is_still(e) {
                            let pick = app.projects.maps[i].pick_of(n);
                            app.pick(i, pick, cx);
                            if matches!(app.projects.maps[i].chosen, Some(Pick::Edge(..))) {
                                app.open_wing(i, n, true, true, cx);
                            } else {
                                app.projects.maps[i].close_wing();
                            }
                        }
                    })),
            )
            .into_any_element()
    }
    fn node_view(
        &self,
        i: usize,
        n: usize,
        node: &graph::Node,
        trace: &Trace,
        colors: Palette,
        cx: &mut Cx,
    ) -> AnyElement {
        let t = look();
        let map = &self.projects.maps[i];
        let (at, zoom) = (map.at, map.zoom);
        let (x, y) = node.middle;
        let icon_size = |size: f32| (size * zoom * 2.).round() / 2.;
        let hash = map.hash(node.commit);
        let on = map.chosen == Some(Pick::Node(hash.clone()));
        let color = colors.lane(node.lane);
        let lit = trace.node == Some(n);
        let glow = if lit {
            trace.pulse.map_or(0., |t| (t * std::f32::consts::PI).sin())
        } else {
            0.
        };
        let halo = BoxShadow::new(px(0.), px(0.), part(color, 0.15 + glow * 0.09).into())
            .spread_radius(px(3. + 5. * glow));
        let dbl_tree = node.cards.iter().find_map(|c| match c {
            Card::Tree(r) if *r != map.root => Some(r.clone()),
            _ => None,
        });
        let commit_id = node.commit;
        let dbl_hash = hash.clone();
        let choose = cx.listener(move |app: &mut Browser, e: &ClickEvent, w, cx| {
            cx.stop_propagation();
            if !is_still(e) {
                return;
            }
            if e.click_count() >= 2 {
                if let Some(wt) = dbl_tree.clone() {
                    let mode = if e.modifiers().platform { "tab" } else { "here" };
                    app.activate(i, cx);
                    app.open_tree(wt, mode, w, cx);
                } else {
                    let branch = {
                        let map = &app.projects.maps[i];
                        map.history
                            .as_ref()
                            .zip(map.plan())
                            .and_then(|(h, p)| h.branch_for(&map.root, commit_id, p, Some(n)))
                    };
                    app.open_in_history(i, branch, dbl_hash.clone(), cx);
                }
                return;
            }
            app.pick(i, Some(Pick::Node(hash.clone())), cx)
        });
        let place = col()
            .id(("map-node", n))
            .role(Role::Button)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .on_mouse_move(self.map_hover(i, Target::Node(n), cx))
            .absolute()
            .top(px((y - node.height / 2. - at.1) * zoom))
            .cursor_pointer()
            .on_click(choose)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.node_menu(i, n, w, cx);
                }),
            );
        if node.cards.is_empty() {
            let dot = row()
                .justify_center()
                .size(px(DOT * zoom))
                .rounded_full()
                .border(px((2.25 * zoom).max(1.)))
                .border_color(color)
                .bg(if on { color } else { colors.paper })
                .child(
                    div()
                        .absolute()
                        .inset(px(-3. - glow * 4.))
                        .rounded_full()
                        .bg(part(color, 0.12)),
                )
                .when(lit || node.first, |d| {
                    d.child(div().size(px(4. * zoom)).rounded_full().bg(if on {
                        colors.paper
                    } else {
                        color
                    }))
                });
            let cut = map.history.as_ref().is_some_and(|h| h.cut);
            let first = (node.first && zoom >= READABLE).then(|| {
                div()
                    .absolute()
                    .left(px((DOT + 7.) * zoom))
                    .top(px(-zoom))
                    .whitespace_nowrap()
                    .text_size(px(11.5 * zoom))
                    .line_height(px(14. * zoom))
                    .text_color(t.soft)
                    .child(tr(if cut { "Older commits" } else { "First commit" }))
            });
            return place
                .left(px((x - DOT / 2. - at.0) * zoom))
                .aria_label(
                    map.history.as_ref().unwrap().commits[node.commit as usize]
                        .subject
                        .to_string(),
                )
                .child(dot)
                .children(first)
                .into_any_element();
        }
        let index = &self.projects.index;
        let known = index.at(&map.root);
        let here = known.map_or("", |(_, tree)| tree.branch.as_str());
        let remote = map.history.as_ref().is_some_and(|h| h.has_remote);
        let current = |card: &Card| match card {
            Card::Branch(name, true, _) => **name == *here,
            Card::Tree(root) => *root == map.root,
            _ => false,
        };
        let home = node.cards.iter().any(current);
        let compact = zoom < READABLE;
        let tag = matches!(node.cards.as_slice(), [Card::Tag(..)]);
        let corner = theme::round(if tag { 13. } else { 8. }) * zoom;
        let cards = node.cards.iter().enumerate().map(|(row_index, card)| {
            let (icon, words, ends, ink, hint);
            let mine = current(card);
            let solid = mine && matches!(card, Card::Branch(..));
            let glyph = if solid { t.on_accent } else { color };
            match card {
                Card::Branch(name, local, there) => {
                    icon = BRANCH;
                    words = name.clone();
                    ink = if *local { t.ink } else { t.soft };
                    ends = there.then(|| {
                        symbol(
                            "cloud",
                            icon_size(11.),
                            if solid { t.on_accent } else { t.soft },
                        )
                        .into_any_element()
                    });
                    let says = match (local, there) {
                        (true, true) => "Here and on the remote",
                        (false, _) => "Only on the remote",
                        _ if remote => "Only on this Mac",
                        _ => "Branch",
                    };
                    hint = format!("{name}\n{}", tr(says))
                }
                Card::Tree(root) => {
                    let found = index.at(root);
                    let main = found.is_some_and(|(repo, _)| repo.root() == root);
                    icon = if main { "folder" } else { WORKTREES };
                    words = index.checkout_name(root).into();
                    ink = t.ink;
                    let changes = found.map_or(0, |(_, tree)| tree.changes.len());
                    let badge_root = root.clone();
                    ends = (changes > 0).then(|| {
                        let sign = symbol(UNCOMMITTED, icon_size(9.5), t.accent_text);
                        let hover = t.hover;
                        row()
                            .id(("map-card-changes", n * 16 + row_index))
                            .role(Role::Button)
                            .aria_label(tr("View Changes"))
                            .gap(px(3. * zoom))
                            .px(px(3. * zoom))
                            .rounded(theme::round(4.) * zoom)
                            .text_color(t.accent_text)
                            .hover(move |s| s.bg(hover))
                            .child(sign)
                            .child(brief(changes))
                            .tooltip(tip(tr("View Changes")))
                            .on_click(cx.listener(move |app, e: &ClickEvent, w, cx| {
                                cx.stop_propagation();
                                if is_still(e) {
                                    app.open_inspector_tab(
                                        i,
                                        badge_root.clone(),
                                        ProjectTab::Changes,
                                        w,
                                        cx,
                                    );
                                }
                            }))
                            .into_any_element()
                    });
                    let says = found.map_or_else(Vec::new, |(_, tree)| told(tree));
                    let kind = tr(if main { "Main folder" } else { "Worktree" });
                    let first = format!("{kind}  •  {}", paths::short(root));
                    hint = [vec![first], says].concat().join("\n")
                }
                Card::Tag(name, version) => {
                    icon = if version.is_some() {
                        "shippingbox"
                    } else {
                        "tag"
                    };
                    words = version
                        .as_ref()
                        .map_or(name.clone(), |v| trf("Version %@", &[v]).into());
                    ink = t.accent_text;
                    ends = None;
                    hint = format!("{}: {name}", tr("Tag"))
                }
            }
            let tag = matches!(card, Card::Tag(..));
            let height = CARD.1 + if row_index == 0 { 0. } else { APART };
            let bg = if solid {
                t.accent_fill
            } else {
                let tint = if on {
                    0.17
                } else if mine || lit || tag {
                    0.10
                } else {
                    0.
                };
                over(part(color, tint), colors.paper)
            };
            row()
                .id(("map-card", row_index))
                .w_full()
                .flex_shrink_0()
                .h(px(height * zoom))
                .px(px(8. * zoom))
                .gap(px(6. * zoom))
                .when(row_index == 0, |d| d.rounded_t(corner))
                .when(row_index + 1 == node.cards.len(), |d| d.rounded_b(corner))
                .when(row_index > 0, |d| d.border_t_1().border_color(t.line))
                .bg(bg)
                .font_weight(if matches!(card, Card::Branch(..)) || mine {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if solid {
                    t.on_accent
                } else if tag {
                    theme::readable(color, &[bg], 4.5)
                } else {
                    ink
                })
                .child(symbol_in(14. * zoom, icon, icon_size(12.), glyph))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis_middle()
                        .child(words),
                )
                .when(!compact, |d| {
                    d.children(ends.map(|d| div().flex_shrink_0().child(d)))
                })
                .tooltip(tip(hint))
        });
        let rim = if on || lit || home {
            color
        } else {
            part(color, 0.30)
        };
        let mut shadows = vec![
            BoxShadow::new(px(0.), px(2.), part(rgb(0), 0.085).into()).blur_radius(px(4.)),
            BoxShadow::new(px(0.), px(0.), rim.into()).spread_radius(px(if on { 2. } else { 1. })),
        ];
        if on || lit {
            shadows.push(halo);
        }
        place
            .left(px((x - CARD.0 / 2. - at.0) * zoom))
            .w(px(CARD.0 * zoom))
            .rounded(corner)
            .shadow(shadows)
            .overflow_hidden()
            .bg(colors.paper)
            .text_size(px((12.5 * zoom).max(8.).min(20. * zoom)))
            .line_height(px(15. * zoom))
            .children(cards)
            .into_any_element()
    }
    /// Which branches are on it, and what else.
    fn map_scope(&self, i: usize, cx: &mut Cx) -> Option<Div> {
        let t = look();
        let history = self.projects.maps[i].history.as_ref()?;
        let view = self.projects.index.prefs.map;
        let scopes = history.has_remote.then(|| {
            let scopes = [
                (
                    "Local",
                    Scope::Local,
                    "The branches and worktrees on this Mac",
                ),
                (
                    "Global",
                    Scope::Global,
                    "What the remote had at the last fetch",
                ),
                (
                    "Both",
                    Scope::Both,
                    "The whole project, with what is only here",
                ),
            ];
            let scopes = scopes.map(|(label, scope, says)| {
                self.map_choice(label, view.scope == scope, 8., None, cx, move |p| {
                    p.map.scope = scope
                })
                .tooltip(tip(tr(says)))
            });
            floating().children(scopes)
        });
        let trees = (view.scope != Scope::Global || !history.has_remote).then(|| {
            let says = if view.trees {
                "Hide Worktrees"
            } else {
                "Show Worktrees"
            };
            tool_button("map-trees", WORKTREES, tr(says), view.trees).on_click(cx.listener(
                |app, _, _, cx| {
                    cx.stop_propagation();
                    app.configure(cx, |p| p.map.trees = !p.map.trees);
                    cx.notify()
                },
            ))
        });
        let versions = history.has_tags.then(|| {
            let says = if view.versions {
                "Hide Versions"
            } else {
                "Show Versions"
            };
            tool_button("map-versions", "shippingbox", tr(says), view.versions).on_click(
                cx.listener(|app, _, _, cx| {
                    cx.stop_propagation();
                    app.configure(cx, |p| p.map.versions = !p.map.versions);
                    cx.notify()
                }),
            )
        });
        let some = trees.is_some() || versions.is_some();
        Some(
            row()
                .absolute()
                .top(px(6.))
                .left(px(6.))
                .right(px(6.))
                .justify_between()
                .text_size(px(11.))
                .text_color(t.ink)
                .child(div().children(scopes))
                .when(some, |d| {
                    d.child(floating().children(trees).children(versions))
                }),
        )
    }
    fn map_tools(&self, i: usize, branch: String, cx: &mut Cx) -> Div {
        let zoom = |by: f32| {
            move |app: &mut Browser, _: &ClickEvent, _: &mut Window, cx: &mut Cx| {
                cx.stop_propagation();
                let map = &mut app.projects.maps[i];
                map.navigate(|m| m.zoom_to(m.zoom * by, m.room.get().center()));
                cx.notify()
            }
        };
        let whole = move |app: &mut Browser, _: &ClickEvent, _: &mut Window, cx: &mut Cx| {
            cx.stop_propagation();
            let map = &mut app.projects.maps[i];
            map.navigate(|m| m.show(m.fitting(), (0., 0.)));
            cx.notify()
        };
        let home = move |app: &mut Browser, _: &ClickEvent, _: &mut Window, cx: &mut Cx| {
            cx.stop_propagation();
            let map = &mut app.projects.maps[i];
            map.navigate(|m| m.go_home(&branch, m.zoom.max(0.9)));
            cx.notify()
        };
        let tool =
            |id: &'static str, icon: &str, says: &str| tool_button(id, icon, tr(says), false);
        let percent = format!("{:.0}%", self.projects.maps[i].zoom * 100.);
        let reset = row()
            .id("map-reset")
            .role(Role::Button)
            .aria_label(tr("Reset to Actual Size"))
            .justify_center()
            .rounded(theme::round(5.))
            .h(px(20.))
            .w(px(40.))
            .text_size(px(10.5))
            .font_features(files::even_digits())
            .text_color(look().soft)
            .cursor_pointer()
            .hover(|s| s.bg(look().hover))
            .child(percent)
            .tooltip(tip(tr("Reset to Actual Size")))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.projects.maps[i].navigate(|m| m.zoom_to(1., m.room.get().center()));
                cx.notify()
            }));
        floating()
            .absolute()
            .right(px(6.))
            .bottom(px(6.))
            .child(tool("map-home", "scope", "Show This Checkout").on_click(cx.listener(home)))
            .child(
                tool(
                    "map-whole",
                    "arrow.up.left.and.arrow.down.right",
                    "Show the Whole Map",
                )
                .on_click(cx.listener(whole)),
            )
            .child(div().w(px(1.)).h(px(12.)).bg(look().line))
            .child(tool("map-out", "minus", "Zoom Out").on_click(cx.listener(zoom(0.8))))
            .child(reset)
            .child(tool("map-in", "plus", "Zoom In").on_click(cx.listener(zoom(1.25))))
    }
    pub(crate) fn close_map_wing(&mut self, i: usize) -> bool {
        if self.projects.maps[i].wing.is_some() {
            self.projects.maps[i].close_wing();
            true
        } else {
            false
        }
    }
    /// The scrollable "wing" flyout that unfolds to the right of a map edge's
    /// "commits" pill on hover or click. Clicking a commit jumps straight to
    /// History on that branch with the commit selected.
    fn map_wing(
        &self,
        i: usize,
        plan: &Arc<Plan>,
        colors: Palette,
        cx: &mut Cx,
    ) -> Option<AnyElement> {
        let map = &self.projects.maps[i];
        let wing = map.wing.as_ref()?;
        let edge_idx = wing.edge;
        let edge = plan.edges.get(edge_idx)?;
        if edge.commits.is_empty() {
            return None;
        }
        let history = map.history.clone()?;
        let &(ex, ey) = edge.points.last()?;
        let room = map.size();
        if room.0 <= 0. || room.1 <= 0. {
            return None;
        }
        let (at, zoom) = (map.at, map.zoom);
        let px_x = (ex - at.0) * zoom;
        let px_y = (ey - 31. - at.1) * zoom;
        let pill_h = 20. * zoom;
        let compact = zoom < READABLE;
        let pill_half = (if compact { 18. } else { 44. } * zoom).min(CARD.0 * zoom * 0.5);
        let pill_right = px_x + pill_half;

        const WING_HEAD: f32 = 30.;
        const WING_ROW: f32 = 40.;
        let count = edge.commits.len();
        let wing_w = (room.0 - 16.).clamp(180., 248.);
        let list_h = (count as f32 * WING_ROW).clamp(WING_ROW, 220.);
        let wing_h = (WING_HEAD + list_h + 8.).min((room.1 - 16.).max(92.));

        let max_left = (room.0 - wing_w - 6.).max(6.);
        let left = (pill_right + 4.).clamp(6., max_left);
        let top_pad = if room.1 - wing_h >= 68. { 32. } else { 6. };
        let max_top = (room.1 - wing_h - top_pad).max(6.);
        let top = (px_y + pill_h / 2. - wing_h / 2.).clamp(top_pad.min(max_top), max_top);
        let bridge = (left - pill_right).clamp(0., 12.);

        let t = look();
        let to_node = plan.nodes.get(edge.to)?;
        let color = colors.lane(to_node.lane);
        let to_name = to_node.cards.first().map(|card| match card {
            Card::Branch(name, ..) => name.to_string(),
            Card::Tree(root) => self.projects.index.checkout_name(root),
            Card::Tag(name, version) => version
                .as_ref()
                .map_or(name.to_string(), |v| trf("Version %@", &[v])),
        });
        let heading = match to_name {
            Some(branch) => format!("{} · {branch}", commits(count)),
            None => commits(count),
        };
        let close = tool_button("wing-close", "xmark", tr("Close"), false).on_click(cx.listener(
            move |app, _, _, cx| {
                cx.stop_propagation();
                let map = &mut app.projects.maps[i];
                if map.chosen_edge() == Some(edge_idx) {
                    map.chosen = None;
                }
                map.close_wing();
                cx.notify();
            },
        ));
        // Compute the owning branch once for the edge rather than running a
        // full reachability traversal per visible commit on every scroll frame.
        let wing_branch = history.branch_for(&map.root, edge.commits[0], plan, Some(edge.to));
        let top_hash = history.commits[edge.commits[0] as usize].hash.clone();
        let head_branch = wing_branch.clone();
        let head_hover = t.hover;
        let head = row()
            .h(px(WING_HEAD))
            .flex_shrink_0()
            .px(px(8.))
            .gap(px(6.))
            .border_b_1()
            .border_color(t.line)
            .child(div().size(px(7.)).flex_shrink_0().rounded_full().bg(color))
            .child(
                row()
                    .id("wing-heading")
                    .role(Role::Button)
                    .aria_label(format!("{heading} · {}", tr("Open in History")))
                    .flex_1()
                    .min_w_0()
                    .h(px(22.))
                    .px(px(4.))
                    .mx(px(-4.))
                    .rounded(theme::round(4.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(head_hover))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading.clone()),
                    )
                    .tooltip(tip(format!("{heading}\n{}", tr("Open in History"))))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.open_in_history(i, head_branch.clone(), top_hash.clone(), cx);
                    })),
            )
            .child(close);

        let edge_commits = edge.commits.clone();
        let remote = self.mapped(i).and_then(|(repo, _)| repo.remote.clone());
        let list = uniform_list(
            ("map-wing-list", i),
            count,
            cx.processor(move |app, range: Range<usize>, _, cx| {
                let ids: Vec<u32> = range
                    .filter_map(|n| edge_commits.get(n).copied())
                    .collect();
                app.ensure_avatars(
                    remote.clone(),
                    ids.iter()
                        .filter_map(|&c| history.commits.get(c as usize)),
                    cx,
                );
                ids.into_iter()
                    .filter_map(|c_id| {
                        let commit = history.commits.get(c_id as usize)?;
                        Some(app.wing_commit_row(i, commit, wing_branch.clone(), WING_ROW, cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&wing.scroll)
        .size_full();

        let card = row()
            .id(("map-wing-card", edge_idx))
            .size_full()
            .overflow_hidden()
            .rounded_r(theme::round(12.))
            .rounded_l(theme::round(6.))
            .bg(theme::over(t.panel, t.window))
            .border_1()
            .border_color(t.divider)
            .shadow_lg()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(|_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().w(px(2.5)).h_full().flex_shrink_0().bg(color))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(head)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .p(px(3.))
                            .child(self.scrolled(("map-wing-bar", i), list, &wing.scroll, cx)),
                    ),
            );

        Some(
            div()
                .id(("map-wing", i))
                .absolute()
                .left(px(left - bridge))
                .top(px(top))
                .w(px(wing_w + bridge))
                .h(px(wing_h))
                .pl(px(bridge))
                .on_hover(cx.listener(move |app, &on, _, cx| {
                    app.wing_card_hover(i, on, cx);
                }))
                .child(theme::arrive(
                    card,
                    ("map-wing-in", edge_idx),
                    point(-10., 0.),
                    t.theme.quick,
                ))
                .into_any_element(),
        )
    }
    fn wing_commit_row(
        &self,
        i: usize,
        c: &graph::Commit,
        branch: Option<graph::Branch>,
        height: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let sum = self.projects.maps[i].sums.get(&c.hash).copied();
        let hash_full = c.hash.clone();
        let short: String = hash_full.chars().take(7).collect();
        let day = platform::date(c.when.saturating_mul(1000), 4);
        let branch_label = branch
            .as_ref()
            .map(|b| b.name.clone())
            .or_else(|| self.mapped(i).map(|(_, tree)| tree.branch.clone()));
        let mut hint = vec![c.subject.to_string(), format!("{} · {short} · {day}", c.author)];
        if let Some(name) = branch_label {
            hint.push(format!("{} ({name})", tr("Open in History")));
        } else {
            hint.push(tr("Open in History"));
        }
        let hover = t.hover;
        let part = |sign: &str, n: usize, ink: Rgba| {
            (n > 0).then(|| div().text_color(ink).child(format!("{sign}{}", brief(n))))
        };
        let [added, removed, _] = sum.unwrap_or_default();
        let menu_hash = hash_full.clone();
        let menu_subject = c.subject.to_string();
        let menu_branch = branch.clone();
        row()
            .id(SharedString::from(format!("wing-{}", hash_full)))
            .role(Role::Button)
            .aria_label(format!("{} {short}", c.subject))
            .w_full()
            .h(px(height))
            .px(px(6.))
            .gap(px(7.))
            .rounded(theme::round(5.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(self.author_avatar(c, 20.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .child(c.subject.to_string()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.))
                            .text_color(t.soft)
                            .child(format!("{} · {day}", c.author)),
                    ),
            )
            .when(added + removed > 0, |d| {
                d.child(
                    row()
                        .flex_shrink_0()
                        .gap(px(4.))
                        .text_size(px(10.5))
                        .font_features(files::even_digits())
                        .children(part("+", added, t.added))
                        .children(part("−", removed, t.danger)),
                )
            })
            .tooltip(tip(hint.join("\n")))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.open_in_history(i, branch.clone(), hash_full.clone(), cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.commit_menu(
                        i,
                        menu_hash.clone(),
                        menu_subject.clone(),
                        menu_branch.clone(),
                        true,
                        w,
                        cx,
                    );
                }),
            )
    }
    /// What is chosen: how much it is, and its commits.
    fn map_details(&self, i: usize, plan: &Arc<Plan>, cx: &mut Cx) -> Option<Div> {
        let t = look();
        let map = &self.projects.maps[i];
        if map
            .wing
            .as_ref()
            .is_some_and(|w| map.chosen_edge() == Some(w.edge))
        {
            return None;
        }
        let picked = map.picked()?;
        let history = map.history.clone()?;
        let index = &self.projects.index;
        let named = |n: usize| {
            let node = &plan.nodes[n];
            let mut names = node.cards.iter().map(|card| match card {
                Card::Branch(name, ..) => name.to_string(),
                Card::Tree(root) => index.checkout_name(root),
                Card::Tag(name, version) => version
                    .as_ref()
                    .map_or(name.to_string(), |v| trf("Version %@", &[v])),
            });
            names.next().unwrap_or_else(|| {
                let hash = &history.commits[node.commit as usize].hash;
                hash.chars().take(7).collect()
            })
        };
        let node = match map.chosen.as_ref()? {
            Pick::Node(_) => plan.nodes.iter().position(|n| n.commit == picked[0]),
            Pick::Edge(..) => None,
        };
        let (title, about) = match node {
            Some(n) => {
                let cards = &plan.nodes[n].cards;
                let kind = match cards.first() {
                    Some(Card::Branch(..)) => "Last commit of the branch",
                    Some(Card::Tree(_)) => "Checked out here",
                    Some(Card::Tag(..)) => "Published from this commit",
                    None if plan.nodes[n].first => "First commit",
                    None => "Where branches part or meet",
                };
                (named(n), tr(kind))
            }
            None => {
                let edge = &plan.edges[map.chosen_edge()?];
                let when = |c: &u32| history.commits[*c as usize].when.saturating_mul(1000);
                let (old, new) = (
                    picked.iter().map(when).min()?,
                    picked.iter().map(when).max()?,
                );
                let day = |ms| platform::date(ms, 4).to_string();
                let (old, new) = (day(old), day(new));
                let days = if old == new {
                    old
                } else {
                    format!("{old} – {new}")
                };
                (
                    commits(picked.len()),
                    format!("{} → {}  •  {days}", named(edge.from), named(edge.to)),
                )
            }
        };
        let hashes = picked.iter().map(|&c| &history.commits[c as usize].hash);
        let known: Vec<_> = hashes.filter_map(|h| map.sums.get(h)).collect();
        let sum = |n: usize| known.iter().map(|s| s[n]).sum::<usize>();
        let part = |sign: &str, n: usize, ink: Rgba| {
            (n > 0).then(|| div().text_color(ink).child(format!("{sign}{}", n)))
        };
        let counting = known.len() < picked.len() && map.adding.is_some();
        let close = tool_button("map-close", "xmark", tr("Close"), false).on_click(cx.listener(
            move |app, _, _, cx| {
                cx.stop_propagation();
                app.pick(i, None, cx)
            },
        ));
        let head = row()
            .gap(px(8.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(t.soft)
                            .child(about),
                    ),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(7.))
                    .text_size(px(12.))
                    .font_features(files::even_digits())
                    .children(part("+", sum(0), t.added))
                    .children(part("−", sum(1), t.danger))
                    .when(counting, |d| d.child(div().text_color(t.soft).child("…"))),
            )
            .child(close);
        let focus_node = node.or_else(|| map.chosen_edge().map(|e| plan.edges[e].to));
        let detail_branch = history.branch_for(&map.root, picked[0], plan, focus_node);
        let top_hash = history.commits[picked[0] as usize].hash.clone();
        let detail_root = map.root.clone();
        let current_branch = index
            .at(&detail_root)
            .map(|(_, tree)| tree.branch.clone())
            .unwrap_or_default();

        // Contextual quick actions for the selected node or edge.
        let mut actions: Vec<AnyElement> = vec![];
        let action_pill = |id: SharedString, icon: &str, label: String, _accent: bool| {
            let hover = t.pressed;
            row()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .h(px(21.))
                .px(px(7.))
                .gap(px(4.))
                .rounded(theme::round(5.))
                .bg(t.button)
                .border_1()
                .border_color(t.divider)
                .hover(move |s| s.bg(hover))
                .cursor_pointer()
                .text_size(px(11.))
                .text_color(t.ink)
                .child(symbol(icon, 10.5, t.ink))
                .child(label)
        };
        {
            let b = detail_branch.clone();
            let h = top_hash.clone();
            actions.push(
                action_pill("map-act-history".into(), "clock", tr("History"), true)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.open_in_history(i, b.clone(), h.clone(), cx);
                    }))
                    .into_any_element(),
            );
        }
        if let Some(n) = node {
            // If this node carries a local branch that isn't currently checked out here, offer 1-click Switch or Open Worktree.
            if let Some(Card::Branch(label, true, _)) = plan.nodes[n]
                .cards
                .iter()
                .find(|c| matches!(c, Card::Branch(name, true, _) if **name != *current_branch))
            {
                let bname = label.to_string();
                let other_wt = index
                    .at(&detail_root)
                    .and_then(|(r, _)| r.checkout_of(&bname))
                    .filter(|t| t.root != detail_root)
                    .map(|t| (t.root.clone(), index.checkout_name(&t.root)));
                if let Some((wt_path, wt_name)) = other_wt {
                    actions.push(
                        action_pill(
                            "map-act-wt".into(),
                            WORKTREES,
                            trf("Open “%@”", &[&wt_name]),
                            false,
                        )
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.activate(i, cx);
                            app.open_tree(wt_path.clone(), "here", w, cx);
                        }))
                        .into_any_element(),
                    );
                } else {
                    let sw_root = detail_root.clone();
                    let sw_b = bname.clone();
                    actions.push(
                        action_pill("map-act-switch".into(), BRANCH, tr("Switch"), false)
                            .tooltip(tip(trf("Switch to “%@”", &[&bname])))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.switch_branch_now(sw_root.clone(), sw_b.clone(), w, cx);
                            }))
                            .into_any_element(),
                    );
                }
            } else if let Some(Card::Branch(label, false, true)) = plan.nodes[n]
                .cards
                .iter()
                .find(|c| matches!(c, Card::Branch(_, false, true)))
                && let Some(remote_ref) = history.remote_ref_for(plan.nodes[n].commit, label)
            {
                let co_root = detail_root.clone();
                let short_b = remote_ref
                    .split_once('/')
                    .map_or(remote_ref.as_str(), |(_, b)| b)
                    .to_owned();
                actions.push(
                    action_pill("map-act-checkout".into(), BRANCH, tr("Checkout"), false)
                        .tooltip(tip(trf("Checkout “%@”", &[&short_b])))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.checkout_remote_now(co_root.clone(), remote_ref.clone(), w, cx);
                        }))
                        .into_any_element(),
                );
            }
            let base_ref = plan.nodes[n]
                .cards
                .iter()
                .find_map(|c| match c {
                    Card::Branch(name, true, _) => Some(name.to_string()),
                    Card::Tag(name, _) => Some(name.to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| top_hash.chars().take(7).collect());
            let wt_root = detail_root.clone();
            actions.push(
                action_pill("map-act-new-wt".into(), WORKTREES, tr("New Worktree"), false)
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.new_worktree_from(wt_root.clone(), base_ref.clone(), false, w, cx);
                    }))
                    .into_any_element(),
            );
        }

        // All non-worktree refs on a multi-card node (e.g. multiple branches + tags).
        let mut ref_chips: Vec<AnyElement> = vec![];
        if let Some(n) = node
            && plan.nodes[n].cards.len() > 1
        {
            let commit_id = plan.nodes[n].commit;
            for (idx, card) in plan.nodes[n].cards.iter().enumerate() {
                match card {
                    Card::Branch(label, local, _remote) => {
                        let b = if *local {
                            Some(graph::Branch {
                                name: label.to_string(),
                                remote: false,
                            })
                        } else {
                            history
                                .remote_ref_for(commit_id, label)
                                .map(|name| graph::Branch { name, remote: true })
                        };
                        let h = top_hash.clone();
                        let hover = t.pressed;
                        ref_chips.push(
                            row()
                                .id(("map-ref-b", idx))
                                .role(Role::Button)
                                .h(px(19.))
                                .px(px(6.))
                                .gap(px(4.))
                                .rounded(theme::pill())
                                .bg(t.button)
                                .hover(move |s| s.bg(hover))
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(if *local { t.ink } else { t.soft })
                                .child(symbol(BRANCH, 9.5, t.accent_text))
                                .child(label.clone())
                                .tooltip(tip(tr("Open in History")))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.open_in_history(i, b.clone(), h.clone(), cx);
                                }))
                                .into_any_element(),
                        );
                    }
                    Card::Tag(name, version) => {
                        let label = version
                            .as_ref()
                            .map_or(name.clone(), |v| trf("Version %@", &[v]).into());
                        ref_chips.push(
                            row()
                                .h(px(19.))
                                .px(px(6.))
                                .gap(px(4.))
                                .rounded(theme::pill())
                                .bg(t.button)
                                .text_size(px(10.5))
                                .text_color(t.accent_text)
                                .child(symbol(
                                    if version.is_some() {
                                        "shippingbox"
                                    } else {
                                        "tag"
                                    },
                                    9.5,
                                    t.accent_text,
                                ))
                                .child(label)
                                .into_any_element(),
                        );
                    }
                    Card::Tree(_) => {}
                }
            }
        }

        let trees: Vec<_> = node
            .into_iter()
            .flat_map(|n| &plan.nodes[n].cards)
            .filter_map(|card| match card {
                Card::Tree(root) => Some(root),
                _ => None,
            })
            .enumerate()
            .map(|(n, root)| {
                let change_count = index.at(root).map_or(0, |(_, tree)| tree.changes.len());
                let says = index.at(root).map_or_else(Vec::new, |(_, tree)| told(tree));
                let says = if says.is_empty() {
                    tr("Clean")
                } else {
                    says.join(", ")
                };
                let to = root.clone();
                let changes_to = root.clone();
                let hover = t.hover;
                let pressed = t.pressed;
                row()
                    .id(("map-open", n))
                    .role(Role::Button)
                    .aria_label(format!("{} {}", tr("Open"), name(root)))
                    .min_h(px(26.))
                    .px(px(6.))
                    .gap(px(7.))
                    .rounded(theme::round(5.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(symbol("folder", 11., t.accent_text))
                    .child(div().flex_1().min_w_0().truncate().child(says))
                    .when(change_count > 0, |d| {
                        d.child(
                            row()
                                .id(("map-open-changes", n))
                                .role(Role::Button)
                                .aria_label(tr("View Changes"))
                                .h(px(20.))
                                .px(px(6.))
                                .gap(px(3.))
                                .rounded(theme::round(4.))
                                .text_color(t.accent_text)
                                .hover(move |s| s.bg(pressed))
                                .child(symbol(UNCOMMITTED, 10., t.accent_text))
                                .child(brief(change_count))
                                .tooltip(tip(tr("View Changes")))
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.open_inspector_tab(
                                        i,
                                        changes_to.clone(),
                                        ProjectTab::Changes,
                                        w,
                                        cx,
                                    );
                                })),
                        )
                    })
                    .child(div().text_color(t.soft).child(tr("Open")))
                    .tooltip(tip(paths::short(root)))
                    .on_click(cx.listener(move |app, e: &ClickEvent, w, cx| {
                        let mode = if e.modifiers().platform {
                            "tab"
                        } else {
                            "here"
                        };
                        app.activate(i, cx);
                        app.open_tree(to.clone(), mode, w, cx)
                    }))
            })
            .collect();
        let count = picked.len();
        let high = (count as f32).min(4.5) * LINE;
        let remote = self.mapped(i).and_then(|(repo, _)| repo.remote.clone());
        let list_branch = detail_branch;
        let list = uniform_list(
            ("map-commits", i),
            count,
            cx.processor(move |app, range: Range<usize>, _, cx| {
                let ids: Vec<u32> = range.filter_map(|n| picked.get(n).copied()).collect();
                app.ensure_avatars(
                    remote.clone(),
                    ids.iter()
                        .filter_map(|&c| history.commits.get(c as usize)),
                    cx,
                );
                ids.into_iter()
                    .filter_map(|c| {
                        let commit = history.commits.get(c as usize)?;
                        Some(app.commit_row(i, commit, list_branch.clone(), cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&map.scroll)
        .size_full();
        Some(
            col()
                .flex_shrink_0()
                .max_h(relative(0.6))
                .gap(px(6.))
                .text_size(px(11.5))
                .child(head)
                .when(!ref_chips.is_empty(), |d| {
                    d.child(row().flex_wrap().gap(px(4.)).children(ref_chips))
                })
                .when(!actions.is_empty(), |d| {
                    d.child(row().flex_wrap().gap(px(5.)).children(actions))
                })
                .children(trees)
                .child(div().h(px(high)).min_h_0().child(self.scrolled(
                    ("map-bar", i),
                    list,
                    &map.scroll,
                    cx,
                ))),
        )
    }
    fn commit_row(
        &self,
        i: usize,
        c: &graph::Commit,
        branch: Option<graph::Branch>,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let sum = self.projects.maps[i].sums.get(&c.hash).copied();
        let hash: String = c.hash.chars().take(7).collect();
        let day = platform::date(c.when.saturating_mul(1000), 4);
        let files = sum
            .filter(|s| s[2] > 0)
            .map(|s| counted(s[2], "1 file", "%d files"));
        let hint = [
            Some(c.subject.to_string()),
            files,
            Some(tr("Open in History")),
        ];
        let hint: Vec<_> = hint.into_iter().flatten().collect();
        let hash_full = c.hash.clone();
        let whole = c.hash.to_string();
        let menu_hash = hash_full.clone();
        let menu_subject = c.subject.to_string();
        let menu_branch = branch.clone();
        let hover = t.hover;
        let pressed = t.pressed;
        let part = |sign: &str, n: usize, ink: Rgba| {
            (n > 0).then(|| div().text_color(ink).child(format!("{sign}{}", brief(n))))
        };
        let [added, removed, _] = sum.unwrap_or_default();
        let copy_chip = row()
            .id(SharedString::from(format!("map-copy-{whole}")))
            .role(Role::Button)
            .aria_label(tr("Click to copy its ID"))
            .flex_shrink_0()
            .px(px(4.))
            .h(px(20.))
            .rounded(theme::round(4.))
            .text_color(t.soft)
            .text_size(px(10.5))
            .font_family(theme::MONO)
            .hover(move |s| s.bg(pressed))
            .child(hash.clone())
            .tooltip(tip(tr("Click to copy its ID")))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.copy_commit(whole.clone(), cx);
            }));
        row()
            .id(SharedString::from(hash_full.to_string()))
            .role(Role::Button)
            .aria_label(format!("{} {hash}", c.subject))
            .w_full()
            .h(px(LINE))
            .px(px(6.))
            .gap(px(8.))
            .rounded(theme::round(5.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(self.author_avatar(c, 18.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(c.subject.to_string()))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.5))
                            .text_color(t.soft)
                            .child(format!("{}  •  {day}", c.author)),
                    ),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(5.))
                    .text_size(px(11.))
                    .font_features(files::even_digits())
                    .children(part("+", added, t.added))
                    .children(part("−", removed, t.danger)),
            )
            .child(copy_chip)
            .tooltip(tip(hint.join("\n")))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.open_in_history(i, branch.clone(), hash_full.clone(), cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.commit_menu(
                        i,
                        menu_hash.clone(),
                        menu_subject.clone(),
                        menu_branch.clone(),
                        true,
                        w,
                        cx,
                    );
                }),
            )
    }
}
/// A group of controls over the map.
fn floating() -> Div {
    let t = look();
    row()
        .flex_shrink_0()
        .p(px(2.))
        .gap(px(2.))
        .rounded(theme::round(7.))
        .border_1()
        .border_color(t.line)
        .bg(theme::over(t.panel, t.window))
        .shadow_sm()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .occlude()
}
fn tool_button(id: &'static str, icon: &str, says: String, on: bool) -> Stateful<Div> {
    let t = look();
    let hover = t.hover;
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(says.clone())
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .size(px(20.))
        .cursor_pointer()
        .flex_shrink_0()
        .justify_center()
        .rounded(theme::round(5.))
        .hover(move |s| s.bg(hover))
        .when(on, |d| d.bg(t.pressed))
        .child(symbol(icon, 11., if on { t.accent_text } else { t.ink }))
        .tooltip(tip(says))
}

#[::core::prelude::v1::test]
fn a_zoom_keeps_its_anchor_on_every_frame() {
    let from = Camera {
        at: (-40., 10.),
        zoom: 0.5,
    };
    let to = Camera {
        at: (110., 250.),
        zoom: 2.,
    };
    for frame in 0..=20 {
        let view = from.toward(to, frame as f32 / 20.);
        assert!(((160. - view.at.0) * view.zoom - 100.).abs() < 0.001);
        assert!(((330. - view.at.1) * view.zoom - 160.).abs() < 0.001);
    }
}
