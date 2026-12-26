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
            .rounded(px(7.))
            .shadow_md()
            .child(self.1.clone())
    }
}
impl Layout {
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
    pub(super) fn move_section(&mut self, id: u64, before: Option<u64>) {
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
        missing,
        moved,
        known,
        watch,
    }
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
        let paths = paths.chain(self.settings.viewed()).cloned().collect();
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
                    cx.notify()
                }
                app.place_disks(cx);
                for (from, to) in &found.moved {
                    app.settings.moved(from, to)
                }
                cx.global_mut::<jobs::Jobs>().follow(&found.moved);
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
        let l = &self.settings.layout;
        if !self.custom.hovered {
            let places = l.most_used(&self.custom.missing);
            self.custom.used = places.into_iter().map(|p| p.path).collect()
        }
    }
    pub(super) fn places_in(&self, s: &Section) -> Vec<Place> {
        if s.id != MOST_USED {
            return s.items.clone();
        }
        let l = &self.settings.layout;
        let used = self.custom.used.iter();
        used.map(|p| l.item(p).cloned().unwrap_or_else(|| Place::new(p.clone())))
            .collect()
    }
    // A distinct type of drag: a shortcut can change its place in the
    // sidebar, never move its real folder into another one.
    pub(super) fn shortcut(
        &self,
        cell: Stateful<Div>,
        selection: Selection,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let title = selection.title(&self.settings.layout, &self.custom.disks);
        let cell = cell.on_drag(Shortcut(selection.clone(), title), |drag, _, _, cx| {
            cx.new(|_| drag.clone())
        });
        // Most Used fills itself; only the section as a whole can move.
        let fixed = selection.section == MOST_USED;
        cell.drag_over::<Shortcut>(move |s, d, _, _| {
            if fixed && d.0.path.is_some() {
                return s;
            }
            s.border_t_2().border_color(t.accent)
        })
        .on_drop(cx.listener(move |app, drag: &Shortcut, _, cx| {
            cx.stop_propagation();
            if !fixed || drag.0.path.is_none() {
                app.layout_edit(cx, |l| l.drop_at(&drag.0, &selection))
            }
        }))
    }
    fn name_field(&self) -> Div {
        view::field(&self.input).h(px(22.)).flex_1().min_w_0()
    }
    fn sidebar_row(&self, id: u64, place: &Place, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let side = &t.theme.side;
        let selection = Selection::place(id, &place.path);
        let step = f32::from(self.settings.layout.size);
        let disks = &self.custom.disks;
        let title = place.title(disks);
        let path = place.path.clone();
        let chosen = path == self.pane().base();
        let naming = self.is_naming(&selection, false);
        let ink = if chosen { t.side_chosen } else { t.side_ink };
        // A color someone picked wins over the theme's, a little nearer to the
        // ink where it could not be seen otherwise.
        let under = theme::over(t.sidebar, t.window);
        let color = match place.color() {
            Some(color) if chosen => {
                theme::Look::legible(color, theme::over(t.side_selection, under), ink)
            }
            Some(color) => theme::Look::legible(color, under, ink),
            None if chosen && t.id > 0 => ink,
            None => t.side_icon,
        };
        let icon = place_icon(place.symbol(disks), side.icon + step * 2., color, under);
        let (menu, tab, eject) = (selection.clone(), path.clone(), path.clone());
        let ejectable = disks.iter().any(|d| d.path == path && d.ejectable);
        let cell = row()
            .id(SharedString::from(format!("{id}-{}", path.display())))
            .role(Role::ListItem)
            .aria_label(title.clone())
            .aria_selected(chosen)
            .relative()
            .h(px(side.row + if step > 0. { 8. } else { step * 4. }))
            .flex_shrink_0()
            .px(px(10.))
            .gap(px(6.))
            .text_size(px(side.size + step * 2.))
            .font_weight(side.weight)
            .text_color(ink)
            .when(chosen, |d| {
                d.child(theme::plate(
                    side.mark,
                    0.,
                    t.side_selection,
                    Some(t.accent),
                    [false; 2],
                ))
            })
            .child(icon.relative().w(px(20. + step * 3.)))
            .child(if naming {
                self.name_field()
            } else {
                div().relative().flex_1().min_w_0().truncate().child(title)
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
                        .child(symbol("eject.fill", 10., t.side_soft))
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
            .tooltip(tip(paths::short(&path)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.leave_field(w, cx);
                    app.custom.at = e.position;
                    app.place_menu(menu.clone(), w, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |app, _, _, cx| app.new_tab_behind(tab.clone(), cx)),
            )
            .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                app.leave_field(w, cx);
                if event.modifiers().platform {
                    app.new_tab(path.clone(), cx)
                } else {
                    app.go(path.clone(), cx)
                }
            }));
        drag::target(cell, place.path.clone(), cx)
    }
    /// Folders from outside dropped here get a shortcut in this section.
    fn pins(&self, cell: Stateful<Div>, id: u64, cx: &mut Cx) -> Stateful<Div> {
        if id == MOST_USED {
            return cell;
        }
        let t = look();
        cell.drag_over::<drag::Drag>(move |s, d, _, _| {
            if d.0.iter().any(|(_, dir)| *dir) {
                s.border_b_2().border_color(t.accent)
            } else {
                s
            }
        })
        .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_b_2().border_color(t.accent))
        .on_drop(cx.listener(move |app, d: &drag::Drag, _, cx| {
            cx.stop_propagation();
            app.pin(d.paths(), id, cx)
        }))
        .on_drop(cx.listener(move |app, d: &ExternalPaths, _, cx| {
            cx.stop_propagation();
            app.pin(d.0.to_vec(), id, cx)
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
                app.layout_edit(cx, |l| l.place(paths, id, None))
            })
            .ok();
        })
        .detach()
    }
    fn sidebar_header(&self, s: &Section, first: bool, cx: &mut Cx) -> Stateful<Div> {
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
            .h(px(22.))
            .when(!first, |d| d.mt(px(11.)))
            .px(px(6.))
            .gap(px(4.))
            .text_size(px(side.header))
            .font_weight(side.header_weight)
            .text_color(t.side_soft)
            .child(if naming {
                self.name_field()
            } else {
                div().flex_1().min_w_0().truncate().child(title)
            })
            .when(!naming, |d| {
                let arrow = if s.collapsed {
                    "chevron.right"
                } else {
                    "chevron.down"
                };
                d.child(symbol(arrow, 9., t.side_soft).when(!s.collapsed, |d| {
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
    pub fn side(&mut self, w: &Window, cx: &mut Cx) -> impl IntoElement + use<> {
        self.settle_used();
        let t = look();
        let l = &self.settings.layout;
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
            let mut places = self.places_in(s);
            places.retain(|p| {
                (s.id == MOST_USED || !p.hidden) && !self.custom.missing.contains(&p.path)
            });
            if s.id == MOST_USED && places.is_empty() {
                continue;
            }
            list = list.child(self.sidebar_header(s, first, cx));
            first = false;
            if s.collapsed {
                continue;
            }
            for p in &places {
                list = list.child(self.sidebar_row(s.id, p, cx))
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
                            s.border_t_2().border_color(t.accent)
                        } else {
                            s
                        }
                    })
                    .on_drop(cx.listener(move |app, drag: &Shortcut, _, cx| {
                        cx.stop_propagation();
                        if drag.0.path.is_some() {
                            app.layout_edit(cx, |l| l.drop_at(&drag.0, &Selection::header(id)))
                        }
                    }));
                list = list.child(self.pins(end, id, cx))
            }
        }
        let full = w.is_fullscreen();
        col()
            .id("places")
            .role(Role::Navigation)
            .aria_label(tr("Sidebar"))
            .w(px(self.side_width()))
            .flex_shrink_0()
            .h_full()
            .bg(t.sidebar)
            .font_family(t.theme.family)
            .border_r_1()
            .border_color(t.line)
            .on_hover(cx.listener(|app, inside: &bool, _, cx| {
                app.custom.hovered = *inside;
                if !inside {
                    cx.notify()
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _, w, cx| {
                    app.leave_field(w, cx);
                    app.menu_below(None, Choices::default(), w, cx)
                }),
            )
            .child(
                row()
                    .h(px(t.toolbar()))
                    .flex_shrink_0()
                    .pl(px(if full { 12. } else { 95. }))
                    .window_control_area(WindowControlArea::Drag)
                    .child(self.side_button(cx)),
            )
            .child(list)
    }
    pub(super) fn eject(&mut self, path: PathBuf, cx: &mut Cx) {
        let task = cx
            .background_executor()
            .spawn(async move { platform::eject(&path) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                if let Err(e) = result {
                    app.fail(tr("The disk couldn’t be ejected."), e);
                    cx.notify()
                }
                app.scan_places(cx);
            })
            .ok();
        })
        .detach()
    }
    /// All that can be done to something in the sidebar, also without dragging.
    fn place_menu(&mut self, on: Selection, w: &Window, cx: &mut Cx) {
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
                if s.id != id && s.id != MOST_USED {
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
        if id == MOST_USED {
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
        let around: Vec<_> = l.sections.iter().map(|s| s.id).collect();
        if let Some(i) = around.iter().position(|s| *s == id) {
            moves(m, i, &around, move |app, before, cx| {
                app.layout_edit(cx, |l| l.move_section(id, before))
            })
        }
        m.rule();
        m.add(tr("Hide Section"), move |app, _, cx| {
            app.layout_edit(cx, |l| l.toggle(&Selection::header(id)))
        });
        if id > LOCATIONS {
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
fn moves<T: Clone + 'static>(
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
pub(super) fn plain_icon(name: &str, size: f32, color: Rgba) -> Div {
    let known = platform::symbol(name, size, color).is_some();
    symbol(if known { name } else { "folder" }, size, color)
}
/// A symbol as the theme wants it: a line drawing, filled, or cut out of a tile.
pub(super) fn place_icon(name: &str, size: f32, color: Rgba, under: Rgba) -> Div {
    let filled = format!("{name}.fill");
    let known = |name: &str| platform::symbol(name, size, color).is_some();
    let filled = if known(&filled) { &filled } else { name };
    match look().theme.side.icons {
        Icons::Outline => plain_icon(name, size, color),
        Icons::Filled => symbol(filled, size, color),
        Icons::Tile(corner) => row().justify_center().child(
            row()
                .size(px(size + 6.))
                .justify_center()
                .rounded(px(corner))
                .bg(color)
                .child(symbol(
                    filled,
                    size * 0.72,
                    theme::over(under, rgb(0xFFFFFF)),
                )),
        ),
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
    fn sections_change_places() {
        let mut l = Layout::default();
        let ids = |l: &Layout| l.sections.iter().map(|s| s.id).collect::<Vec<_>>();
        l.move_section(FAVORITES, Some(LOCATIONS));
        assert_eq!(ids(&l), [MOST_USED, FAVORITES, LOCATIONS]);
        l.move_section(MOST_USED, None);
        assert_eq!(ids(&l), [FAVORITES, LOCATIONS, MOST_USED]);
        l.move_section(LOCATIONS, Some(FAVORITES));
        assert_eq!(ids(&l), [LOCATIONS, FAVORITES, MOST_USED]);
    }
}
