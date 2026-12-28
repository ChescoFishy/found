//! Info about a project: its history as a map. It is moved like one, with the
//! fingers or by dragging, and tells more about what is clicked.
mod graph;
use super::*;
pub use graph::View;
use graph::{Card, History, Plan, Scope, Sum, APART, CARD, DOT, TOP};
use locale::trf;
use std::{cell::Cell, ops::Range, rc::Rc};
use theme::look;
use ui::{brief, counted, told, worktree_name, WORKTREES};
use view::*;

const BRANCH: &str = "arrow.triangle.branch";
/// How large it can be drawn, and from where on the names can be read.
const ZOOM: std::ops::RangeInclusive<f32> = 0.2..=2.;
const READABLE: f32 = 0.7;
/// Commits whose changes are added up at a time, until something else is chosen.
const PART: usize = 60;
const LINE: f32 = 38.;

/// Kept by what they are, since the next plan has others in their places.
#[derive(Clone, PartialEq, Debug)]
enum Pick {
    Node(Box<str>),
    Edge(Box<str>, Box<str>),
}
#[derive(Default)]
pub struct Map {
    /// The project, and what its branches were at.
    of: Option<(PathBuf, u64)>,
    root: PathBuf,
    history: Option<Arc<History>>,
    plan: Option<(View, Arc<Plan>)>,
    error: Option<String>,
    /// The place on the map in the upper left corner.
    at: (f32, f32),
    zoom: f32,
    placed: bool,
    room: Rc<Cell<Bounds<Pixels>>>,
    chosen: Option<Pick>,
    /// The edge under the pointer.
    over: Option<usize>,
    sums: HashMap<Box<str>, Sum>,
    reading: Option<Task<()>>,
    adding: Option<Task<()>>,
    /// How much room there was when what is chosen was last brought into view.
    looked: (f32, f32),
    scroll: UniformListScrollHandle,
}
impl Map {
    fn size(&self) -> (f32, f32) {
        let room = self.room.get().size;
        (room.width.into(), room.height.into())
    }
    fn plan(&self) -> Option<&Arc<Plan>> {
        self.plan.as_ref().map(|(_, plan)| plan)
    }
    /// Where on the map something in the window is.
    fn under(&self, p: Point<Pixels>) -> (f32, f32) {
        let p = p - self.room.get().origin;
        (
            self.at.0 + f32::from(p.x) / self.zoom,
            self.at.1 + f32::from(p.y) / self.zoom,
        )
    }
    /// Some of it always stays in sight.
    fn move_to(&mut self, x: f32, y: f32) {
        let Some(size) = self.plan().map(|p| p.size) else {
            return;
        };
        let room = self.size();
        let within = |at: f32, size: f32, room: f32| {
            let room = room / self.zoom;
            at.clamp(-room * 0.6, (size - room * 0.4).max(-room * 0.6))
        };
        self.at = (within(x, size.0, room.0), within(y, size.1, room.1))
    }
    /// What is under `p` stays there.
    fn zoom_to(&mut self, zoom: f32, p: Point<Pixels>) {
        let held = self.under(p);
        self.zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
        let now = self.under(p);
        self.move_to(self.at.0 + held.0 - now.0, self.at.1 + held.1 - now.1)
    }
    /// As much as there is room for, without space that could show something.
    fn show(&mut self, zoom: f32, middle: (f32, f32)) {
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
                false if start => (TOP - DOT - 39. / self.zoom).min(0.),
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
        self.move_to(at.0, at.1)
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
        let chosen = self
            .chosen
            .as_ref()
            .filter(|p| matches!(p, Pick::Edge(..)))?;
        (0..self.plan()?.edges.len()).find(|&n| self.pick_of(n).as_ref() == Some(chosen))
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
        self.over = None;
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
    /// Called while drawing, for each pane whose details are on show.
    pub fn chart(&mut self, i: usize, cx: &mut Cx) {
        if !self.shows_map(i) {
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
                            map.history = Some(Arc::new(history));
                            map.replan(view);
                            if let Some((hash, before)) = kept
                                && let Some(plan) = map.plan().cloned()
                                && let Some(n) =
                                    plan.nodes.iter().find(|n| map.hash(n.commit) == hash)
                            {
                                let (x, y) = map.at;
                                map.move_to(x + n.middle.0 - before.0, y + n.middle.1 - before.1)
                            }
                            app.add_up(i, cx)
                        }
                        Err(e) => map.error = Some(e),
                    }
                    cx.notify()
                })
                .ok();
            }))
        }
        if map.plan.as_ref().is_some_and(|(of, _)| *of != view) {
            map.replan(view)
        }
    }
    fn pick(&mut self, i: usize, what: Option<Pick>, cx: &mut Cx) {
        let map = &mut self.projects.maps[i];
        map.chosen = if map.chosen == what { None } else { what };
        map.scroll = Default::default();
        self.add_up(i, cx);
        cx.notify()
    }
    /// What the chosen commits changed, a part at a time.
    fn add_up(&mut self, i: usize, cx: &mut Cx) {
        let map = &mut self.projects.maps[i];
        map.adding = None;
        let all = map.picked().unwrap_or_default().into_iter();
        let mut hashes: Vec<_> = all.map(|c| map.hash(c)).collect();
        hashes.retain(|h| !map.sums.contains_key(h));
        if hashes.is_empty() {
            return;
        }
        let root = map.root.clone();
        map.adding = Some(cx.spawn(async move |this, cx| {
            for part in hashes.chunks(PART) {
                let (root, part) = (root.clone(), part.to_vec());
                let task = cx
                    .background_executor()
                    .spawn(async move { graph::sums(&root, &part) });
                let Ok(sums) = task.await else { break };
                let still = this.update(cx, |app, cx| {
                    app.projects.maps[i].sums.extend(sums);
                    cx.notify()
                });
                if still.is_err() {
                    return;
                }
            }
            this.update(cx, |app, cx| {
                app.projects.maps[i].adding = None;
                cx.notify()
            })
            .ok();
        }))
    }
    /// The map follows the pointer that holds it.
    pub fn drag_map(&mut self, i: usize, from: Point<Pixels>, at: (f32, f32), now: Point<Pixels>) {
        let map = &mut self.projects.maps[i];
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

    /// The map or what is in the folder.
    pub fn map_switch(&self, i: usize, cx: &mut Cx) -> Option<Div> {
        let (repo, tree) = self.mapped(i)?;
        let t = look();
        let on = self.shows_map(i);
        let (root, remote) = (tree.root.clone(), repo.remote.is_some());
        let choice = |label: &'static str, on: bool, hidden: bool, cx: &mut Cx| {
            self.map_choice(label, on, cx, move |p| p.map_hidden = hidden)
        };
        let choices = row()
            .p(px(2.))
            .gap(px(2.))
            .rounded(theme::round(7.))
            .bg(t.button)
            .child(choice("Map", on, false, cx))
            .child(choice("Contents", !on, true, cx));
        let global = self.projects.index.prefs.map.scope != Scope::Local;
        let fetch = (on && remote && global).then(|| {
            tool_button("map-fetch", "arrow.down.circle", tr("Fetch…"), false).on_click(
                cx.listener(move |app, _, w, cx| {
                    app.target_tree(&root);
                    app.tree_action("Fetch", w, cx)
                }),
            )
        });
        Some(
            row()
                .flex_shrink_0()
                .justify_between()
                .text_size(px(11.5))
                .child(choices)
                .children(fetch),
        )
    }
    fn map_choice(
        &self,
        label: &'static str,
        on: bool,
        cx: &mut Cx,
        change: impl Fn(&mut Preferences) + 'static,
    ) -> Stateful<Div> {
        let t = look();
        row()
            .id(label)
            .role(Role::RadioButton)
            .aria_label(tr(label))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .h(px(20.))
            .px(px(8.))
            .rounded(theme::round(5.))
            .text_color(if on { t.ink } else { t.soft })
            .when(on, |d| d.bg(t.pressed))
            .child(tr(label))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.configure(cx, &change);
                cx.notify()
            }))
    }
    pub fn map_view(&mut self, i: usize, cx: &mut Cx) -> Div {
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
        map.look_after();
        let map = &self.projects.maps[i];
        let (seen, app) = (map.room.clone(), cx.entity());
        let measure = canvas(
            move |b, w, cx| {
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
        let Some(plan) = map.plan().cloned() else {
            let why = map.error.clone().unwrap_or_else(|| tr("Reading history…"));
            return col().size_full().child(sheet.child(words(why)));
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
                map.zoom_to(map.zoom * (1. + e.delta).clamp(0.5, 2.), e.position);
                cx.notify()
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    app.grab = Some(Grab::Map(i, e.position, app.projects.maps[i].at));
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(move |app, e: &MouseMoveEvent, _, cx| {
                let map = &mut app.projects.maps[i];
                let (x, y) = map.under(e.position);
                let over = map.plan().and_then(|p| p.edge_at(x, y, 7. / map.zoom));
                if std::mem::replace(&mut map.over, over) != over {
                    cx.notify()
                }
            }))
            .on_hover(cx.listener(move |app, on: &bool, _, cx| {
                if !on && app.projects.maps[i].over.take().is_some() {
                    cx.notify()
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
        let lines = self.map_lines(i, &plan, edge);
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
            if seen(x - half..x + half, y - 40f32..y) {
                things.push(self.edge_label(i, n, e, edge == Some(n), back, cx))
            }
        }
        for (n, node) in plan.nodes.iter().enumerate() {
            let (x, y) = node.middle;
            let (w, h) = (CARD.0 / 2., node.height / 2.);
            if seen(x - w..x + w + 60., y - h..y + h) {
                things.push(self.node_view(i, n, node, back, cx))
            }
        }
        let sheet = sheet
            .child(lines)
            .children(things)
            .children(self.map_scope(i, cx))
            .child(self.map_tools(i, branch, cx));
        col()
            .size_full()
            .gap(px(8.))
            .child(sheet)
            .children(self.map_details(i, &plan, cx))
    }
    /// All the lines at once, under the cards.
    fn map_lines(&self, i: usize, plan: &Arc<Plan>, chosen: Option<usize>) -> Canvas<()> {
        let t = look();
        let map = &self.projects.maps[i];
        let (at, zoom, over, plan) = (map.at, map.zoom, map.over, plan.clone());
        canvas(
            |_, _, _| {},
            move |room, _, w, _| {
                let place = |p: &(f32, f32)| {
                    room.origin + point(px((p.0 - at.0) * zoom), px((p.1 - at.1) * zoom))
                };
                let mut draw = |points: &[(f32, f32)], width: f32, dashes: bool, ink: Rgba| {
                    let points: Vec<_> = points.iter().map(place).collect();
                    let (Some(first), Some(last)) = (points.first(), points.last()) else {
                        return;
                    };
                    let (mut low, mut high) = (*first, *first);
                    for p in &points {
                        low = low.min(p);
                        high = high.max(p)
                    }
                    if high.x < room.left()
                        || high.y < room.top()
                        || low.x > room.right()
                        || low.y > room.bottom()
                    {
                        return;
                    }
                    let mut path = PathBuilder::stroke(px(width));
                    if dashes {
                        path = path.dash_array(&[px(4.), px(3.)])
                    }
                    path.move_to(*first);
                    for three in points.windows(3) {
                        let [a, corner, b] = three else { continue };
                        // Round, but never more than half of the way there.
                        let near = |to: &Point<Pixels>| {
                            let way = *to - *corner;
                            let long = f32::from(way.x).hypot(way.y.into()).max(0.01);
                            *corner + way * ((9. * zoom).min(long / 2.) / long)
                        };
                        path.line_to(near(a));
                        path.curve_to(near(b), *corner)
                    }
                    path.line_to(*last);
                    if let Ok(path) = path.build() {
                        w.paint_path(path, ink)
                    }
                };
                let width = (1.5 * zoom).clamp(1., 2.5);
                for (from, to, points) in &plan.merges {
                    let lit = chosen.is_none()
                        && over.is_some_and(|e| [*from, *to].contains(&plan.edges[e].to));
                    let ink = if lit { t.soft } else { t.faint };
                    draw(points, width * 0.8, true, ink);
                    // It says which one has the other.
                    if let [.., before, end] = points[..] {
                        let side = if before.0 > end.0 { 5. } else { -5. };
                        let tip = |x: f32, y: f32| (end.0 + side * x, end.1 + y);
                        draw(&[tip(1., -4.), end, tip(1., 4.)], width, false, ink)
                    }
                }
                for (n, e) in plan.edges.iter().enumerate() {
                    if [chosen, over].contains(&Some(n)) {
                        continue;
                    }
                    let ink = match (e.unpushed, e.away) {
                        (true, _) => t.accent,
                        (_, true) => theme::part(t.soft, t.soft.a * 0.5),
                        _ => t.soft,
                    };
                    draw(&e.points, width, e.unpushed, ink)
                }
                for n in [over, chosen].into_iter().flatten() {
                    if let Some(e) = plan.edges.get(n) {
                        draw(&e.points, width + 1.5, false, t.accent)
                    }
                }
            },
        )
        .absolute()
        .size_full()
    }
    fn edge_label(
        &self,
        i: usize,
        n: usize,
        e: &graph::Edge,
        on: bool,
        back: Rgba,
        cx: &mut Cx,
    ) -> AnyElement {
        let t = look();
        let map = &self.projects.maps[i];
        let (at, zoom) = (map.at, map.zoom);
        let (x, y) = e.points[e.points.len() - 1];
        let lit = on || map.over == Some(n);
        let said = commits(e.commits.len());
        let (sign, hint) = match (e.unpushed, e.away) {
            (true, _) => ("↑ ", Some("Not pushed yet")),
            (_, true) => ("↓ ", Some("Only on the remote")),
            _ => ("", None),
        };
        let ink = match (on, e.unpushed || lit) {
            (true, _) => t.on_accent,
            (_, true) => t.accent_text,
            _ => t.soft,
        };
        let hint = hint.map(tr);
        let label = hint
            .iter()
            .fold(said.clone(), |said, hint| format!("{said}. {hint}"));
        row()
            .absolute()
            .left(px((x - CARD.0 / 2. - at.0) * zoom))
            .top(px((y - 29. - at.1) * zoom))
            .w(px(CARD.0 * zoom))
            .h(px(17. * zoom))
            .justify_center()
            .child(
                row()
                    .id(("map-edge", n))
                    .role(Role::Button)
                    .aria_label(label)
                    .h_full()
                    .px(px(6. * zoom))
                    .rounded_full()
                    .whitespace_nowrap()
                    .bg(if on { t.accent_fill } else { back })
                    .text_color(ink)
                    .text_size(px(10.5 * zoom))
                    .font_features(files::even_digits())
                    .cursor_pointer()
                    .child(format!("{sign}{said}"))
                    .when_some(hint, |d, hint| d.tooltip(tip(hint)))
                    .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if is_still(e) {
                            let pick = app.projects.maps[i].pick_of(n);
                            app.pick(i, pick, cx)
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
        back: Rgba,
        cx: &mut Cx,
    ) -> AnyElement {
        let t = look();
        let map = &self.projects.maps[i];
        let (at, zoom) = (map.at, map.zoom);
        let (x, y) = node.middle;
        let hash = map.hash(node.commit);
        let on = map.chosen == Some(Pick::Node(hash.clone()));
        let choose = cx.listener(move |app: &mut Browser, e: &ClickEvent, _, cx| {
            cx.stop_propagation();
            if is_still(e) {
                app.pick(i, Some(Pick::Node(hash.clone())), cx)
            }
        });
        let place = col()
            .id(("map-node", n))
            .absolute()
            .top(px((y - node.height / 2. - at.1) * zoom))
            .cursor_pointer()
            .on_click(choose);
        if node.cards.is_empty() {
            let dot = div()
                .size(px(DOT * zoom))
                .rounded_full()
                .border(px((2. * zoom).max(1.)))
                .border_color(if on { t.accent } else { t.soft })
                .bg(if on { t.accent } else { back });
            let cut = map.history.as_ref().is_some_and(|h| h.cut);
            let first = node.first.then(|| {
                div()
                    .absolute()
                    .left(px((DOT + 7.) * zoom))
                    .top(px(-1. * zoom))
                    .whitespace_nowrap()
                    .text_size(px(10.5 * zoom))
                    .line_height(px(14. * zoom))
                    .text_color(t.soft)
                    .child(tr(if cut { "Older commits" } else { "First commit" }))
            });
            return place
                .left(px((x - DOT / 2. - at.0) * zoom))
                .child(dot)
                .children(first)
                .into_any_element();
        }
        let index = &self.projects.index;
        let known = index.at(&map.root);
        let here = known.map_or("", |(_, tree)| tree.branch.as_str());
        let remote = map.history.as_ref().is_some_and(|h| h.has_remote);
        let cards = node.cards.iter().map(|card| {
            let (icon, words, ends, ink, hint);
            let mut mine = false;
            match card {
                Card::Branch(name, local, there) => {
                    icon = BRANCH;
                    words = name.clone();
                    mine = *local && **name == *here;
                    ink = if *local { t.ink } else { t.soft };
                    ends = there.then(|| symbol("cloud", 10. * zoom, t.soft).into_any_element());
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
                    mine = *root == map.root;
                    ink = t.ink;
                    let changes = found.map_or(0, |(_, tree)| tree.changes.len());
                    ends = (changes > 0).then(|| {
                        let dot = div().size(px(5. * zoom)).rounded_full().bg(t.accent_text);
                        row()
                            .gap(px(3. * zoom))
                            .text_color(t.accent_text)
                            .child(dot)
                            .child(brief(changes))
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
            let quiet = matches!(card, Card::Tag(..));
            row()
                .id(SharedString::from(format!("{words}{icon}")))
                .w(px(CARD.0 * zoom))
                .h(px(CARD.1 * zoom))
                .px(px(8. * zoom))
                .gap(px(6. * zoom))
                .rounded(theme::round(7. * zoom))
                .border_1()
                .border_color(match (on, mine) {
                    (true, _) | (_, true) => t.accent,
                    _ if quiet => rgba(0),
                    _ => t.line,
                })
                .bg(theme::over(
                    if quiet {
                        theme::part(t.accent, 0.12)
                    } else {
                        t.field
                    },
                    back,
                ))
                .text_color(ink)
                .child(symbol(
                    icon,
                    11. * zoom,
                    if mine { t.accent_text } else { ink },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis_middle()
                        .child(words),
                )
                .children(ends.map(|d| div().flex_shrink_0().child(d)))
                .tooltip(tip(hint))
        });
        place
            .left(px((x - CARD.0 / 2. - at.0) * zoom))
            .gap(px(APART * zoom))
            .text_size(px(11.5 * zoom))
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
                self.map_choice(label, view.scope == scope, cx, move |p| p.map.scope = scope)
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
                map.zoom_to(map.zoom * by, map.room.get().center());
                cx.notify()
            }
        };
        let whole = move |app: &mut Browser, _: &ClickEvent, _: &mut Window, cx: &mut Cx| {
            cx.stop_propagation();
            let map = &mut app.projects.maps[i];
            map.show(map.fitting(), (0., 0.));
            cx.notify()
        };
        let home = move |app: &mut Browser, _: &ClickEvent, _: &mut Window, cx: &mut Cx| {
            cx.stop_propagation();
            let map = &mut app.projects.maps[i];
            map.go_home(&branch, map.zoom.max(0.9));
            cx.notify()
        };
        let tool =
            |id: &'static str, icon: &str, says: &str| tool_button(id, icon, tr(says), false);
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
            .child(tool("map-out", "minus", "Zoom Out").on_click(cx.listener(zoom(0.8))))
            .child(tool("map-in", "plus", "Zoom In").on_click(cx.listener(zoom(1.25))))
    }
    /// What is chosen: how much it is, and its commits.
    fn map_details(&self, i: usize, plan: &Arc<Plan>, cx: &mut Cx) -> Option<Div> {
        let t = look();
        let map = &self.projects.maps[i];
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
                let when = |c: &u32| history.commits[*c as usize].when * 1000;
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
                    .children(part("+", sum(0), t.accent_text))
                    .children(part("−", sum(1), t.danger))
                    .when(counting, |d| d.child(div().text_color(t.soft).child("…"))),
            )
            .child(close);
        let trees: Vec<_> = node
            .into_iter()
            .flat_map(|n| &plan.nodes[n].cards)
            .filter_map(|card| match card {
                Card::Tree(root) => Some(root),
                _ => None,
            })
            .enumerate()
            .map(|(n, root)| {
                let says = index.at(root).map_or_else(Vec::new, |(_, tree)| told(tree));
                let says = if says.is_empty() {
                    tr("Clean")
                } else {
                    says.join(", ")
                };
                let to = root.clone();
                let hover = t.hover;
                row()
                    .id(("map-open", n))
                    .role(Role::Button)
                    .aria_label(format!("{} {}", tr("Open"), name(root)))
                    .min_h(px(26.))
                    .px(px(6.))
                    .gap(px(7.))
                    .rounded(theme::round(5.))
                    .hover(move |s| s.bg(hover))
                    .child(symbol("folder", 11., t.accent_text))
                    .child(div().flex_1().min_w_0().truncate().child(says))
                    .child(div().text_color(t.accent_text).child(tr("Open")))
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
        let list = uniform_list(
            ("map-commits", i),
            count,
            cx.processor(move |app, range: Range<usize>, _, cx| {
                let rows = range.filter_map(|n| picked.get(n));
                rows.map(|&c| app.commit_row(i, &history.commits[c as usize], cx))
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
                .children(trees)
                .child(div().h(px(high)).min_h_0().child(self.scrolled(
                    ("map-bar", i),
                    list,
                    &map.scroll,
                    cx,
                ))),
        )
    }
    fn commit_row(&self, i: usize, c: &graph::Commit, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let sum = self.projects.maps[i].sums.get(&c.hash).copied();
        let hash: String = c.hash.chars().take(7).collect();
        let day = platform::date(c.when * 1000, 4);
        let files = sum
            .filter(|s| s[2] > 0)
            .map(|s| counted(s[2], "1 file", "%d files"));
        let hint = [
            Some(c.subject.to_string()),
            files,
            Some(tr("Click to copy its ID")),
        ];
        let hint: Vec<_> = hint.into_iter().flatten().collect();
        let whole = c.hash.to_string();
        let hover = t.hover;
        let part = |sign: &str, n: usize, ink: Rgba| {
            (n > 0).then(|| div().text_color(ink).child(format!("{sign}{}", brief(n))))
        };
        let [added, removed, _] = sum.unwrap_or_default();
        row()
            .id(SharedString::from(whole.clone()))
            .role(Role::Button)
            .aria_label(format!("{} {hash}", c.subject))
            .w_full()
            .h(px(LINE))
            .px(px(6.))
            .gap(px(8.))
            .rounded(theme::round(5.))
            .hover(move |s| s.bg(hover))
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
                            .child(format!("{hash}  •  {}  •  {day}", c.author)),
                    ),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(5.))
                    .text_size(px(11.))
                    .font_features(files::even_digits())
                    .children(part("+", added, t.accent_text))
                    .children(part("−", removed, t.danger)),
            )
            .tooltip(tip(hint.join("\n")))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.copy_commit(whole.clone(), cx)
            }))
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
        .flex_shrink_0()
        .justify_center()
        .rounded(theme::round(5.))
        .hover(move |s| s.bg(hover))
        .when(on, |d| d.bg(t.pressed))
        .child(symbol(icon, 11., if on { t.accent_text } else { t.ink }))
        .tooltip(tip(says))
}
