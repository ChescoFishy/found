use super::*;
use history::History;
use serde::{Deserialize, Serialize};
use settings::ShelfAction;
use theme::{TabStyle, look};
use view::*;
#[derive(Default)]
pub struct Shelf(pub Vec<(PathBuf, bool)>);
impl Global for Shelf {}
/// Put files on the shelf, each only once, preserving whether each is a directory.
pub fn keep(mut files: Vec<(PathBuf, bool)>, cx: &mut App) {
    // What is only in an archive is nowhere for other apps to take it from.
    files.retain(|(p, _)| !archive::is_inside(p));
    cx.global_mut::<Shelf>().add(files);
}
/// Put paths from an external drop on the shelf, resolving directory flags off
/// the UI thread unless this drag came from another Found window.
fn keep_external(paths: Vec<PathBuf>, cx: &mut App) {
    let initial: Vec<_> = paths.iter().cloned().map(|p| (p, false)).collect();
    keep(initial, cx);
    let task = cx.background_executor().spawn(async move {
        paths
            .into_iter()
            .map(|p| {
                let is_dir = p.is_dir();
                (p, is_dir)
            })
            .collect::<Vec<_>>()
    });
    cx.spawn(async move |cx| {
        let resolved = task.await;
        cx.update(|cx| {
            if cx.global::<Shelf>().needs_dir_update(&resolved) {
                cx.global_mut::<Shelf>().set_dirs(resolved);
            }
        });
    })
    .detach();
}
impl Shelf {
    pub fn paths(&self) -> Vec<PathBuf> {
        self.0.iter().map(|(p, _)| p.clone()).collect()
    }
    fn add(&mut self, files: Vec<(PathBuf, bool)>) {
        let mut seen: HashMap<PathBuf, usize> = self
            .0
            .iter()
            .enumerate()
            .map(|(i, (p, _))| (p.clone(), i))
            .collect();
        for (path, is_dir) in files {
            if let Some(&i) = seen.get(&path) {
                self.0[i].1 |= is_dir;
            } else {
                seen.insert(path.clone(), self.0.len());
                self.0.push((path, is_dir));
            }
        }
    }
    fn needs_dir_update(&self, resolved: &[(PathBuf, bool)]) -> bool {
        resolved.iter().any(|(path, is_dir)| {
            self.0
                .iter()
                .any(|(existing, cur)| existing == path && cur != is_dir)
        })
    }
    fn set_dirs(&mut self, resolved: Vec<(PathBuf, bool)>) {
        let map: HashMap<PathBuf, bool> = resolved.into_iter().collect();
        for (path, is_dir) in &mut self.0 {
            if let Some(&resolved_dir) = map.get(path) {
                *is_dir = resolved_dir;
            }
        }
    }
    fn drag_all(&self) -> drag::Drag {
        drag::Drag::shelf(self.0.iter().cloned())
    }
}
#[::core::prelude::v1::test]
fn shelf_drag_includes_each_dropped_path_once_in_order() {
    let mut shelf = Shelf::default();
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    shelf.add(vec![(folder.clone(), true), (folder.clone(), true)]);
    assert_eq!(shelf.0.len(), 1);
    shelf.add(vec![(file.clone(), false), (folder.clone(), true)]);
    assert_eq!(shelf.0.len(), 2);
    let drag = shelf.drag_all();
    assert_eq!(drag.paths(), [folder.clone(), file.clone()]);
    assert_eq!(&*drag.files, &[(folder, true), (file, false)]);
    assert!(drag.has_dir());
}
#[::core::prelude::v1::test]
fn shelf_preserves_and_updates_directory_flags() {
    let mut shelf = Shelf::default();
    let app = PathBuf::from("/Applications/Found.app");
    let dir = PathBuf::from("/tmp/folder");
    let file = PathBuf::from("/tmp/readme.txt");
    shelf.add(vec![
        (app.clone(), false),
        (dir.clone(), true),
        (file.clone(), false),
    ]);
    assert!(shelf.needs_dir_update(&[(app.clone(), true)]));
    shelf.set_dirs(vec![(app.clone(), true), (file.clone(), false)]);
    assert!(!shelf.needs_dir_update(&[(app.clone(), true)]));
    assert_eq!(
        &*shelf.drag_all().files,
        &[(app, true), (dir, true), (file, false)]
    );
}
/// Both the toolbar icon and the open shelf collect paths without transferring files.
pub fn shelf_target(cell: Stateful<Div>, cx: &mut Cx) -> Stateful<Div> {
    let wash = Rgba {
        a: 0.18,
        ..look().accent
    };
    shelf_receiver(
        cell.drag_over::<drag::Drag>(move |s, _, _, _| s.bg(wash))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(wash)),
        cx,
    )
}
pub fn shelf_receiver(cell: Stateful<Div>, cx: &mut Cx) -> Stateful<Div> {
    cell.on_mouse_move(|_, _, _| {
        if platform::file_drag::is_hovering_native_drag() {
            platform::file_drag::claim_drop_op(platform::file_drag::DropOp::Copy);
        }
    })
    .on_drop(cx.listener(|_, d: &drag::Drag, _, cx| {
        cx.stop_propagation();
        platform::file_drag::accept_drop();
        keep(d.files.iter().cloned().collect(), cx)
    }))
    .on_drop(cx.listener(|app, d: &ExternalPaths, _, cx| {
        cx.stop_propagation();
        platform::file_drag::accept_drop();
        if let Some((files, _)) = platform::file_drag::active_drag_for_external() {
            return keep(files.iter().cloned().collect(), cx);
        }
        platform::with_stored(d.0.to_vec(), app, cx, |_, paths, cx| {
            keep_external(paths, cx)
        })
    }))
}
/// Take away what is no longer there, without waiting for a slow disk.
pub fn prune_shelf(cx: &mut Cx) {
    prune_shelf_app(cx)
}
pub fn prune_shelf_app(cx: &mut App) {
    let files = cx.global::<Shelf>().paths();
    if files.is_empty() {
        return;
    }
    let task = cx.background_executor().spawn(async move {
        let mut gone = HashSet::new();
        let mut dirs = Vec::new();
        for p in files {
            if p.symlink_metadata().is_err() {
                gone.insert(p);
            } else {
                let is_dir = p.is_dir();
                dirs.push((p, is_dir));
            }
        }
        (gone, dirs)
    });
    cx.spawn(async move |cx| {
        let (gone, dirs) = task.await;
        cx.update(|cx| {
            let changed = !gone.is_empty() || cx.global::<Shelf>().needs_dir_update(&dirs);
            if changed {
                let shelf = cx.global_mut::<Shelf>();
                if !gone.is_empty() {
                    shelf.0.retain(|(p, _)| !gone.contains(p));
                }
                shelf.set_dirs(dirs);
            }
        });
    })
    .detach()
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Tab {
    panes: Vec<History>,
    active: usize,
    inspector: bool,
    sidebar_hidden: bool,
}
impl Tab {
    fn path(&self) -> &Path {
        &self.panes[self.active].path
    }
    fn new(path: PathBuf) -> Self {
        Self {
            panes: vec![History::at(path)],
            ..Default::default()
        }
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Tabs {
    pub open: Vec<Tab>,
    pub index: usize,
    /// Where the window is: left, top, width, height.
    #[serde(default)]
    pub place: Option<[f32; 4]>,
    #[serde(skip)]
    /// With where each of them was.
    closed: Vec<(usize, Tab)>,
    /// The tab files are being held over.
    #[serde(skip)]
    over: Option<usize>,
}
impl Tabs {
    /// Whether a tab has a folder open, or something inside of it.
    pub fn are_in(&self, root: &Path) -> bool {
        let mut panes = self.open.iter().flat_map(|t| &t.panes);
        panes.any(|h| h.path.starts_with(root))
    }
    pub fn new(path: PathBuf) -> Self {
        Self {
            open: vec![Tab::new(path)],
            ..Default::default()
        }
    }
    /// Whether a folder moved that is shown in one of them.
    pub fn follow(&mut self, moves: &load::Moves) -> bool {
        let closed = self.closed.iter_mut().map(|(_, t)| t);
        let all = self.open.iter_mut().chain(closed);
        let mut found = false;
        for h in all.flat_map(|t| &mut t.panes) {
            found |= h.follow(moves)
        }
        found
    }
    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }
    pub fn initial(&self) -> PathBuf {
        self.open[self.index].path().to_owned()
    }
    pub fn read() -> Vec<Self> {
        std::fs::read(settings::data_dir().join("windows.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Self>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|w| {
                w.index < w.open.len()
                    && w.open.iter().all(|t| {
                        t.active < t.panes.len()
                            && t.panes.len() <= 2
                            && t.panes.iter().all(|p| p.path.is_absolute())
                    })
            })
            .collect()
    }
}
/// Every open window with what to restore of it, in the order they opened.
#[derive(Default)]
pub struct Windows {
    windows: Vec<(WindowId, Tabs)>,
    pub settings: Option<AnyWindowHandle>,
    pub opening_settings: bool,
    pub intro: Option<AnyWindowHandle>,
    pub opening_intro: bool,
    pub access: Option<AnyWindowHandle>,
    /// To open once the introduction is over.
    pub waiting: Option<Vec<Tabs>>,
    /// From the last time, while Found runs without anybody having looked at it.
    pub asleep: Vec<Tabs>,
    pub quitting: bool,
}
impl Global for Windows {}
impl Windows {
    pub fn save_all(cx: &App) {
        static WRITER: std::sync::LazyLock<std::sync::mpsc::Sender<Vec<Tabs>>> =
            std::sync::LazyLock::new(|| settings::writer("windows.json"));
        let kept = if cx.global::<Settings>().no_restore {
            vec![]
        } else {
            let Self {
                windows, asleep, ..
            } = cx.global::<Self>();
            let open = windows.iter().map(|(_, tabs)| tabs);
            asleep.iter().chain(open).cloned().collect()
        };
        let _ = WRITER.send(kept);
    }
    fn keep(&mut self, id: WindowId, tabs: Tabs) {
        match self.windows.iter_mut().find(|(known, _)| *known == id) {
            Some((_, old)) => *old = tabs,
            None => self.windows.push((id, tabs)),
        }
    }
    pub fn close(id: WindowId, cx: &mut App) {
        let all = cx.global_mut::<Self>();
        if all.access.is_some_and(|w| w.window_id() == id) {
            all.access = None
        } else if all.settings.is_some_and(|w| w.window_id() == id) {
            all.settings = None
        } else if all.intro.is_some_and(|w| w.window_id() == id) {
            all.intro = None;
            // Quitting in the middle of it, it is there again next time.
            if !all.quitting {
                intro::closed(cx)
            }
        } else if !all.quitting {
            all.windows.retain(|(known, _)| *known != id);
            Self::save_all(cx)
        }
        let all = cx.global::<Self>();
        if !all.quitting && all.windows.is_empty() && all.settings.is_none() && all.intro.is_none()
        {
            menu::sync_windowless(cx);
            stand_in::settle_dock(cx)
        }
    }
}
impl Browser {
    fn snapshot(&mut self) {
        let panes = self.panes.iter().map(|p| {
            let mut history = p.history.clone();
            // Columns are not kept, only the folder they start in.
            history.path = p.base().to_owned();
            history.here = Some(p.seen());
            history
        });
        self.tabs.open[self.tabs.index] = Tab {
            panes: panes.collect(),
            active: self.active,
            inspector: self.inspector,
            sidebar_hidden: !self.sidebar,
        }
    }
    /// The window moved or changed its size.
    pub fn placed(&mut self, w: &Window, cx: &mut Cx) {
        cx.notify();
        let WindowBounds::Windowed(b) = w.window_bounds() else {
            return;
        };
        let place = [b.left(), b.top(), b.size.width, b.size.height].map(f32::from);
        if self.page.is_some() || self.tabs.place == Some(place) {
            return;
        }
        self.tabs.place = Some(place);
        let still = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(500));
        self.placing = Some(cx.spawn(async move |this, cx| {
            still.await;
            this.update(cx, |app, cx| app.persist(cx)).ok();
        }))
    }
    pub fn persist(&mut self, cx: &mut Cx) {
        if self.page.is_some() {
            return;
        }
        self.snapshot();
        let tabs = self.tabs.clone();
        cx.global_mut::<Windows>().keep(self.window_id, tabs);
        Windows::save_all(cx)
    }
    pub fn load_tab(&mut self, index: usize, cx: &mut Cx) {
        if index >= self.tabs.open.len() {
            return;
        }
        self.tabs.index = index;
        self.tab_scroll.scroll_to_item(index);
        let t = self.tabs.open[index].clone();
        self.active = t.active;
        self.inspector = t.inspector;
        self.sidebar = !t.sidebar_hidden;
        if self.panel != "Confirm" {
            self.panel = "";
        }
        self.close_palette();
        self.edit.clear();
        self.rename_after = None;
        self.message = None;
        self.grab = None;
        self.active_slider = None;
        self.swipe = None;
        self.pinch = None;
        self.zoom_bar = None;
        self.zoom_hide = None;
        self.pressed = None;
        self.forced = false;
        let panes = t
            .panes
            .into_iter()
            .map(|mut h| {
                let mut p = Pane::new(h.path.clone());
                let seen = h.here.take();
                p.history = h;
                if let Some(seen) = seen {
                    let mode = self.settings.get(p.path()).mode;
                    p.come_back(seen, mode)
                }
                p
            })
            .collect();
        let old = std::mem::replace(&mut self.panes, panes);
        for mut p in old {
            p.stop();
            browser::replace_rows(&mut p, Arc::default(), cx)
        }
        for i in 0..self.panes.len() {
            self.load(i, cx)
        }
        self.persist(cx)
    }
    pub fn switch_tab(&mut self, index: usize, cx: &mut Cx) {
        if index == self.tabs.index {
            return;
        }
        self.snapshot();
        self.load_tab(index, cx)
    }
    pub fn new_tab(&mut self, path: PathBuf, cx: &mut Cx) {
        self.snapshot();
        self.tabs.open.push(Tab::new(path));
        self.load_tab(self.tabs.open.len() - 1, cx)
    }
    /// One for each, with the first of them in front.
    pub fn new_tabs(&mut self, paths: Vec<PathBuf>, cx: &mut Cx) {
        if paths.is_empty() {
            return;
        }
        self.snapshot();
        let first = self.tabs.open.len();
        self.tabs.open.extend(paths.into_iter().map(Tab::new));
        self.load_tab(first, cx)
    }
    /// A tab that waits beside this one.
    pub fn new_tab_behind(&mut self, path: PathBuf, cx: &mut Cx) {
        self.tabs.open.insert(self.tabs.index + 1, Tab::new(path));
        self.persist(cx);
        cx.notify()
    }
    fn close_tab(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        if i >= self.tabs.open.len() {
            return;
        }
        if self.tabs.open.len() == 1 {
            w.remove_window();
            return;
        }
        self.snapshot();
        self.tabs.closed.push((i, self.tabs.open.remove(i)));
        if i == self.tabs.index {
            return self.load_tab(i.min(self.tabs.open.len() - 1), cx);
        }
        // One behind: what is in front stays as it is.
        self.tabs.index -= usize::from(i < self.tabs.index);
        self.persist(cx);
        cx.notify()
    }
    pub fn tab_bar(&self, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let style = t.tabs;
        let corner = px(t.theme.chrome.corner);
        let (accent, pressed) = (t.accent, t.pressed);
        // The names begin where the names in a list do, and the button to
        // close stands before them.
        let edge = if style == TabStyle::Flat { 11. } else { 4. };
        let many = self.tabs.open.len() > 1;
        let folder = |(i, tab): (usize, &'_ Tab)| -> PathBuf {
            let on = self.tabs.index == i;
            (if on { self.pane().base() } else { tab.path() }).to_owned()
        };
        let folders: Vec<_> = self.tabs.open.iter().enumerate().map(folder).collect();
        let named: Vec<_> = folders.iter().map(|p| p.as_path()).collect();
        let named = paths::told_apart(&named).into_iter();
        let tabs = named.zip(&folders).enumerate().map(|(i, (named, path))| {
            let on = self.tabs.index == i;
            let projects = if on {
                self.pane().find.projects
            } else {
                let tab = &self.tabs.open[i];
                tab.panes[tab.active]
                    .here
                    .as_ref()
                    .is_some_and(|s| s.projects)
            };
            let named = if projects {
                (tr("Projects"), None)
            } else {
                named
            };
            let own = named.0.len();
            let title = paths::titled(named.0, named.1);
            let ink = if on { t.ink } else { t.soft };
            let symbol_of = if projects {
                projects::PROJECTS
            } else {
                customize::tab_symbol(path)
            };
            let lit = if self.front { accent } else { t.faint };
            drag::target(row().id(("tab", i)), path.to_owned(), cx)
                .group("tab")
                .role(Role::Tab)
                .aria_label(title.clone())
                .aria_selected(on)
                .relative()
                // With more than fit, the strip scrolls.
                .min_w(px(if style == TabStyle::Capsule {
                    112.
                } else {
                    96.
                }))
                .h_full()
                .map(|d| match style {
                    TabStyle::Capsule => d.flex_1().px(px(24.)).rounded_full(),
                    TabStyle::Flat => d
                        .w(px(180.))
                        .pl(px(32.))
                        .pr(px(12.))
                        .border_r_1()
                        .border_color(t.divider),
                    TabStyle::Underline => d
                        .max_w(px(220.))
                        .px(px(24.))
                        .when(!on, |d| d.hover(|s| s.text_color(t.ink))),
                })
                .text_color(ink)
                .on_drag(TabDrag(self.window_id, i, title.clone()), |d, _, _, cx| {
                    cx.new(|_| d.clone())
                })
                .drag_over::<TabDrag>(move |s, _, _, _| {
                    if style == TabStyle::Capsule {
                        s.border_1().border_color(accent)
                    } else {
                        s.bg(pressed)
                    }
                })
                .on_drop(cx.listener(move |app, from: &TabDrag, _, cx| {
                    if from.0 == app.window_id {
                        app.move_tab(from.1, i, cx)
                    }
                }))
                // Files held over a tab for a moment open it, to go on inside.
                .on_drag_move(
                    cx.listener(move |app, e: &DragMoveEvent<drag::Drag>, _, cx| {
                        app.wait_over_tab(i, e.bounds.contains(&e.event.position), cx)
                    }),
                )
                .on_drag_move(
                    cx.listener(move |app, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                        app.wait_over_tab(i, e.bounds.contains(&e.event.position), cx)
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |app, _, w, cx| app.close_tab(i, w, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.tab_menu(i, w, cx)
                    }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, _, _, cx| {
                        if app.tabs.index != i {
                            app.switch_tab(i, cx)
                        }
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(style != TabStyle::Flat, |d| d.text_center())
                        .truncate()
                        .child(if on && own < title.len() {
                            // The folder around only tells it from another tab.
                            let quiet = HighlightStyle::color(t.soft.into());
                            let rest = own..title.len();
                            StyledText::new(title)
                                .with_highlights([(rest, quiet)])
                                .into_any_element()
                        } else {
                            title.into_any_element()
                        }),
                )
                .tooltip(tip(if projects {
                    tr("Projects")
                } else {
                    paths::short(path)
                }))
                .when(style == TabStyle::Flat, |d| {
                    d.child(
                        row()
                            .absolute()
                            .left(px(edge))
                            .size(px(16.))
                            .top(px(9.))
                            .justify_center()
                            .when(many, |d| d.group_hover("tab", |s| s.invisible()))
                            .child(symbol(symbol_of, 11., ink)),
                    )
                })
                .when(style == TabStyle::Underline && on, |d| {
                    let line = div().absolute().left(px(24.)).right(px(24.)).bottom_0();
                    d.child(line.h(px(2.)).bg(lit))
                })
                .when(many, |d| {
                    d.child(
                        row()
                            .id(("close", i))
                            .role(Role::Button)
                            .aria_label(tr("Close Tab"))
                            .absolute()
                            .map(|d| match style {
                                TabStyle::Capsule => d.left(px(5.)).top(px(5.)).rounded_full(),
                                _ => d.left(px(edge)).top(px(9.)).rounded(corner.min(px(4.))),
                            })
                            .size(px(16.))
                            .justify_center()
                            .invisible()
                            .group_hover("tab", |s| s.visible())
                            .hover(move |s| s.bg(pressed))
                            .child(symbol("xmark", 8., ink))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.close_tab(i, w, cx)
                                }),
                            ),
                    )
                })
                .when(
                    on && t.theme.modern && style == TabStyle::Capsule,
                    theme::raised,
                )
                .highlight(
                    rgba(0),
                    match style {
                        TabStyle::Underline => rgba(0),
                        _ if !on => t.hover,
                        TabStyle::Flat => t.tab_ground(),
                        TabStyle::Capsule if t.theme.modern => t.tool,
                        TabStyle::Capsule => t.pressed,
                    },
                    on,
                )
        });
        let tabs = tabs.collect::<Vec<_>>();
        let list = row()
            .id("tab-list")
            .role(Role::TabList)
            .track_scroll(&self.tab_scroll)
            .overflow_x_scroll()
            .min_w_0()
            .h_full()
            .children(tabs);
        let new = row()
            .id("new-tab")
            .role(Role::Button)
            .aria_label(tr("New Tab"))
            .flex_shrink_0()
            .justify_center()
            .child(symbol("plus", 12., t.ink))
            .tooltip(tip(tr("New Tab")))
            .on_click(cx.listener(|app, _, w, cx| app.run("New Tab", w, cx)));
        if style != TabStyle::Capsule {
            let line = div().absolute().left_0().right_0().bottom_0();
            return row()
                .id("tabs")
                .relative()
                .h(px(34.))
                .flex_shrink_0()
                .pr(px(8.))
                .gap(px(4.))
                .text_size(px(12.))
                .child(line.h(px(1.)).bg(t.divider))
                .when(style == TabStyle::Underline, |d| d.pl(px(8.)))
                // The strip is a shade off, so that the open tab stands out
                // where everything has one color.
                .when(style == TabStyle::Flat, |d| d.bg(t.button))
                .child(list)
                .child(
                    new.size(px(24.))
                        .rounded(corner)
                        .highlight(rgba(0), t.hover, false),
                );
        }
        row()
            .id("tabs")
            .h(px(34.))
            .flex_shrink_0()
            .px(px(8.))
            .pb(px(6.))
            .gap(px(5.))
            .text_size(px(12.))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .rounded_full()
                    .bg(t.button)
                    // What scrolls is cut off at its edge, and the open tab
                    // has a shadow around it.
                    .child(
                        list.absolute()
                            .inset(px(-6.))
                            // Less at the sides, or a name that is scrolled
                            // away would still end in a dot there.
                            .left(px(-2.))
                            .right(px(-2.))
                            .h_auto()
                            .p(px(7.))
                            .px(px(3.))
                            .gap(px(1.)),
                    ),
            )
            .child(
                new.size(px(28.))
                    .rounded_full()
                    .highlight(t.button, t.pressed, false),
            )
    }
    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Cx) {
        if from == to || from.max(to) >= self.tabs.open.len() {
            return;
        }
        self.snapshot();
        let shown = self.tabs.index;
        let tab = self.tabs.open.remove(from);
        self.tabs.open.insert(to, tab);
        self.tabs.index = moved_index(shown, from, to);
        self.persist(cx);
        cx.notify()
    }
    fn wait_over_tab(&mut self, i: usize, inside: bool, cx: &mut Cx) {
        if !inside || self.tabs.index == i {
            if self.tabs.over == Some(i) {
                self.tabs.over = None
            }
            return;
        }
        if self.tabs.over.replace(i) == Some(i) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(600))
                .await;
            this.update(cx, |app, cx| {
                if app.tabs.over == Some(i) && cx.has_active_drag() {
                    app.tabs.over = None;
                    app.switch_tab(i, cx)
                }
            })
            .ok();
        })
        .detach()
    }
    fn tab_menu(&mut self, i: usize, w: &Window, cx: &mut Cx) {
        let many = self.tabs.open.len() > 1;
        let mut m = context::Choices::default();
        m.add(tr("Close Tab"), move |app, w, cx| app.close_tab(i, w, cx));
        for cmd in [
            "Close Other Tabs",
            "Duplicate Tab",
            "Move Tab to New Window",
        ] {
            let enabled = many || cmd == "Duplicate Tab";
            m.line(tr(cmd), enabled, Some(false), None, move |app, w, cx| {
                if i >= app.tabs.open.len() {
                    return;
                }
                if app.tabs.index != i {
                    app.switch_tab(i, cx)
                }
                app.run(cmd, w, cx)
            });
        }
        m.rule();
        m.add(tr("New Tab"), |app, w, cx| app.run("New Tab", w, cx));
        m.open(w, cx)
    }
    pub fn place_shelf(
        &mut self,
        files: Vec<PathBuf>,
        into: PathBuf,
        action: ShelfAction,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if files.is_empty() {
            return;
        }
        let then = jobs::Then {
            shelf: true,
            ..Default::default()
        };
        if action != ShelfAction::Ask {
            return self.transfer(files, into, action == ShelfAction::Move, then, cx);
        }
        let subject = match files.as_slice() {
            [file] => name(file),
            _ => locale::count(files.len()),
        };
        let answer = w.prompt(PromptLevel::Info,
            &locale::trf("Copy or move %@ to %@?", &[&subject, &paths::short(&into)]),
            Some(&tr("Copy keeps the originals. Move removes them from their original location after transfer.")),
            &[PromptButton::ok(tr("Copy")), PromptButton::new(tr("Move")), PromptButton::cancel(tr("Cancel"))], cx);
        cx.spawn(async move |this, cx| {
            let moving = match answer.await {
                Ok(0) => false,
                Ok(1) => true,
                _ => return,
            };
            this.update(cx, |app, cx| app.transfer(files, into, moving, then, cx))
                .ok();
        })
        .detach();
    }
    /// The files gathered so far, above the bar of the pane they would go to.
    pub fn shelf_bar(&mut self, width: f32, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let bar = shelf_target(
            row()
                .id("shelf-bar")
                .role(Role::Group)
                .aria_label(tr("Shelf"))
                .h(px(42.))
                .flex_shrink_0()
                .px(px(10.))
                .gap(px(8.))
                .border_t_1()
                .border_color(t.divider)
                .bg(t.bar)
                .text_size(px(11.)),
            cx,
        );
        let shelf = cx.global::<Shelf>().0.clone();
        let n = shelf.len();
        let label = tr(match self.settings.shelf_action {
            ShelfAction::Copy => "Copy Here",
            ShelfAction::Move => "Move Here",
            ShelfAction::Ask => "Place Here…",
        });
        let place = if self.enabled("Place Shelf Here") {
            main_button(label, "Place Shelf Here", cx)
        } else {
            disabled_button(label, "Place Shelf Here")
        };
        let all = cx.global::<Shelf>().drag_all();
        let pressed = t.pressed;
        let chips = shelf.into_iter().map(|(path, is_dir)| {
            let id = ElementId::Path(Arc::from(path.as_path()));
            let file = path.clone();
            let chip = row()
                .id(id.clone())
                .role(Role::ListItem)
                .aria_label(name(&path))
                .flex_shrink_0()
                .h(px(28.))
                .pl(px(7.))
                .pr(px(4.))
                .gap(px(5.))
                .rounded(theme::round(6.))
                .child(self.picture_at(&path, 16., cx))
                .child(
                    div()
                        .max_w(px(140.))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis_middle()
                        .child(name(&path)),
                )
                .child(
                    div()
                        .id("take-off")
                        .role(Role::Button)
                        .aria_label(tr("Remove from Shelf"))
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .hover(move |s| s.bg(pressed))
                        .tooltip(tip(tr("Remove from Shelf")))
                        .child(symbol("xmark", 9., t.soft))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.global_mut::<Shelf>().0.retain(|(p, _)| p != &file)
                        })),
                )
                .tooltip(tip(paths::short(&path)));
            let chip = drag::source(chip, drag::Drag::shelf([(path, is_dir)]))
                .highlight(t.button, t.pressed, false);
            theme::arrive(
                chip,
                ElementId::NamedChild(Arc::new(id), "arrival".into()),
                point(9., 0.),
                t.theme.standard,
            )
        });
        let chips = chips.collect::<Vec<_>>();
        bar.child(drag::source(
            row()
                .id("shelf-all")
                .role(Role::Group)
                .aria_label(locale::trf("Shelf (%d)", &[&n]))
                .aria_description(tr("Drag all shelf items"))
                .cursor_grab()
                .flex_shrink_0()
                .h(px(28.))
                .px(px(6.))
                .gap(px(5.))
                .rounded(theme::round(6.))
                .hover(move |s| s.bg(pressed))
                .font_weight(FontWeight::MEDIUM)
                .child(symbol("square.stack.3d.up", 15., t.accent))
                .when(width >= 440., |d| d.child(tr("Shelf")))
                .child(theme::emphasize(
                    div().text_color(t.soft).child(n.to_string()),
                    ("shelf-count", n),
                ))
                .tooltip(tip(tr("Drag all shelf items"))),
            all,
        ))
        .child(
            row()
                .id("shelf")
                .track_scroll(&self.shelf_scroll)
                .role(Role::List)
                .overflow_x_scroll()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .children(chips),
        )
        .child(place.h(px(24.)).px(px(10.)).text_size(px(11.)))
        .child(
            button(tr("Clear"), "Clear Shelf", cx)
                .h(px(24.))
                .px(px(8.))
                .text_size(px(11.)),
        )
    }
    /// Every tab of the other windows moves into this one.
    fn merge_windows(&mut self, cx: &mut Cx) {
        self.snapshot();
        for handle in cx.windows() {
            if handle.window_id() == self.window_id {
                continue;
            }
            let Some(other) = handle.downcast::<Browser>() else {
                continue;
            };
            let tabs = other.update(cx, |app, w, _| {
                if app.page.is_some() {
                    return vec![];
                }
                app.snapshot();
                w.remove_window();
                app.tabs.open.clone()
            });
            self.tabs.open.extend(tabs.unwrap_or_default())
        }
        self.persist(cx)
    }
    pub fn workspace_action(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) -> bool {
        let i = self.tabs.index;
        let n = self.tabs.open.len();
        let p = self.pane();
        match cmd {
            // What is open over the files goes first, not the tab behind it.
            "Close" if !matches!(self.panel, "" | "Find" | "Rename" | "Go to Folder") => {
                self.dismiss(w, cx)
            }
            "Close" => self.close_tab(i, w, cx),
            "Merge All Windows" => self.merge_windows(cx),
            "Last Tab" => self.switch_tab(n - 1, cx),
            _ if let Some(tab) = cmd.strip_prefix("Tab ") => match tab.parse::<usize>() {
                Ok(tab) if (1..=n).contains(&tab) => self.switch_tab(tab - 1, cx),
                _ => return false,
            },
            "New Tab" => self.new_tab(
                if self.settings.fresh_tabs {
                    self.settings.first_folder()
                } else {
                    p.path().to_owned()
                },
                cx,
            ),
            "Open in New Tab" => {
                let files = p
                    .chosen()
                    .filter(|e| archive::leads_in(e))
                    .map(|e| e.path.clone())
                    .collect::<Vec<_>>();
                for (idx, path) in files.into_iter().enumerate() {
                    if idx == 0 {
                        self.new_tab(path, cx)
                    } else {
                        self.new_tab_behind(path, cx)
                    }
                }
            }
            "Duplicate Tab" => {
                self.snapshot();
                self.tabs.open.push(self.tabs.open[i].clone());
                self.load_tab(n, cx)
            }
            "Reopen Closed Tab" => {
                if let Some((at, t)) = self.tabs.closed.pop() {
                    self.snapshot();
                    let at = at.min(n);
                    self.tabs.open.insert(at, t);
                    self.load_tab(at, cx)
                }
            }
            "Close Other Tabs" if n > 1 => {
                self.snapshot();
                let keep = self.tabs.open.remove(i);
                let mut rest: Vec<_> = self.tabs.open.drain(..).enumerate().collect();
                // The last to go comes back first, to where it was.
                rest.iter_mut()
                    .for_each(|(n, _)| *n += usize::from(*n >= i));
                rest.reverse();
                self.tabs.closed.append(&mut rest);
                self.tabs.open.push(keep);
                self.tabs.index = 0;
                self.persist(cx)
            }
            "Move Tab to New Window" if n > 1 => {
                self.snapshot();
                let t = self.tabs.open.remove(i);
                launch(
                    Tabs {
                        open: vec![t],
                        ..Default::default()
                    },
                    cx,
                );
                self.load_tab(i.min(n - 2), cx)
            }
            "Show Next Tab" => self.switch_tab((i + 1) % n, cx),
            "Show Previous Tab" => self.switch_tab((i + n - 1) % n, cx),
            "Two Panes" => {
                let path = p.path().to_owned();
                self.leave_field(w, cx);
                self.grab = None;
                self.swipe = None;
                self.pinch = None;
                self.zoom_bar = None;
                self.active_slider = None;
                if self.panes.len() == 2 {
                    self.panes.remove(1 - self.active);
                    self.active = 0
                } else {
                    self.panes.push(Pane::new(path));
                    self.load(1, cx);
                    self.active = 1
                }
                self.persist(cx)
            }
            "Copy to Other Pane" | "Move to Other Pane" if self.panes.len() == 2 => self.transfer(
                p.paths(),
                self.panes[1 - self.active].path().to_owned(),
                cmd.starts_with("Move"),
                jobs::Then::default(),
                cx,
            ),
            beside::PANEL => {
                let mut steps = bar::way(&self.target(self.active));
                steps.pop();
                if let Some(inside) = steps.pop() {
                    self.open_beside(self.active, inside, w, cx)
                }
            }
            "Get Info" => {
                self.inspector = !self.inspector;
                if self.inspector && !self.fits_info(w) {
                    self.announce(tr("Widen the window to see Info"), "sidebar.trailing", cx);
                    self.info_hint = Some(self.news)
                }
                self.persist(cx)
            }
            "Add to Shelf" => keep(p.chosen().map(|e| (e.path.clone(), e.is_dir)).collect(), cx),
            "Clear Shelf" => cx.global_mut::<Shelf>().0.clear(),
            "Place Shelf Here" if self.enabled(cmd) => self.place_shelf(
                cx.global::<Shelf>().paths(),
                p.path().to_owned(),
                self.settings.shelf_action,
                w,
                cx,
            ),
            "Copy Shelf Here" | "Move Shelf Here" => self.transfer(
                cx.global::<Shelf>().paths(),
                p.path().to_owned(),
                cmd.starts_with("Move"),
                jobs::Then {
                    shelf: true,
                    ..Default::default()
                },
                cx,
            ),
            "Find" => self.prompt(cmd, p.query.clone(), w, cx),
            // The same key closes it again.
            "Command Palette" if self.panel == cmd => self.dismiss(w, cx),
            "Command Palette" => {
                self.close_palette();
                self.prompt(cmd, String::new(), w, cx)
            }
            "Show in Its Folder" => {
                if let Some(path) = p.paths().first()
                    && let Some(parent) = path.parent()
                {
                    let (parent, path) = (parent.to_owned(), path.clone());
                    self.go(parent, cx);
                    self.current().selected = HashSet::from([path]).into()
                }
            }
            "New Window" => launch(
                Tabs::new(
                    self.settings
                        .start
                        .clone()
                        .unwrap_or_else(|| p.path().to_owned()),
                ),
                cx,
            ),
            "Always Show Tab Bar" => {
                self.settings.toggle_tab_bar();
                self.save(cx)
            }
            "Show Path Bar" => {
                self.settings.touches.no_bar ^= true;
                self.save(cx)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}
/// Where the tab on show is after one went from here to there.
fn moved_index(shown: usize, from: usize, to: usize) -> usize {
    if shown == from {
        to
    } else if from < shown && shown <= to {
        shown - 1
    } else if to <= shown && shown < from {
        shown + 1
    } else {
        shown
    }
}
#[derive(Clone)]
struct TabDrag(WindowId, usize, String);
impl Render for TabDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = look();
        div()
            .px(px(16.))
            .py(px(5.))
            .rounded(theme::pill())
            .bg(t.panel)
            .text_color(t.ink)
            .text_size(px(12.))
            .shadow_md()
            .child(self.2.clone())
    }
}
#[::core::prelude::v1::test]
fn the_tab_on_show_stays_on_show() {
    let names = ["a", "b", "c", "d"];
    for (shown, from, to) in [(1, 1, 3), (1, 0, 2), (2, 3, 0), (0, 2, 3), (3, 0, 3)] {
        let mut moved = names.to_vec();
        let tab = moved.remove(from);
        moved.insert(to, tab);
        assert_eq!(moved[moved_index(shown, from, to)], names[shown]);
    }
}
