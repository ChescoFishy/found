//! Edit Sidebar and Icon and Color. Both work on the sidebar itself, so every
//! change shows at once behind them and undo takes it back.
use super::*;
use dialog::{heading, risky, sheet};
use places::Selection;
use theme::look;
use view::{button, main_button, tip};

const COLUMNS: usize = 9;
const SYMBOLS: [&str; 72] = [
    "folder",
    "house",
    "star",
    "heart",
    "bookmark",
    "pin",
    "flag",
    "tag",
    "bolt",
    "briefcase",
    "building.2",
    "graduationcap",
    "book",
    "books.vertical",
    "newspaper",
    "doc",
    "doc.text",
    "note.text",
    "tray",
    "archivebox",
    "shippingbox",
    "cart",
    "creditcard",
    "dollarsign.circle",
    "chart.bar",
    "chart.pie",
    "calendar",
    "clock",
    "envelope",
    "bubble.left",
    "phone",
    "person",
    "person.2",
    "globe",
    "network",
    "server.rack",
    "photo",
    "camera",
    "film",
    "play.rectangle",
    "music.note",
    "mic",
    "headphones",
    "gamecontroller",
    "paintbrush",
    "paintpalette",
    "pencil",
    "scissors",
    "hammer",
    "wrench.and.screwdriver",
    "gearshape",
    "terminal",
    "curlybraces",
    "cpu",
    "desktopcomputer",
    "laptopcomputer",
    "externaldrive",
    "internaldrive",
    "icloud",
    "arrow.down.circle",
    "lock",
    "key",
    "trash",
    "airplane",
    "car",
    "map",
    "leaf",
    "pawprint",
    "cup.and.saucer",
    "gift",
    "lightbulb",
    "sparkles",
];

impl Layout {
    pub(super) fn toggle(&mut self, s: &Selection) {
        if let Some(path) = &s.path {
            if let Some(p) = self.item_mut(path) {
                p.hidden = !p.hidden
            }
        } else if let Some(section) = self.section_mut(s.section) {
            section.hidden = !section.hidden
        }
    }
    /// What Found puts there by itself would come back, so it is hidden.
    pub(super) fn remove(&mut self, s: &Selection) {
        if let Some(path) = &s.path {
            if s.section == MOST_USED {
                self.excluded.insert(path.clone());
            } else if automatic(path) {
                if let Some(p) = self.item_mut(path) {
                    p.hidden = true
                }
            } else {
                self.take(path);
            }
        } else if s.section > LOCATIONS
            && let Some(i) = self.sections.iter().position(|a| a.id == s.section)
        {
            let removed = self.sections.remove(i);
            if let Some(loc) = self.section_mut(LOCATIONS) {
                loc.items
                    .extend(removed.items.into_iter().filter(|p| automatic(&p.path)))
            }
        }
    }
    fn reset_sidebar(&mut self, disks: &[PathBuf]) {
        let mut defaults = Self::default();
        std::mem::swap(&mut defaults.toolbar, &mut self.toolbar);
        std::mem::swap(&mut defaults.visits, &mut self.visits);
        defaults.include(disks);
        *self = defaults
    }
    /// A name like the one it has anyway is no name of its own.
    fn call(&mut self, what: &Selection, text: String) {
        if let Some(path) = &what.path {
            if let Some(item) = self.item_mut(path) {
                item.label = if text == paths::shown(path) {
                    String::new()
                } else {
                    text
                }
            }
        } else if let Some(s) = self.section_mut(what.section) {
            s.label.clear();
            if text != s.title() {
                s.label = text
            }
        }
    }
    fn is_shown(&self, path: &Path) -> bool {
        self.is_favorite(path)
    }
}

