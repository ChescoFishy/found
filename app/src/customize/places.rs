//! The sidebar. What stands in it are references: dragging one changes its
//! place in the list, never the place of the folder it stands for.
use super::*;
use context::Choices;
use locale::trf;
use platform::{
    identity::{self, Identity},
    watch::Watch,
};
use theme::{Icons, look};
use view::tip;

/// A section, or a place in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Selection {
    pub section: u64,
    pub path: Option<PathBuf>,
}
impl Selection {
    pub fn header(id: u64) -> Self {
        Self {
            section: id,
            path: None,
        }
    }
    pub fn place(id: u64, path: &Path) -> Self {
        Self {
            section: id,
            path: Some(path.to_owned()),
        }
    }
    pub fn title(&self, l: &Layout, disks: &[Disk]) -> String {
        match &self.path {
            Some(p) => match l.item(p) {
                Some(place) => place.title(disks),
                None => paths::shown(p),
            },
            None => l
                .section(self.section)
                .map(Section::title)
                .unwrap_or_default(),
        }
    }
}
#[derive(Clone)]
struct ProjectDrag(PathBuf, String);
#[derive(Clone)]
pub(super) struct Shortcut(pub Selection, pub String);
impl Render for Shortcut {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = look();
        div()
            .bg(t.panel)
            .text_color(t.ink)
            .text_size(px(12.))
            .px(px(12.))
            .py(px(4.))
            .rounded(theme::round(7.))
            .shadow_md()
            .child(self.1.clone())
    }
}
/// A button in the heading of a section, there while the pointer is over it.
fn header_tool(
    id: &'static str,
    icon: &str,
    label: String,
    action: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    let t = look();
    let hover = t.hover;
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .justify_center()
        .size(px(18.))
        .flex_shrink_0()
        .rounded(theme::round(4.))
        .invisible()
        .group_hover("section", |s| s.visible())
        .hover(move |s| s.bg(hover))
        .child(symbol(icon, 11., t.side_soft))
        .tooltip(tip(label))
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            app.leave_field(w, cx);
            action(app, w, cx)
        }))
}
impl Layout {
    pub(crate) fn side_size(&self, side: &theme::Side) -> f32 {
        side.size + 2. * f32::from(self.size)
    }
    pub(super) fn icons(&self, side: &theme::Side) -> Icons {
        match self.style {
            IconStyle::Theme => side.icons,
            IconStyle::Outline => Icons::Outline,
            IconStyle::Filled => Icons::Filled,
            IconStyle::Tile => Icons::Tile(5.),
        }
    }
    fn icon_extent(&self, side: &theme::Side) -> f32 {
        let step = f32::from(self.size);
        let tile = if matches!(self.icons(side), Icons::Tile(_)) {
            6.
        } else {
            0.
        };
        side.icon + tile + step * 2.
    }
    fn icon_width(&self, side: &theme::Side) -> f32 {
        (20. + 3. * f32::from(self.size)).max(self.icon_extent(side))
    }
    pub(super) fn row_height(&self, side: &theme::Side) -> f32 {
        let step = f32::from(self.size);
        let content = self
            .icon_extent(side)
            .max(((side.size + step * 2.) * 1.2).ceil());
        let usual = side.row + if step > 0. { 8. } else { step * 4. };
        // Leave a point on either side of centered content inside the stroke.
        let stroke = match side.mark {
            theme::Mark::Outline { width, .. } | theme::Mark::Underline { width, .. } => width,
            _ => 0.,
        };
        (usual + 4. * f32::from(self.spacing)).max(content + 2. * (stroke + 1.))
    }
    /// Put a place or a section in front of another one, or last.
    pub(super) fn drop_at(&mut self, source: &Selection, dest: &Selection) {
        match (&source.path, &dest.path) {
            (Some(path), before) => {
                // In front of itself is where it is.
                if before.as_ref() != Some(path) {
                    self.place(vec![path.clone()], dest.section, before.as_deref())
                }
            }
            (None, _) => self.move_section(source.section, Some(dest.section)),
        }
    }
    fn move_section(&mut self, id: u64, before: Option<u64>) {
        let Some(i) = self.sections.iter().position(|s| s.id == id) else {
            return;
        };
        if before == Some(id) {
            return;
        }
        let moved = self.sections.remove(i);
        let at = self
            .sections
            .iter()
            .position(|s| Some(s.id) == before)
            .unwrap_or(self.sections.len());
        self.sections.insert(at, moved)
    }
}
struct Found {
    disks: Vec<Disk>,
    room: HashMap<PathBuf, (u64, u64)>,
    missing: HashSet<PathBuf>,
    /// Folders that another app renamed or moved.
    moved: operations::Pairs,
    known: HashMap<PathBuf, Identity>,
    watch: Option<(Watch, platform::Cancellation)>,
}
/// Look for everything the sidebar could show. Asks for facts about folders
/// but opens none, which macOS would ask you about first.
fn look_for(paths: HashSet<PathBuf>, before: HashMap<PathBuf, Identity>) -> Found {
    // Watching comes first, so nothing is missed between the two.
    let watch = Watch::new(Path::new("/Volumes"), []).ok();
    let mut disks = platform::volumes();
    if cloud().is_dir() {
        disks.insert(
            0,
            Disk {
                path: cloud(),
                name: "iCloud Drive".into(),
                symbol: "icloud",
                ejectable: false,
            },
        )
    }
    let room = measure(&disks);
    let trash = trash();
    let (mut missing, mut moved, mut known) = (HashSet::new(), vec![], HashMap::new());
    for path in paths {
        let now = identity::of(&path);
        // The Trash can be there and still not let anyone look.
        if now.is_none() && path != trash {
            let old = before.get(&path);
            let place = old.and_then(|old| identity::place(*old, &path));
            if let Some(place) = place {
                known.extend(old.map(|old| (place.clone(), *old)));
                moved.push((path, place));
                continue;
            }
            known.extend(old.map(|old| (path.clone(), *old)));
            missing.insert(path);
        } else if let Some(now) = now {
            known.insert(path, now);
        }
    }
    Found {
        disks,
        room,
        missing,
        moved,
        known,
        watch,
    }
}
/// Ask each disk how much is free. A server may take its time to answer, so
/// those are left alone.
fn measure(disks: &[Disk]) -> HashMap<PathBuf, (u64, u64)> {
    let near = disks.iter().filter(|d| d.symbol.ends_with("drive"));
    let room = near.filter_map(|d| Some((d.path.clone(), platform::room(&d.path)?)));
    room.collect()
}
/// Less than a tenth left is worth saying without being asked.
fn is_nearly_full((free, all): (u64, u64)) -> bool {
    free < all / 10
}
impl Browser {
    pub fn scan_places(&mut self, cx: &mut Cx) {
        self.custom.scan += 1;
        let generation = self.custom.scan;
        let layout = &self.settings.layout;
        let ranked = layout.ranked(1).into_iter().take(PROBES);
        let placed = layout.sections.iter().flat_map(|s| &s.items);
        let tools = layout.toolbar.folders();
        let paths = placed.map(|p| &p.path).chain(ranked).chain(tools);
        let paths = paths.chain(self.settings.viewed());
        let paths = paths
            .chain(self.settings.commands.keys())
            .cloned()
            .collect();
        let known = self.settings.known.clone();
        self.custom.watch = None;
        let task = cx
            .background_executor()
            .spawn(async move { look_for(paths, known) });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            let watch = this.update(cx, |app, cx| {
                if generation != app.custom.scan {
                    return None;
                }
                let (watch, stop) = found.watch.unzip();
                app.custom.watch = stop;
                if app.custom.missing != found.missing || app.custom.disks != found.disks {
                    app.custom.missing = found.missing;
                    app.custom.disks = found.disks;
                    app.custom.invalidate_used();
                    cx.notify()
                }
                app.set_room(found.room, cx);
                app.place_disks(cx);
                if !found.moved.is_empty() {
                    let moves = load::Moves::new(&found.moved, vec![]);
                    app.settings.moved(&moves);
                    cx.global_mut::<jobs::Jobs>().follow(&moves);
                    routines::moved(&moves, cx);
                    cx.global_mut::<run::Runs>().follow(&moves);
                }
                if app.settings.known != found.known || !found.moved.is_empty() {
                    app.settings.known = found.known;
                    app.save(cx);
                    cx.notify()
                }
                watch
            });
            let Ok(Some(watch)) = watch else { return };
            if watch.wait().recv().await.is_ok() {
                this.update(cx, |app, cx| {
                    if generation == app.custom.scan {
                        app.scan_places(cx)
                    }
                })
                .ok();
            }
        })
        .detach();
    }
    fn set_room(&mut self, room: HashMap<PathBuf, (u64, u64)>, cx: &mut Cx) {
        if self.custom.room != room {
            self.custom.room = room;
            cx.notify()
        }
    }
    /// Other apps fill disks too, so ask again when someone comes to look.
    fn measure_disks(&self, cx: &mut Cx) {
        let disks = self.custom.disks.clone();
        let task = cx.background_executor().spawn(async move {
            let room = measure(&disks);
            (disks, room)
        });
        cx.spawn(async move |this, cx| {
            let (disks, room) = task.await;
            this.update(cx, |app, cx| {
                // Disks that came or went meanwhile were measured on the way.
                if app.custom.disks == disks {
                    app.set_room(room, cx)
                }
            })
            .ok();
        })
        .detach()
    }
    /// New disks go into Locations; those unplugged go, unless someone gave
    /// them a name or a color to come back to.
    fn place_disks(&mut self, cx: &mut Cx) {
        let before = self.settings.layout.sections.clone();
        let paths: Vec<_> = self.custom.disks.iter().map(|d| d.path.clone()).collect();
        self.settings.layout.include(&paths);
        if let Some(s) = self.settings.layout.section_mut(LOCATIONS) {
            s.items.retain(|p| {
                !is_volume(&p.path)
                    || !self.custom.missing.contains(&p.path)
                    || *p != Place::new(p.path.clone())
            })
        }
        if before != self.settings.layout.sections {
            self.save(cx)
        }
    }
    /// Work out Most Used, unless someone is pointing at it.
    fn settle_used(&mut self) {
        if self.custom.hovered {
            return;
        }
        let stale = self.custom.used_dirty
            || self
                .custom
                .used_at
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(60));
        if !stale {
            return;
        }
        let l = &self.settings.layout;
        let places = l.most_used(&self.custom.missing);
        self.custom.used = places.into_iter().map(|p| p.path).collect();
        self.custom.used_dirty = false;
        self.custom.used_at = Some(Instant::now());
    }
    fn places_in(&self, s: &Section) -> Vec<Place> {
        if s.id != MOST_USED {
            return s.items.clone();
        }
        let l = &self.settings.layout;
        let used = self.custom.used.iter();
        used.map(|p| l.item(p).cloned().unwrap_or_else(|| Place::new(p.clone())))
            .collect()
    }
    /// Those of them that are on show, if the section is open.
    pub(super) fn shown_in(&self, s: &Section) -> Vec<Place> {
        let mut places = self.places_in(s);
        places.retain(|p| {
            (s.id == MOST_USED || !p.hidden) && !self.custom.missing.contains(&p.path)
        });
        places
    }
    fn is_lit_place(&self, path: &Path) -> bool {
        let current = !self.pane().find.projects && path == self.pane().base();
        self.is_lit(&Side::Place(path.to_owned()), current)
    }
    // A distinct type of drag: a shortcut can change its place in the
    // sidebar, never move its real folder into another one.
    pub(super) fn shortcut(
        &self,
        cell: Stateful<Div>,
        selection: Selection,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let accent = look().accent;
        let along = selection.path.as_ref().map_or(0, |path| self.dragged_along(path));
        let title = if along > 1 {
            locale::count(along)
        } else {
            selection.title(&self.settings.layout, &self.custom.disks)
        };
        let cell = cell.on_drag(Shortcut(selection.clone(), title), |drag, _, _, cx| {
            cx.new(|_| drag.clone())
        });
        // Most Used fills itself; only the section as a whole can move.
        let fixed = matches!(selection.section, MOST_USED | PROJECTS);
        cell.drag_over::<Shortcut>(move |s, d, _, _| {
            if fixed && d.0.path.is_some() {
                return s;
            }
            s.border_t_2().rounded_none().border_color(accent)
        })
        .on_drop(cx.listener(move |app, drag: &Shortcut, _, cx| {
            cx.stop_propagation();
            if !fixed || drag.0.path.is_none() {
                let before = selection.path.as_deref();
                let several = (drag.0.path.as_ref())
                    .is_some_and(|path| app.drop_marked(path, selection.section, before, cx));
                if !several {
                    app.layout_edit(cx, |l| l.drop_at(&drag.0, &selection));
                }
                if app.editing_sidebar() {
                    app.custom.selection = drag.0.clone();
                    app.reveal_edit();
                }
            }
        }))
    }
    fn name_field(&self) -> Div {
        view::field(&self.input).h(px(22.)).flex_1().min_w_0()
    }
    pub(super) fn sidebar_icon(&self, place: &Place, chosen: bool) -> Div {
        let t = look();
        let side = &t.theme.side;
        let step = f32::from(self.settings.layout.size);
        let disks = &self.custom.disks;
        let ink = if chosen { t.side_chosen } else { t.side_ink };
        // A color someone picked wins over the theme's, a little nearer to the
        // ink where it could not be seen otherwise.
        let under = theme::over(t.sidebar, t.window);
        let under = if chosen {
            theme::over(t.side_selection, under)
        } else {
            under
        };
        let color = match place.color() {
            Some(color) => theme::Look::legible(color, under, ink),
            // macOS takes the color out of windows that wait behind others.
            None if t.theme.modern && !self.front => theme::Look::legible(t.side_soft, under, ink),
            None if chosen && !t.theme.modern => ink,
            None if chosen => theme::Look::legible(t.side_icon, under, ink),
            None if t.theme.chrome.gray_disks && automatic(&place.path) => t.side_soft,
            None => t.side_icon,
        };
        let symbol = place.symbol(disks);
        let size = if t.theme.chrome.large_places && symbol == "menubar.dock.rectangle" {
            side.icon - 1.
        } else {
            side.icon
        };
        place_icon(
            symbol,
            size + step * 2.,
            color,
            under,
            self.settings.layout.icons(side),
        )
        .w(px(self.settings.layout.icon_width(side)))
        .flex_shrink_0()
    }
    fn place_cell(
        &self,
        id: impl Into<ElementId>,
        place: &Place,
        title: String,
        height: f32,
        chosen: bool,
    ) -> Stateful<Div> {
        let t = look();
        let side = &t.theme.side;
        let size = self.settings.layout.side_size(side);
        let ink = if chosen { t.side_chosen } else { t.side_ink };
        row()
            .id(id)
            .role(Role::ListItem)
            .aria_label(title.clone())
            .aria_selected(chosen)
            .group("place")
            .relative()
            .h(px(height))
            .flex_shrink_0()
            .px(px(10.))
            .gap(px(if t.theme.chrome.large_places { 8. } else { 6. }))
            .text_size(px(size))
            .font_weight(side.weight)
            .text_color(ink)
            .when(chosen, |d| d.child(sidebar_selection()))
            .child(
                self.sidebar_icon(place, chosen)
                    .relative()
                    .when(place.path == trash(), |d| d.child(self.vanish.bin())),
            )
    }
    pub(crate) fn project_cell(
        &self,
        id: impl Into<ElementId>,
        icon: &str,
        title: String,
        height: f32,
        chosen: bool,
    ) -> Stateful<Div> {
        let place = Place {
            icon: icon.into(),
            ..Default::default()
        };
        let hover = look().hover;
        self.place_cell(id, &place, title.clone(), height, chosen)
            .rounded(sidebar_corner())
            .when(!chosen, |d| d.hover(move |s| s.bg(hover)))
            .child(div().relative().flex_1().min_w_0().truncate().child(title))
    }
    pub(crate) fn project_drop_in_group(
        &self,
        cell: Stateful<Div>,
        before: Option<PathBuf>,
        group: Option<String>,
        title: String,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let accent = look().accent;
        let cell = if let Some(id) = &before {
            cell.on_drag(ProjectDrag(id.clone(), title), |drag, _, _, cx| {
                cx.new(|_| Shortcut(Selection::header(PROJECTS), drag.1.clone()))
            })
        } else {
            cell
        };
        cell.drag_over::<ProjectDrag>(move |s, _, _, _| {
            s.border_t_2().rounded_none().border_color(accent)
        })
        .on_drop(cx.listener(move |app, drag: &ProjectDrag, _, cx| {
            cx.stop_propagation();
            if let Some(group) = &group {
                app.move_project_to_group(&drag.0, before.as_deref(), group, cx);
            } else {
                app.move_project(&drag.0, before.as_deref(), cx);
            }
        }))
    }
    pub(crate) fn project_group_drop(
        &self,
        cell: Stateful<Div>,
        group: String,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let accent = look().accent;
        cell.drag_over::<ProjectDrag>(move |s, _, _, _| s.border_1().border_color(accent))
            .on_drop(cx.listener(move |app, drag: &ProjectDrag, _, cx| {
                cx.stop_propagation();
                app.move_project_to_group(&drag.0, None, &group, cx);
            }))
    }
    fn sidebar_row(
        &self,
        id: u64,
        place: &Place,
        height: f32,
        w: &Window,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let side = &t.theme.side;
        let selection = Selection::place(id, &place.path);
        let step = f32::from(self.settings.layout.size);
        let disks = &self.custom.disks;
        let title = place.title(disks);
        let path = place.path.clone();
        let side_row = Side::Place(path.clone());
        let chosen = self.is_lit_place(&path);
        let naming = self.is_naming(&selection, false);
        let ink = if chosen { t.side_chosen } else { t.side_ink };
        let (menu, tab, eject) = (selection.clone(), path.clone(), path.clone());
        let clicked = side_row.clone();
        let room = self.custom.room.get(&path).copied();
        let free = room.map(|(free, _)| platform::bytes(Some(free)));
        let available = free.as_ref().map(|free| trf("%@ available", &[free]));
        let hint = match &available {
            Some(available) => format!("{}\n{available}", paths::short(&path)),
            None => paths::short(&path).to_string(),
        };
        let ejectable = disks.iter().any(|d| d.path == path && d.ejectable);
        // The name comes first: where both do not fit, the tooltip tells the rest.
        let size = side.size + step * 2.;
        let fits = |free: &SharedString| {
            let edges = if t.theme.compact { 8. } else { 10. } + 10.;
            let icon = self.settings.layout.icon_width(side);
            let eject = if ejectable { 22. + 8. } else { 0. };
            let words = bar::text_width(&title, size, side.weight, &t, w)
                + bar::text_width(free, size - 2., FontWeight::NORMAL, &t, w);
            edges * 2. + icon + 8. * 2. + words + eject <= self.full_side_width()
        };
        let free = free.filter(|free| !naming && fits(free));
        let cell = self
            .place_cell(
                SharedString::from(format!("{id}-{}", path.display())),
                place,
                title.clone(),
                height,
                chosen,
            )
            .when_some(available, |d, words| d.aria_description(words))
            .child(if naming {
                self.name_field()
            } else {
                div().relative().flex_1().min_w_0().truncate().child(title)
            })
            .when_some(free, |d, free| {
                let quiet = !room.is_some_and(is_nearly_full);
                d.child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .text_size(px(size - 2.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(if chosen { ink } else { t.side_soft })
                        .when(quiet, |d| {
                            d.invisible().group_hover("place", |s| s.visible())
                        })
                        .child(free),
                )
            })
            .when(ejectable && !naming, |d| {
                d.child(
                    row()
                        .id("eject")
                        .role(Role::Button)
                        .aria_label(tr("Eject"))
                        .relative()
                        .w(px(22.))
                        .h_full()
                        .justify_center()
                        .child(symbol(
                            "eject.fill",
                            10.,
                            if chosen { ink } else { t.side_soft },
                        ))
                        .tooltip(tip(tr("Eject")))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.eject(eject.clone(), cx)
                        })),
                )
            });
        if naming {
            return cell;
        }
        let cell = self
            .shortcut(cell, selection, cx)
            .tooltip(tip(hint))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.leave_field(w, cx);
                    app.custom.at = e.position;
                    if !app.marks_menu(&side_row, w, cx) {
                        app.place_menu(menu.clone(), w, cx)
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |app, _, _, cx| app.new_tab_behind(tab.clone(), cx)),
            )
            .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                app.leave_field(w, cx);
                if !app.mark_side(&clicked, event.modifiers(), cx) {
                    app.go(path.clone(), cx)
                }
            }));
        drag::target(cell, place.path.clone(), cx)
    }
    /// Folders from outside dropped here get a shortcut in this section.
    fn pins(&self, cell: Stateful<Div>, id: u64, cx: &mut Cx) -> Stateful<Div> {
        if matches!(id, MOST_USED | PROJECTS) {
            return cell;
        }
        let accent = look().accent;
        cell.drag_over::<drag::Drag>(move |s, d, _, _| {
            if d.has_dir() {
                s.border_b_2().border_color(accent)
            } else {
                s
            }
        })
        .drag_over::<ExternalPaths>(move |s, d, _, _| {
            if drag::external_may_have_dir(d) {
                s.border_b_2().border_color(accent)
            } else {
                s
            }
        })
        .on_mouse_move(|_, _, _| {
            if !platform::file_drag::is_hovering_native_drag() {
                return;
            }
            let op = match drag::incoming_may_have_dir() {
                Some(true) => platform::file_drag::DropOp::Copy,
                _ => platform::file_drag::DropOp::None,
            };
            platform::file_drag::claim_drop_op(op);
        })
        .on_drop(cx.listener(move |app, d: &drag::Drag, _, cx| {
            cx.stop_propagation();
            if d.has_dir() {
                platform::file_drag::accept_drop();
                app.pin(d.paths(), id, cx)
            }
        }))
        .on_drop(cx.listener(move |app, d: &ExternalPaths, _, cx| {
            cx.stop_propagation();
            if drag::external_may_have_dir(d) {
                platform::file_drag::accept_drop();
                platform::with_stored(d.0.to_vec(), app, cx, move |app, paths, cx| {
                    app.pin(paths, id, cx)
                })
            }
        }))
    }
    /// Put folders into a section. Files among them are left out.
    pub(super) fn pin(&mut self, paths: Vec<PathBuf>, id: u64, cx: &mut Cx) {
        let task = cx
            .background_executor()
            .spawn(async move { paths.into_iter().filter(|p| p.is_dir()).collect::<Vec<_>>() });
        cx.spawn(async move |this, cx| {
            let paths = task.await;
            this.update(cx, |app, cx| {
                let added = paths.first().map(|p| Selection::place(id, p));
                app.layout_edit(cx, |l| l.place(paths, id, None));
                if app.editing_sidebar()
                    && let Some(added) = added
                {
                    app.custom.selection = added;
                    app.reveal_edit();
                }
            })
            .ok();
        })
        .detach()
    }
    fn sidebar_header(&self, s: &Section, first: bool, open: f32, cx: &mut Cx) -> Stateful<Div> {
        let id = s.id;
        let t = look();
        let side = &t.theme.side;
        let title = s.title();
        let this = Selection::header(id);
        let naming = self.is_naming(&this, false);
        let menu = this.clone();
        let cell = row()
            .id(("section", id as usize))
            .group("section")
            .role(Role::Button)
            .aria_label(title.clone())
            .aria_expanded(!s.collapsed)
            .flex_shrink_0()
            .h(px(if t.theme.chrome.large_places {
                20.
            } else {
                22.
            }))
            .when(!first, |d| {
                d.mt(px(if t.theme.chrome.large_places { 7. } else { 11. }))
            })
            .px(px(6.))
            .when(t.theme.chrome.large_places, |d| d.pt(px(2.)))
            .gap(px(4.))
            .text_size(px(theme::heading_size(side.header)))
            .font_weight(side.header_weight)
            .text_color(if id == PROJECTS && self.pane().find.projects {
                t.accent_text
            } else {
                t.side_soft
            })
            .child(if naming {
                self.name_field()
            } else {
                let title = theme::heading(title, t.theme.details);
                div().flex_1().min_w_0().truncate().child(title)
            })
            .when(!naming && id == PROJECTS, |d| {
                d.child(header_tool(
                    "all-projects",
                    "rectangle.stack",
                    tr("All Projects"),
                    |app, w, cx| app.run("Projects", w, cx),
                    cx,
                ))
                .child(header_tool(
                    "add-project",
                    "plus",
                    tr("Add Project"),
                    |app, w, cx| app.add_project_menu(w, cx),
                    cx,
                ))
            })
            .when(!naming, |d| {
                let arrow = div().child(theme::disclosure(open, t.side_soft));
                d.child(arrow.when(open == 1., |d| {
                    d.invisible().group_hover("section", |s| s.visible())
                }))
            });
        if naming {
            return cell;
        }
        let cell = cell
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.leave_field(w, cx);
                    app.place_menu(menu.clone(), w, cx)
                }),
            )
            .on_click(cx.listener(move |app, _, w, cx| {
                app.leave_field(w, cx);
                if let Some(s) = app.settings.layout.section_mut(id) {
                    s.collapsed = !s.collapsed;
                    app.save(cx);
                    cx.notify()
                }
            }));
        let cell = self.shortcut(cell, this, cx);
        self.pins(cell, id, cx)
    }
    pub fn side(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
        self.settle_used();
        let t = look();
        let accent = t.accent;
        let l = &self.settings.layout;
        let row_height = theme::distance("place-height", l.row_height(&t.theme.side), w);
        let mut list = col()
            .id("places-list")
            .role(Role::List)
            .aria_label(tr("Sidebar"))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(if t.theme.compact { 8. } else { 10. }))
            .pb(px(12.));
        let mut first = true;
        for s in l.sections.iter().filter(|s| !s.hidden) {
            let places = self.shown_in(s);
            if s.id == MOST_USED && places.is_empty() {
                continue;
            }
            let open = theme::unfolding(("fold", s.id), !s.collapsed, w);
            list = list.child(self.sidebar_header(s, first, open, cx));
            first = false;
            if open == 0. {
                continue;
            }
            if s.id == PROJECTS {
                list = list.child(self.project_sidebar(row_height, open, w, cx));
                continue;
            }
            let mut rows = Vec::with_capacity(places.len() + 1);
            for p in &places {
                let row = self
                    .sidebar_row(s.id, p, row_height, w, cx)
                    .rounded(sidebar_corner())
                    .highlight(
                        rgba(0),
                        if self.is_lit_place(&p.path) {
                            rgba(0)
                        } else {
                            t.hover
                        },
                        false,
                    );
                rows.push((row_height, row.into_any_element()))
            }
            if s.id != MOST_USED {
                // Behind the last one there has to be a place to drop too.
                let id = s.id;
                let end = div()
                    .id(("end", id as usize))
                    .h(px(5.))
                    .flex_shrink_0()
                    .drag_over::<Shortcut>(move |s, d, _, _| {
                        if d.0.path.is_some() {
                            s.border_t_2().rounded_none().border_color(accent)
                        } else {
                            s
                        }
                    })
                    .on_drop(cx.listener(move |app, drag: &Shortcut, _, cx| {
                        cx.stop_propagation();
                        if let Some(path) = &drag.0.path
                            && !app.drop_marked(path, id, None, cx)
                        {
                            app.layout_edit(cx, |l| l.drop_at(&drag.0, &Selection::header(id)))
                        }
                    }));
                rows.push((5., self.pins(end, id, cx).into_any_element()))
            }
            list = list.child(theme::drawer(("places", s.id), open, rows));
        }
        // A section can also go below the last visible header.
        list = list.child(
            div()
                .id("sections-end")
                .min_h(px(12.))
                .flex_1()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.forget_marks(cx);
                }))
                .drag_over::<Shortcut>(move |s, drag, _, _| {
                    if drag.0.path.is_none() {
                        s.border_t_2().border_color(accent)
                    } else {
                        s
                    }
                })
                .on_drop(cx.listener(|app, drag: &Shortcut, _, cx| {
                    if drag.0.path.is_none() {
                        app.layout_edit(cx, |l| l.move_section(drag.0.section, None))
                    }
                })),
        );
        col()
            .id("places")
            .role(Role::Navigation)
            .aria_label(tr("Sidebar"))
            .w(px(self.full_side_width()))
            .flex_shrink_0()
            .h_full()
            .bg(t.side_fill())
            .font_family(t.theme.family)
            .border_r(px(if t.theme.chrome.large_places { 0.5 } else { 1. }))
            .border_color(t.divider)
            .on_hover(cx.listener(|app, inside: &bool, _, cx| {
                app.custom.hovered = *inside;
                if *inside {
                    app.measure_disks(cx)
                } else {
                    cx.notify()
                }
            }))
            .on_mouse_down_out(cx.listener(|app, _, _, cx| {
                    app.forget_marks(cx);
                }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _, w, cx| {
                    app.leave_field(w, cx);
                    app.menu_below(None, Choices::default(), w, cx)
                }),
            )
            .child(
                view::moves_window(row().id("side-top"), cx)
                    .h(px(self.top()))
                    .flex_shrink_0(),
            )
            .child(list)
    }
    pub(super) fn eject(&mut self, path: PathBuf, cx: &mut Cx) {
        let disk = self.custom.disks.iter().find(|d| d.path == path);
        let plugged = disk.is_none_or(|d| d.symbol != "server.rack");
        let title = disk.map_or_else(|| name(&path), |d| d.name.clone());
        let task = cx
            .background_executor()
            .spawn(async move { platform::eject(&path) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(()) => {
                        let words = if plugged {
                            trf("“%@” can be unplugged now", &[&title])
                        } else {
                            trf("“%@” is disconnected", &[&title])
                        };
                        app.announce(words, "eject.fill", cx)
                    }
                    Err(e) => {
                        app.fail(trf("“%@” couldn’t be ejected.", &[&title]), e);
                        cx.notify()
                    }
                }
                app.scan_places(cx);
            })
            .ok();
        })
        .detach()
    }
    /// All that can be done to something in the sidebar, also without dragging.
    fn place_menu(&mut self, on: Selection, w: &Window, cx: &mut Cx) {
        self.custom.selection = if on.section == MOST_USED {
            Selection::header(MOST_USED)
        } else {
            on.clone()
        };
        let mut m = Choices::default();
        match on.path.clone() {
            Some(path) if on.section == MOST_USED => {
                let [tab, pin, drop] = [path.clone(), path.clone(), path];
                m.add(tr("Open in New Tab"), |app, _, cx| app.new_tab(tab, cx))
                    .rule();
                m.add(tr("Pin to Favorites"), |app, _, cx| {
                    app.pin(vec![pin], FAVORITES, cx)
                });
                m.add(tr("Remove from Most Used"), |app, _, cx| {
                    app.layout_edit(cx, |l| {
                        l.excluded.insert(drop);
                    })
                });
                m.rule();
                self.used_lines(&mut m)
            }
            Some(path) => self.place_lines(&mut m, &on, path),
            None => self.section_lines(&mut m, on.section),
        }
        self.menu_below(Some(on.section), m, w, cx)
    }
    fn used_lines(&self, m: &mut Choices) {
        let l = &self.settings.layout;
        m.sub(tr("Number of Folders"), |m| {
            for n in COUNTS {
                m.line(
                    n.to_string(),
                    true,
                    Some(n == l.count),
                    None,
                    move |app, _, cx| app.layout_edit(cx, |l| l.count = n),
                );
            }
        });
        if !l.excluded.is_empty() {
            m.add(tr("Show Removed Folders Again"), |app, _, cx| {
                app.layout_edit(cx, |l| l.excluded.clear())
            });
        }
        m.add(tr("Clear History"), |app, _, cx| app.clear_history(cx));
    }
    pub(super) fn clear_history(&mut self, cx: &mut Cx) {
        self.layout_edit(cx, |l| {
            l.visits.clear();
            l.excluded.clear()
        })
    }
    fn place_lines(&self, m: &mut Choices, on: &Selection, path: PathBuf) {
        let l = &self.settings.layout;
        let (id, to) = (on.section, path.clone());
        m.add(tr("Open in New Tab"), |app, _, cx| app.new_tab(to, cx));
        if path == trash() {
            m.add(tr("Empty Trash…"), |app, w, cx| {
                app.run("Empty Trash", w, cx)
            });
        }
        if self
            .custom
            .disks
            .iter()
            .any(|d| d.path == path && d.ejectable)
        {
            let disk = path.clone();
            m.add(tr("Eject"), |app, _, cx| app.eject(disk, cx));
        }
        m.rule();
        let [name, look] = [on.clone(), on.clone()];
        m.add(tr("Rename…"), |app, w, cx| app.name_place(name, w, cx));
        m.add(tr("Icon and Color…"), |app, w, cx| {
            app.open_look(look, false, w, cx)
        });
        m.sub(tr("Move To"), |m| {
            for s in &l.sections {
                if s.id != id && !matches!(s.id, MOST_USED | PROJECTS) {
                    let (to, path) = (s.id, path.clone());
                    m.add(s.title(), move |app, _, cx| {
                        app.layout_edit(cx, |l| l.place(vec![path], to, None))
                    });
                }
            }
        });
        let shown = |p: &&Place| !p.hidden && !self.custom.missing.contains(&p.path);
        let items = l.section(id).map_or(&[][..], |s| &s.items);
        let around: Vec<_> = items.iter().filter(shown).map(|p| p.path.clone()).collect();
        if let Some(i) = around.iter().position(|p| *p == path) {
            let to = path.clone();
            moves(m, i, &around, move |app, before, cx| {
                app.layout_edit(cx, |l| l.place(vec![to], id, before.as_deref()))
            })
        }
        m.rule();
        let gone = on.clone();
        m.add(tr("Remove from Sidebar"), move |app, _, cx| {
            app.layout_edit(cx, |l| l.remove(&gone))
        });
    }
    fn section_lines(&self, m: &mut Choices, id: u64) {
        let l = &self.settings.layout;
        m.add(tr("Rename…"), move |app, w, cx| {
            app.name_place(Selection::header(id), w, cx)
        });
        if id == PROJECTS {
            m.named(self, tr("All Projects"), "Projects…").rule();
            self.add_project_choices(m);
            m.rule().command(self, "Developer Settings…");
            self.project_order_choices(m);
        } else if id == MOST_USED {
            self.used_lines(m)
        } else {
            // The folder you are in is usually the one to keep at hand.
            let here = self.pane().base().to_owned();
            if l.item(&here).is_none_or(|p| p.hidden) {
                let title = trf("Add “%@”", &[&paths::shown(&here)]);
                m.add(title, move |app, _, cx| app.pin(vec![here], id, cx));
            }
            m.add(tr("Add Folder…"), move |app, w, cx| {
                app.choose_folders(true, w, cx, move |app, paths, cx| app.pin(paths, id, cx))
            });
        }
        m.rule();
        let around: Vec<_> = l
            .sections
            .iter()
            .filter(|s| !s.hidden && (s.id != MOST_USED || !self.custom.used.is_empty()))
            .map(|s| s.id)
            .collect();
        if let Some(i) = around.iter().position(|s| *s == id) {
            moves(m, i, &around, move |app, before, cx| {
                app.layout_edit(cx, |l| l.move_section(id, before))
            })
        }
        m.rule();
        m.add(tr("Hide Section"), move |app, _, cx| {
            app.layout_edit(cx, |l| l.toggle(&Selection::header(id)))
        });
        if custom_section(id) {
            m.add(tr("Remove Section"), move |app, _, cx| {
                app.layout_edit(cx, |l| l.remove(&Selection::header(id)))
            });
        }
    }
    /// The lines every menu of the sidebar ends with.
    fn menu_below(&mut self, after: Option<u64>, mut m: Choices, w: &Window, cx: &mut Cx) {
        let l = &self.settings.layout;
        m.rule();
        m.add(tr("New Section"), move |app, w, cx| {
            app.new_section(after, w, cx)
        });
        m.sub(tr("Sections"), |m| {
            for s in &l.sections {
                let id = s.id;
                m.line(s.title(), true, Some(!s.hidden), None, move |app, _, cx| {
                    app.layout_edit(cx, |l| l.toggle(&Selection::header(id)))
                });
            }
        });
        m.sub(tr("Icon Size"), |m| {
            for (title, size) in [("Small", -1), ("Medium", 0), ("Large", 1)] {
                m.line(
                    tr(title),
                    true,
                    Some(size == l.size),
                    None,
                    move |app, _, cx| app.layout_edit(cx, |l| l.size = size),
                );
            }
        });
        m.rule();
        m.add(tr("Edit Sidebar…"), |app, w, cx| {
            app.run("Edit Sidebar", w, cx)
        });
        m.open(w, cx)
    }
}
/// Changing the order without a mouse. `to` gets what it goes in front of.
pub(crate) fn moves<T: Clone + 'static>(
    m: &mut Choices,
    i: usize,
    around: &[T],
    to: impl FnOnce(&mut Browser, Option<T>, &mut Cx) + Clone + 'static,
) {
    let up = i.checked_sub(1).and_then(|i| around.get(i)).cloned();
    let down = around.get(i + 2).cloned();
    let again = to.clone();
    m.line(
        tr("Move Up"),
        i > 0,
        Some(false),
        None,
        move |app, _, cx| to(app, up, cx),
    );
    let more = i + 1 < around.len();
    m.line(
        tr("Move Down"),
        more,
        Some(false),
        None,
        move |app, _, cx| again(app, down, cx),
    );
}
/// A symbol picked on a newer macOS may not exist here; then it is a folder.
fn plain_icon(name: &str, size: f32, color: Rgba) -> Div {
    let picture = platform::symbol(name, size, color)
        .or_else(|| platform::symbol("folder", size, color));
    view::symbol_picture(picture)
}
// The list already provides the horizontal gutter. Selection and hover
// should both span the entire clickable row, including its inner padding.
pub fn sidebar_selection() -> AnyElement {
    let t = look();
    theme::emphasize(
        theme::plate(
            t.theme.side.mark,
            0.,
            t.side_selection,
            Some(t.side_mark),
            [false; 2],
        ),
        "place-selection",
    )
}
pub fn sidebar_corner() -> Pixels {
    match look().theme.side.mark {
        theme::Mark::Fill { corner, .. } | theme::Mark::Outline { corner, .. } => px(corner),
        theme::Mark::Underline { .. } => px(0.),
    }
}
/// A symbol as the theme wants it: a line drawing, filled, or cut out of a tile.
fn place_icon(name: &str, size: f32, color: Rgba, under: Rgba, icons: Icons) -> Div {
    if icons == Icons::Outline {
        return plain_icon(name, size, color);
    }
    let filled = |size, color| {
        // Avoid heap allocation for the common `"{name}.fill"` lookup.
        let mut stack = [0u8; 64];
        let picture = if name.len() + 5 <= stack.len() {
            stack[..name.len()].copy_from_slice(name.as_bytes());
            stack[name.len()..name.len() + 5].copy_from_slice(b".fill");
            // SAFETY: `name` is valid UTF-8 and `.fill` is ASCII.
            let variant = unsafe { std::str::from_utf8_unchecked(&stack[..name.len() + 5]) };
            platform::symbol(variant, size, color)
        } else {
            let variant = format!("{name}.fill");
            platform::symbol(&variant, size, color)
        };
        if picture.is_some() {
            view::symbol_picture(picture)
        } else {
            plain_icon(name, size, color)
        }
    };
    if let Icons::Tile(corner) = icons {
        row().justify_center().child(
            row()
                .size(px(size + 6.))
                .justify_center()
                .rounded(px(corner))
                .bg(color)
                .child(filled(
                    size * 0.72,
                    theme::Look::legible(under, color, theme::foreground(color)),
                )),
        )
    } else {
        filled(size, color)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn order(l: &Layout, id: u64) -> Vec<&str> {
        let s = l.section(id).unwrap();
        s.items.iter().map(|p| p.path.to_str().unwrap()).collect()
    }
    #[::core::prelude::v1::test]
    fn sidebar_rows_fit_their_icons_in_every_theme() {
        let mut layout = Layout::default();
        for theme in theme::all() {
            let side = &theme.side;
            assert_eq!(side.mark.inset(), 0., "{}", theme.name);
            let border = match side.mark {
                theme::Mark::Outline { width, .. } | theme::Mark::Underline { width, .. } => width,
                _ => 0.,
            };
            for style in [
                IconStyle::Theme,
                IconStyle::Outline,
                IconStyle::Filled,
                IconStyle::Tile,
            ] {
                layout.style = style;
                for size in -1..=1 {
                    layout.size = size;
                    let extra = if matches!(layout.icons(side), Icons::Tile(_)) {
                        6.
                    } else {
                        0.
                    };
                    let height = side.icon + 2. * f32::from(size) + extra;
                    assert!(layout.icon_width(side) >= height, "{}", theme.name);
                    let mut previous = 0.;
                    for spacing in -1..=1 {
                        layout.spacing = spacing;
                        let row = layout.row_height(side);
                        assert!(
                            row >= height + 2. * (border + 1.) && row >= previous,
                            "{}",
                            theme.name
                        );
                        previous = row;
                    }
                }
            }
        }
    }
    #[::core::prelude::v1::test]
    fn only_a_nearly_full_disk_speaks_up() {
        assert!(!is_nearly_full((274, 994)));
        assert!(is_nearly_full((38, 994)));
        assert!(is_nearly_full((0, 994)));
    }
    #[::core::prelude::v1::test]
    fn dropping_goes_in_front_or_last() {
        let mut l = Layout::default();
        l.sections[0].items.clear();
        l.place(
            ["/a", "/b", "/c"].map(PathBuf::from).to_vec(),
            FAVORITES,
            None,
        );
        let at = |p: &str| Selection::place(FAVORITES, Path::new(p));
        l.drop_at(&at("/a"), &at("/c"));
        assert_eq!(order(&l, FAVORITES), ["/b", "/a", "/c"]);
        l.drop_at(&at("/c"), &at("/b"));
        assert_eq!(order(&l, FAVORITES), ["/c", "/b", "/a"]);
        l.drop_at(&at("/c"), &Selection::header(FAVORITES));
        assert_eq!(order(&l, FAVORITES), ["/b", "/a", "/c"]);
        l.drop_at(&at("/a"), &at("/a"));
        assert_eq!(order(&l, FAVORITES), ["/b", "/a", "/c"]);
        l.drop_at(&at("/a"), &Selection::header(MOST_USED));
        assert_eq!(order(&l, FAVORITES), ["/b", "/a", "/c"]);
    }
    #[::core::prelude::v1::test]
    fn legacy_projects_join_the_layout_without_taking_over_a_custom_section() {
        let mut l: Layout =
            serde_json::from_str(r#"{"sections":[{"id":3,"label":"Personal"}]}"#).unwrap();
        l.include_projects(true, true);
        l.normalize();
        assert!(!l.shows_projects());
        assert!(l.section(PROJECTS).unwrap().collapsed);
        assert_eq!(l.section(3).unwrap().title(), "Personal");
        l.toggle_projects();
        l.drop_at(&Selection::header(PROJECTS), &Selection::header(MOST_USED));
        let mut restored: Layout =
            serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        restored.include_projects(true, true);
        restored.normalize();
        assert!(restored == l);
        restored.drop_at(
            &Selection::place(LOCATIONS, Path::new("/")),
            &Selection::header(PROJECTS),
        );
        assert!(restored == l);
    }
    #[::core::prelude::v1::test]
    fn sections_change_places() {
        let mut l = Layout::default();
        let ids = |l: &Layout| l.sections.iter().map(|s| s.id).collect::<Vec<_>>();
        l.move_section(FAVORITES, Some(LOCATIONS));
        assert_eq!(ids(&l), [MOST_USED, FAVORITES, LOCATIONS, PROJECTS]);
        l.move_section(MOST_USED, None);
        assert_eq!(ids(&l), [FAVORITES, LOCATIONS, PROJECTS, MOST_USED]);
        l.move_section(LOCATIONS, Some(FAVORITES));
        assert_eq!(ids(&l), [LOCATIONS, FAVORITES, PROJECTS, MOST_USED]);
    }
}