impl Browser {
    pub(super) fn is_naming(&self, what: &Selection, in_editor: bool) -> bool {
        self.panel == "Sidebar Name"
            && self.custom.from_editor == in_editor
            && self.custom.naming.as_ref() == Some(what)
    }
    pub(super) fn name_place(&mut self, what: Selection, w: &mut Window, cx: &mut Cx) {
        self.custom.from_editor = self.panel == "Edit Sidebar";
        let title = what.title(&self.settings.layout, &self.custom.disks);
        self.custom.naming = Some(what);
        self.prompt("Sidebar Name", title, w, cx)
    }
    /// Done typing a name; `keep` tells Return from Escape.
    pub fn accept_name(&mut self, keep: bool, w: &mut Window, cx: &mut Cx) {
        let fresh = std::mem::take(&mut self.custom.fresh);
        let text = self.input.read(cx).content.trim().to_owned();
        self.panel = self.behind();
        w.focus(&self.focus, cx);
        cx.notify();
        let Some(what) = self.custom.naming.take().filter(|_| keep) else {
            return;
        };
        if fresh {
            self.settings.layout.call(&what, text);
            self.save(cx)
        } else {
            self.layout_edit(cx, |l| l.call(&what, text))
        }
    }
    /// Where closing a name or a popover leads.
    fn behind(&self) -> &'static str {
        if self.custom.from_editor {
            "Edit Sidebar"
        } else {
            ""
        }
    }
    pub(super) fn new_section(&mut self, after: Option<u64>, w: &mut Window, cx: &mut Cx) {
        let l = &self.settings.layout;
        let id = l.sections.iter().map(|s| s.id).max().unwrap_or(LOCATIONS) + 1;
        self.layout_edit(cx, |l| {
            let at = l.sections.iter().position(|s| Some(s.id) == after);
            let at = at.map_or(l.sections.len(), |i| i + 1);
            l.sections.insert(at, Section::new(id, vec![]))
        });
        self.sidebar = true;
        let what = Selection::header(id);
        self.custom.selection = what.clone();
        self.name_place(what, w, cx);
        self.custom.fresh = true
    }
    /// The folders that are selected, or the one on show.
    fn add_selected(&mut self, cx: &mut Cx) {
        let pane = self.pane();
        let folders = pane.rows.iter().filter(|r| r.is_folder());
        let mut paths: Vec<_> = folders
            .filter(|r| pane.selected.contains(&r.path))
            .map(|r| r.path.clone())
            .collect();
        if paths.is_empty() {
            paths.push(pane.base().into())
        }
        paths.retain(|path| !self.settings.layout.is_shown(path));
        self.layout_edit(cx, |l| l.place(paths, FAVORITES, None))
    }
    pub(super) fn open_look(
        &mut self,
        what: Selection,
        from_editor: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let Some(place) = what
            .path
            .as_ref()
            .and_then(|p| self.settings.layout.item(p))
        else {
            return;
        };
        let name = place.symbol(&self.custom.disks).to_owned();
        let name = if SYMBOLS.contains(&name.as_str()) {
            String::new()
        } else {
            name
        };
        self.custom.selection = what;
        self.custom.from_editor = from_editor;
        self.panel = "Icon and Color";
        self.input.update(cx, |input, _| {
            input.hint(tr("SF Symbol name"));
            input.fill(name)
        });
        // Picking comes first; typing the name of a symbol is the exception.
        w.focus(&self.focus, cx);
        cx.notify()
    }
    fn restyle(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Place)) {
        let Some(path) = self.custom.selection.path.clone() else {
            return;
        };
        self.layout_edit(cx, |l| {
            if let Some(place) = l.item_mut(&path) {
                change(place)
            }
        })
    }
    /// Shows a symbol as soon as what was typed is the name of one.
    pub fn type_symbol(&mut self, text: &str, cx: &mut Cx) {
        let name = text.trim().to_lowercase();
        if platform::has_symbol(&name) {
            self.restyle(cx, |p| p.icon = name)
        }
    }
    pub fn customize_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) -> bool {
        let key = k.key.as_str();
        if self.panel == "Sidebar Name" {
            match key {
                "enter" => self.accept_name(true, w, cx),
                "escape" => self.accept_name(false, w, cx),
                _ => return false,
            }
            return true;
        }
        if !is_panel(self.panel) {
            return false;
        }
        if k.modifiers.platform {
            return false;
        }
        match (self.panel, key) {
            ("Icon and Color", "escape" | "enter") | ("Reset the sidebar?", "escape") => {
                self.close_look(w, cx)
            }
            ("Customize Toolbar", "enter") => self.dismiss(w, cx),
            ("Edit Sidebar", _) => return self.editor_key(key, w, cx),
            _ => return false,
        }
        true
    }
    pub fn close_look(&mut self, w: &mut Window, cx: &mut Cx) {
        self.panel = self.behind();
        w.focus(&self.focus, cx);
        cx.notify()
    }
    fn editor_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let selected = self.custom.selection.clone();
        let owned = selected.section != MOST_USED || selected.path.is_none();
        match key {
            "enter" if owned => self.name_place(selected, w, cx),
            "space" if owned => self.layout_edit(cx, |l| l.toggle(&selected)),
            "backspace" | "delete" => self.layout_edit(cx, |l| l.remove(&selected)),
            "up" | "down" => {
                let lines = self.editor_lines();
                let i = lines.iter().position(|s| *s == selected).unwrap_or(0);
                let next = if key == "up" {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(lines.len().saturating_sub(1))
                };
                self.custom.selection = lines[next].clone();
                self.custom.scroll.scroll_to_item(next);
                cx.notify()
            }
            _ => return false,
        }
        true
    }
    /// What the editor lists. Most Used is one line, as it fills itself.
    fn editor_lines(&self) -> Vec<Selection> {
        let mut lines = vec![];
        for s in &self.settings.layout.sections {
            lines.push(Selection::header(s.id));
            if s.id != MOST_USED {
                lines.extend(s.items.iter().map(|p| Selection::place(s.id, &p.path)))
            }
        }
        lines
    }
    pub fn customize(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) -> bool {
        if self.toolbar_action(cmd, cx) {
            return true;
        }
        match cmd {
            "Edit Sidebar" => {
                self.custom.from_editor = false;
                self.panel = cmd
            }
            "Add to Sidebar" => self.add_selected(cx),
            "Ask to Reset" => {
                self.custom.from_editor = true;
                self.panel = "Reset the sidebar?"
            }
            "Reset Sidebar" => {
                let disks: Vec<_> = self.custom.disks.iter().map(|d| d.path.clone()).collect();
                self.custom.selection = Selection::default();
                self.layout_edit(cx, |l| l.reset_sidebar(&disks));
                self.close_look(w, cx)
            }
            "Dismiss" if matches!(self.panel, "Icon and Color" | "Reset the sidebar?") => {
                self.close_look(w, cx)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    pub fn customize_panel(&self, cx: &mut Cx) -> AnyElement {
        match self.panel {
            "Icon and Color" => self.look_panel(cx).into_any_element(),
            "Reset the sidebar?" => self
                .message_box(
                    "exclamationmark.triangle.fill",
                    tr("Reset the sidebar?"),
                    tr("Your sections, names, icons and order go away. Your folders are not touched."),
                )
                .child(
                    row()
                        .justify_end()
                        .gap(px(8.))
                        .child(button(tr("Cancel"), "Dismiss", cx))
                        .child(risky(button(tr("Reset"), "Reset Sidebar", cx))),
                )
                .into_any_element(),
            "Customize Toolbar" => self.toolbar_sheet(cx),
            _ => self.editor_sheet(cx).into_any_element(),
        }
    }
    fn editor_line(&self, what: Selection, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let l = &self.settings.layout;
        let disks = &self.custom.disks;
        let active = self.custom.selection == what;
        let place = what.path.as_ref().and_then(|p| l.item(p));
        let missing = what
            .path
            .as_ref()
            .is_some_and(|p| self.custom.missing.contains(p));
        let visible = match place {
            Some(p) => !p.hidden,
            None => l.section(what.section).is_some_and(|s| !s.hidden),
        };
        let title = what.title(l, disks);
        let ink = if active { t.chosen } else { t.ink };
        let soft = if active { t.chosen_soft } else { t.soft };
        let detail = match &what.path {
            Some(_) if missing => tr("Not found"),
            Some(p) => paths::short(p),
            None if what.section == MOST_USED => tr("Fills itself with the folders you open most"),
            None => String::new(),
        };
        let key = match &what.path {
            Some(p) => format!("line {}", p.display()),
            None => format!("line {}", what.section),
        };
        let naming = self.is_naming(&what, true);
        let toggle = what.clone();
        let line = row()
            .id(SharedString::from(key))
            .role(Role::ListItem)
            .aria_label(title.clone())
            .aria_selected(active)
            .h(px(26.))
            .flex_shrink_0()
            .px(px(8.))
            .gap(px(6.))
            .rounded(px(6.))
            .text_color(ink)
            .when(active, |d| d.bg(t.selection))
            .when(place.is_none(), |d| d.font_weight(FontWeight::SEMIBOLD))
            .when(place.is_some(), |d| d.pl(px(24.)))
            .child(
                settings::tick(visible)
                    .id("shown")
                    .role(Role::CheckBox)
                    .aria_label(title.clone())
                    .aria_toggled(if visible {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.layout_edit(cx, |l| l.toggle(&toggle))
                    })),
            )
            .children(place.map(|p| {
                let color = if active {
                    t.chosen
                } else {
                    p.color().unwrap_or(t.accent)
                };
                places::plain_icon(p.symbol(disks), 14., color)
                    .w(px(20.))
                    .when(!visible || missing, |d| d.opacity(0.4))
            }))
            .child(if naming {
                view::field(&self.input).h(px(20.)).flex_1().min_w_0()
            } else {
                div()
                    .flex_shrink_0()
                    .max_w(relative(0.55))
                    .truncate()
                    .when(!visible || missing, |d| d.opacity(0.5))
                    .child(title)
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_right()
                    .text_size(px(11.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(soft)
                    .truncate()
                    .child(detail),
            );
        if naming {
            return line;
        }
        self.shortcut(line, what.clone(), cx).on_click(cx.listener(
            move |app, e: &ClickEvent, w, cx| {
                app.leave_field(w, cx);
                app.custom.selection = what.clone();
                if e.click_count() == 2 {
                    app.name_place(what.clone(), w, cx)
                }
                cx.notify()
            },
        ))
    }
    fn add_menu(&mut self, w: &Window, cx: &mut Cx) {
        let mut m = context::Choices::default();
        // Most Used takes no folders of its own.
        let into = match self.custom.selection.section {
            MOST_USED => FAVORITES,
            id => id,
        };
        m.add(tr("Add Folder…"), move |app, w, cx| {
            app.choose_folders(true, w, cx, move |app, paths, cx| app.pin(paths, into, cx))
        });
        m.add(tr("New Section"), move |app, w, cx| {
            app.new_section(Some(app.custom.selection.section), w, cx)
        });
        m.rule();
        let h = home();
        let usual = [
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Movies",
            "Music",
        ];
        let usual = usual.iter().map(|name| h.join(name));
        let usual = std::iter::once(h.clone())
            .chain(usual)
            .chain([PathBuf::from("/Applications")]);
        for path in usual.filter(|p| self.settings.layout.item(p).is_none()) {
            m.add(paths::shown(&path), move |app, _, cx| {
                app.pin(vec![path], into, cx)
            });
        }
        m.open(w, cx)
    }
    /// How many folders Most Used shows, in the editor and in settings.
    pub fn used_button(&self, cx: &mut Cx) -> Stateful<Div> {
        let counts = |app: &Browser| {
            let now = app.settings.layout.count;
            COUNTS
                .map(|n| {
                    let title = locale::trf("%d folders", &[&n]);
                    settings::choice(title, n == now, move |app, _, cx| {
                        app.layout_edit(cx, |l| l.count = n)
                    })
                })
                .into()
        };
        settings::menu_button("used", counts, self, cx)
    }
    pub fn size_button(&self, cx: &mut Cx) -> Stateful<Div> {
        let sizes = |app: &Browser| {
            let now = app.settings.layout.size;
            [("Small", -1), ("Medium", 0), ("Large", 1)]
                .map(|(title, size)| {
                    settings::choice(tr(title), size == now, move |app, _, cx| {
                        app.layout_edit(cx, |l| l.size = size)
                    })
                })
                .into()
        };
        settings::menu_button("size", sizes, self, cx)
    }
    pub fn editor_sheet(&self, cx: &mut Cx) -> Div {
        let t = look();
        let lines = self.editor_lines();
        let list = col()
            .id("sidebar-editor")
            .role(Role::List)
            .aria_label(tr("Edit Sidebar"))
            .track_scroll(&self.custom.scroll)
            .flex_1()
            .min_h(px(120.))
            .overflow_y_scroll()
            .rounded(px(8.))
            .border_1()
            .border_color(t.line)
            .bg(t.field)
            .p(px(4.))
            .children(lines.into_iter().map(|s| self.editor_line(s, cx)));
        let tool = |id: &'static str, icon, label: &str| {
            row()
                .id(id)
                .role(Role::Button)
                .aria_label(tr(label))
                .justify_center()
                .w(px(28.))
                .h(px(22.))
                .rounded(px(6.))
                .bg(t.button)
                .hover(move |s| s.bg(t.pressed))
                .child(symbol(icon, 12., t.ink))
                .tooltip(tip(tr(label)))
        };
        let selected = &self.custom.selection;
        let place = selected.path.is_some() && selected.section != MOST_USED;
        let removable = place || selected.section > LOCATIONS;
        sheet(460.)
            .h(px(560.))
            .gap(px(10.))
            .child(heading(tr("Edit Sidebar")))
            .child(div().text_size(px(11.)).text_color(t.soft).child(tr(
                "Drag sections and folders to arrange them. Double-click a name to change it here; the folder keeps its own.",
            )))
            .child(list)
            .child(
                row()
                    .gap(px(6.))
                    .child(
                        tool("add", "plus", "Add")
                            .on_click(cx.listener(|app, _, w, cx| app.add_menu(w, cx))),
                    )
                    .child(
                        tool("remove", "minus", "Remove")
                            .when(!removable, |d| d.opacity(0.4))
                            .on_click(cx.listener(|app, _, _, cx| {
                                let gone = app.custom.selection.clone();
                                app.layout_edit(cx, |l| l.remove(&gone))
                            })),
                    )
                    .child(
                        row()
                            .id("icon")
                            .role(Role::Button)
                            .aria_label(tr("Icon and Color…"))
                            .h(px(22.))
                            .px(px(9.))
                            .rounded(px(6.))
                            .bg(t.button)
                            .hover(move |s| s.bg(t.pressed))
                            .when(!place, |d| d.opacity(0.4))
                            .child(tr("Icon and Color…"))
                            .on_click(cx.listener(|app, e: &ClickEvent, w, cx| {
                                app.custom.at = e.position();
                                let what = app.custom.selection.clone();
                                app.open_look(what, true, w, cx)
                            })),
                    ),
            )
            .child(
                settings::Form::new(90.)
                    .row(tr("Icon size:"), row().child(self.size_button(cx)))
                    .row(
                        tr("Most Used:"),
                        row().gap(px(8.)).child(self.used_button(cx)).child(
                            row()
                                .id("clear")
                                .role(Role::Button)
                                .aria_label(tr("Clear History"))
                                .h(px(22.))
                                .px(px(9.))
                                .rounded(px(6.))
                                .bg(t.button)
                                .hover(move |s| s.bg(t.pressed))
                                .child(tr("Clear History"))
                                .on_click(cx.listener(|app, _, _, cx| app.clear_history(cx))),
                        ),
                    ),
            )
            .child(
                row()
                    .child(button(tr("Reset to Default…"), "Ask to Reset", cx))
                    .child(div().flex_1())
                    .child(main_button(tr("Done"), "Dismiss", cx)),
            )
    }
    fn look_panel(&self, cx: &mut Cx) -> Div {
        let t = look();
        let path = self.custom.selection.path.clone().unwrap_or_default();
        let place = self.settings.layout.item(&path);
        let color = place.map_or(0, |p| p.color);
        let icon = place.map_or("", |p| p.symbol(&self.custom.disks));
        let ids = std::iter::once(0).chain(platform::tags::ORDER);
        let colors = row().gap(px(6.)).children(ids.map(|id| {
            let (label, tint) = if id == 0 {
                ("Accent Color", t.accent)
            } else {
                (platform::tags::NAMES[id], rgb(platform::tags::COLORS[id]))
            };
            let on = color == id;
            symbol(
                if on {
                    "checkmark.circle.fill"
                } else {
                    "circle.fill"
                },
                17.,
                tint,
            )
            .id(("color", id))
            .role(Role::RadioButton)
            .aria_label(tr(label))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .tooltip(tip(tr(label)))
            .on_click(cx.listener(move |app, _, _, cx| app.restyle(cx, |p| p.color = id)))
        }));
        let cells = SYMBOLS.chunks(COLUMNS).map(|names| {
            row().gap(px(4.)).children(names.iter().map(|&name| {
                let on = icon == name;
                row()
                    .id(name)
                    .role(Role::RadioButton)
                    .aria_label(name)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .w(px(28.))
                    .h(px(26.))
                    .justify_center()
                    .rounded(px(6.))
                    .when(on, |d| d.bg(t.pressed))
                    .hover(move |s| s.bg(t.hover))
                    .child(symbol(name, 13., t.ink))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.restyle(cx, |p| p.icon = name.to_owned())
                    }))
            }))
        });
        col()
            .p(px(14.))
            .gap(px(12.))
            .rounded(px(12.))
            .bg(t.panel)
            .text_color(t.ink)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .occlude()
            .child(colors)
            .child(col().gap(px(4.)).children(cells))
            .child(
                row()
                    .gap(px(8.))
                    .child(view::field(&self.input).flex_1().min_w_0())
                    .child(
                        row()
                            .id("original")
                            .role(Role::Button)
                            .aria_label(tr("Use Original"))
                            .h(px(22.))
                            .px(px(9.))
                            .rounded(px(6.))
                            .bg(t.button)
                            .hover(move |s| s.bg(t.pressed))
                            .child(tr("Use Original"))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.restyle(cx, |p| {
                                    p.icon.clear();
                                    p.color = 0
                                });
                                app.input.update(cx, |input, _| input.fill(String::new()))
                            })),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn names_like_the_folder_are_no_names() {
        let mut l = Layout::default();
        let path = home().join("Desktop");
        let what = Selection::place(FAVORITES, &path);
        l.call(&what, "Work".into());
        assert_eq!(l.item(&path).unwrap().label, "Work");
        l.call(&what, paths::shown(&path));
        assert_eq!(l.item(&path).unwrap().label, "");
        l.call(&Selection::header(FAVORITES), "Niños 👨‍👩‍👧".into());
        assert_eq!(l.section(FAVORITES).unwrap().title(), "Niños 👨‍👩‍👧");
        l.call(&Selection::header(FAVORITES), String::new());
        assert_eq!(l.section(FAVORITES).unwrap().title(), tr("Favorites"));
    }
    #[::core::prelude::v1::test]
    fn removing_a_section_leaves_disks_and_folders_alone() {
        let mut l = Layout::default();
        l.sections
            .push(Section::new(9, vec!["/a".into(), "/Volumes/Disk".into()]));
        l.remove(&Selection::header(9));
        assert!(l.item(Path::new("/a")).is_none());
        assert!(l.item(Path::new("/Volumes/Disk")).is_some());
        // The three that are always there only hide.
        l.remove(&Selection::header(FAVORITES));
        assert!(l.section(FAVORITES).is_some());
        l.remove(&Selection::place(LOCATIONS, &trash()));
        assert!(l.item(&trash()).unwrap().hidden);
    }
}
