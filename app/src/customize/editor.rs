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

fn editor_button(label: &'static str, icon: &'static str) -> Stateful<Div> {
    row()
        .id(label)
        .role(Role::Button)
        .aria_label(tr(label))
        .h(px(24.))
        .px(px(8.))
        .gap(px(5.))
        .rounded(theme::round(6.))
        .text_size(px(11.))
        .child(symbol(icon, 11., look().ink))
        .child(tr(label))
}

impl Layout {
    fn neighbor(&self, what: &Selection, down: bool) -> Option<(usize, usize)> {
        let (i, len) = if let Some(path) = &what.path {
            let items = &self.section(what.section)?.items;
            (items.iter().position(|p| p.path == *path)?, items.len())
        } else {
            (
                self.sections.iter().position(|s| s.id == what.section)?,
                self.sections.len(),
            )
        };
        let next = if down { i + 1 } else { i.checked_sub(1)? };
        (next < len).then_some((i, next))
    }
    fn shift(&mut self, what: &Selection, down: bool) {
        if let Some((i, next)) = self.neighbor(what, down) {
            if what.path.is_some() {
                self.section_mut(what.section).unwrap().items.swap(i, next)
            } else {
                self.sections.swap(i, next)
            }
        }
    }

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
        } else if custom_section(s.section)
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
}

impl Browser {
    pub(super) fn is_naming(&self, what: &Selection, in_editor: bool) -> bool {
        self.panel == "Sidebar Name"
            && self.custom.from_editor == in_editor
            && self.custom.naming.as_ref() == Some(what)
    }
    pub(super) fn name_place(&mut self, what: Selection, w: &mut Window, cx: &mut Cx) {
        self.custom.from_editor = self.editing_sidebar();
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
        if self.custom.from_editor && self.page.is_none() {
            "Edit Sidebar"
        } else {
            ""
        }
    }
    pub(super) fn new_section(&mut self, after: Option<u64>, w: &mut Window, cx: &mut Cx) {
        let l = &self.settings.layout;
        let id = (LOCATIONS + 1..PROJECTS)
            .find(|id| l.section(*id).is_none())
            .unwrap();
        self.layout_edit(cx, |l| {
            let at = l.sections.iter().position(|s| Some(s.id) == after);
            let at = at.map_or(l.sections.len(), |i| i + 1);
            l.sections.insert(at, Section::new(id, vec![]))
        });
        self.sidebar = true;
        let what = Selection::header(id);
        self.custom.selection = what.clone();
        self.reveal_edit();
        self.name_place(what, w, cx);
        self.custom.fresh = true
    }
    /// The folders that are selected, or the one on show.
    fn add_selected(&mut self, cx: &mut Cx) {
        let pane = self.pane();
        let mut paths: Vec<_> = pane
            .chosen()
            .filter(|r| r.is_folder())
            .map(|r| r.path.clone())
            .collect();
        if paths.is_empty() {
            paths.push(pane.base().into())
        }
        paths.retain(|path| !self.settings.layout.is_favorite(path));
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
            if k.modifiers.modified() {
                return false;
            }
            match key {
                "enter" => self.accept_name(true, w, cx),
                "escape" => self.accept_name(false, w, cx),
                _ => return false,
            }
            return true;
        }
        if self.page == Some("Sidebar") && self.panel.is_empty() && !k.modifiers.platform {
            return self.editor_key(key, w, cx);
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
    pub fn editing_sidebar(&self) -> bool {
        self.panel == "Edit Sidebar" || self.page == Some("Sidebar") && self.panel.is_empty()
    }
    // A drag may have changed the parent. Undo, removal or a disconnected
    // disk may have removed the selected row altogether.
    pub fn prepare_editor(&mut self) {
        if !self.editing_sidebar() {
            return;
        }
        let selected = &mut self.custom.selection;
        let layout = &self.settings.layout;
        if let Some(path) = &selected.path {
            if let Some(section) = layout
                .sections
                .iter()
                .find(|s| s.items.iter().any(|p| p.path == *path))
            {
                selected.section = section.id;
            } else {
                selected.path = None;
            }
        }
        if layout.section(selected.section).is_none() {
            *selected = Selection::default();
        }
    }
    pub(super) fn reveal_edit(&self) {
        if let Some(i) = self
            .editor_lines()
            .iter()
            .position(|s| *s == self.custom.selection)
        {
            self.custom.scroll.scroll_to_item(i);
        }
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
                self.reveal_edit();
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
                    tr("This removes sidebar customizations. Your folders stay where they are."),
                )
                .child(
                    row()
                        .justify_end()
                        .gap(px(8.))
                        .child(button(tr("Cancel"), "Dismiss", cx))
                        .child(risky(button(tr("Reset Sidebar"), "Reset Sidebar", cx))),
                )
                .into_any_element(),
            "Customize Toolbar" => self.toolbar_sheet(cx),
            _ => div().into_any_element(),
        }
    }
    fn editor_line(&self, what: Selection, cx: &mut Cx) -> AnyElement {
        let t = look();
        let side = &t.theme.side;
        let layout = &self.settings.layout;
        let active = self.custom.selection == what;
        let section = layout.section(what.section).unwrap();
        let place = what.path.as_ref().and_then(|p| layout.item(p));
        let missing = place.is_some_and(|p| self.custom.missing.contains(&p.path));
        let visible = !place.map_or(section.hidden, |p| p.hidden);
        let dim = !visible || missing || section.hidden;
        let title = what.title(layout, &self.custom.disks);
        let key = match &what.path {
            Some(p) => format!("line {}", p.display()),
            None => format!("line {}", what.section),
        };
        let naming = self.is_naming(&what, true);
        let toggle = what.clone();
        let step = f32::from(layout.size);
        let mut line = row()
            .id(SharedString::from(key))
            .role(Role::ListItem)
            .aria_label(title.clone())
            .aria_selected(active)
            .flex_shrink_0()
            .h(px(if place.is_some() {
                layout.row_height(side).max(22.)
            } else {
                30.
            }))
            .px(px(8.))
            .gap(px(7.))
            .relative()
            .rounded(sidebar_corner())
            .when(active, |d| d.child(sidebar_selection()))
            .text_color(if active { t.side_chosen } else { t.side_ink })
            .when(place.is_none(), |d| {
                d.font_weight(FontWeight::SEMIBOLD).text_size(px(12.))
            })
            .when(place.is_some(), |d| {
                d.pl(px(23.))
                    .font_weight(side.weight)
                    .text_size(px(side.size + step * 2.))
            })
            .child(
                symbol(
                    "line.3.horizontal",
                    9.,
                    if active { t.side_chosen } else { t.side_soft },
                )
                .w(px(11.)),
            )
            .children(place.map(|p| self.sidebar_icon(p, active).when(dim, |d| d.opacity(0.45))))
            .child(if naming {
                view::field(&self.input).h(px(20.)).flex_1().min_w_0()
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(dim, |d| d.opacity(0.55))
                    .child(title.clone())
            })
            .when(missing, |d| {
                d.child(symbol(
                    "exclamationmark.triangle",
                    11.,
                    if active { t.side_chosen } else { t.side_soft },
                ))
            })
            .child(
                settings::tick(visible)
                    .id("shown")
                    .role(Role::CheckBox)
                    .aria_label(locale::trf("Show “%@” in the sidebar", &[&title]))
                    .aria_toggled(if visible {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.leave_field(w, cx);
                        app.custom.selection = toggle.clone();
                        app.layout_edit(cx, |l| l.toggle(&toggle))
                    })),
            );
        if !naming {
            line = self
                .shortcut(line, what.clone(), cx)
                .when_some(what.path.as_deref(), |d, path| {
                    d.tooltip(tip(paths::short(path)))
                })
                .on_click(cx.listener(move |app, e: &ClickEvent, w, cx| {
                    app.leave_field(w, cx);
                    app.custom.selection = what.clone();
                    if e.click_count() == 2 {
                        app.name_place(what.clone(), w, cx)
                    }
                    cx.notify()
                }));
        }
        line.highlight(rgba(0), if active { rgba(0) } else { t.hover }, false)
            .into_any_element()
    }
    fn add_menu(&mut self, w: &Window, cx: &mut Cx) {
        let mut m = context::Choices::default();
        // Most Used takes no folders of its own.
        let into = match self.custom.selection.section {
            MOST_USED | PROJECTS => FAVORITES,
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
    /// How many folders Most Used shows.
    fn used_button(&self, cx: &mut Cx) -> theme::Highlight {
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
    fn style_button(&self, cx: &mut Cx) -> theme::Highlight {
        let choices = |app: &Browser| {
            use IconStyle::*;
            [
                ("Match theme", Theme),
                ("Outline", Outline),
                ("Filled", Filled),
                ("Tiles", Tile),
            ]
            .map(|(label, style)| {
                settings::choice(
                    tr(label),
                    app.settings.layout.style == style,
                    move |app, _, cx| app.layout_edit(cx, |l| l.style = style),
                )
            })
            .into()
        };
        settings::menu_button("icon-style", choices, self, cx)
    }
    fn sidebar_choices(&self, spacing: bool, cx: &mut Cx) -> Div {
        let t = look();
        let layout = &self.settings.layout;
        let (label, labels, current) = if spacing {
            (
                tr("Row spacing"),
                ["Compact", "Standard", "Comfortable"],
                layout.spacing,
            )
        } else {
            (tr("Icon size"), ["Small", "Medium", "Large"], layout.size)
        };
        let buttons = labels.into_iter().zip(-1..=1).map(|(name, value)| {
            let on = value == current;
            row()
                .id(name)
                .role(Role::RadioButton)
                .aria_label(tr(name))
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .flex_1()
                .justify_center()
                .h(px(24.))
                .rounded(theme::round(5.))
                .text_color(if on { t.ink } else { t.soft })
                .child(tr(name))
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.leave_field(w, cx);
                    app.layout_edit(cx, |l| {
                        if spacing {
                            l.spacing = value
                        } else {
                            l.size = value
                        }
                    });
                }))
                .highlight(rgba(0), if on { t.field } else { t.hover }, on)
        });
        col()
            .gap(px(5.))
            .flex_shrink_0()
            .child(div().child(label.clone()))
            .child(
                row()
                    .id(if spacing { "spacing" } else { "size" })
                    .role(Role::RadioGroup)
                    .aria_label(label)
                    .bg(t.button)
                    .rounded(theme::round(7.))
                    .p(px(2.))
                    .gap(px(2.))
                    .text_size(px(11.))
                    .children(buttons),
            )
    }
    /// The list is also the preview. The same controls work in Settings and
    /// over a browser window, even if its sidebar is hidden.
    pub fn sidebar_editor(&self, cx: &mut Cx) -> Div {
        let t = look();
        let l = &self.settings.layout;
        let selected = &self.custom.selection;
        let place = selected.path.as_ref().and_then(|p| l.item(p));
        let section = l.section(selected.section);
        let removable = place.is_some() || custom_section(selected.section);
        let list = col()
            .id("sidebar-editor")
            .role(Role::List)
            .aria_label(tr("Edit Sidebar"))
            .track_scroll(&self.custom.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .font_family(t.theme.family)
            .p(px(5.))
            .children(
                self.editor_lines()
                    .into_iter()
                    .map(|s| self.editor_line(s, cx)),
            );
        let tool = |id: &'static str, icon, label: &str, enabled: bool| {
            row()
                .id(id)
                .role(Role::Button)
                .aria_label(tr(label))
                .justify_center()
                .w(px(28.))
                .h(px(24.))
                .rounded(theme::round(6.))
                .when(!enabled, |d| {
                    d.opacity(0.35).aria_description(tr("Unavailable"))
                })
                .child(symbol(icon, 12., t.ink))
                .tooltip(tip(tr(label)))
        };
        let mut tools = row()
            .flex_shrink_0()
            .h(px(35.))
            .px(px(5.))
            .gap(px(2.))
            .border_t_1()
            .border_color(t.line)
            .bg(t.panel)
            .child(
                tool("add", "plus", "Add", true)
                    .on_click(cx.listener(|app, _, w, cx| {
                        app.leave_field(w, cx);
                        app.add_menu(w, cx)
                    }))
                    .highlight(rgba(0), t.hover, false),
            )
            .child(
                tool("remove", "minus", "Remove", removable)
                    .when(removable, |d| {
                        d.on_click(cx.listener(|app, _, w, cx| {
                            app.leave_field(w, cx);
                            let gone = app.custom.selection.clone();
                            app.layout_edit(cx, |l| l.remove(&gone))
                        }))
                    })
                    .highlight(rgba(0), if removable { t.hover } else { rgba(0) }, false),
            )
            .child(div().flex_1());
        for (down, icon, name) in [
            (false, "chevron.up", "Move Up"),
            (true, "chevron.down", "Move Down"),
        ] {
            let enabled = l.neighbor(selected, down).is_some();
            tools = tools.child(
                tool(name, icon, name, enabled)
                    .when(enabled, |d| {
                        d.on_click(cx.listener(move |app, _, w, cx| {
                            app.leave_field(w, cx);
                            let what = app.custom.selection.clone();
                            app.layout_edit(cx, |l| l.shift(&what, down));
                            app.reveal_edit()
                        }))
                    })
                    .highlight(rgba(0), if enabled { t.hover } else { rgba(0) }, false),
            );
        }
        let left = col()
            .flex_1()
            .min_w_0()
            .h_full()
            .border_1()
            .border_color(t.line)
            .rounded(theme::round(10.))
            .overflow_hidden()
            .bg(t.side_fill())
            .child(list)
            .child(tools);
        let detail = match &selected.path {
            Some(path) if self.custom.missing.contains(path) => tr("Not found"),
            Some(path) => paths::short(path),
            None if selected.section == PROJECTS => tr("Git projects and worktrees"),
            None if selected.section == MOST_USED => tr("Folders you open most often"),
            None => locale::count(section.map_or(0, |s| s.items.len())),
        };
        let title = selected.title(l, &self.custom.disks);
        let selection = col()
            .gap(px(4.))
            .flex_shrink_0()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(14.))
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(t.soft)
                    .truncate()
                    .child(detail),
            )
            .child(
                row()
                    .gap(px(6.))
                    .mt(px(4.))
                    .child(
                        editor_button("Rename", "pencil")
                            .on_click(cx.listener(|app, _, w, cx| {
                                app.leave_field(w, cx);
                                app.reveal_edit();
                                app.name_place(app.custom.selection.clone(), w, cx)
                            }))
                            .highlight(t.button, t.pressed, false),
                    )
                    .when(place.is_some(), |d| {
                        d.child(
                            editor_button("Icon and Color…", "paintpalette")
                                .on_click(cx.listener(|app, e: &ClickEvent, w, cx| {
                                    app.leave_field(w, cx);
                                    app.custom.at = e.position();
                                    app.open_look(app.custom.selection.clone(), true, w, cx)
                                }))
                                .highlight(t.button, t.pressed, false),
                        )
                    }),
            );
        let rule = || div().h(px(1.)).flex_shrink_0().bg(t.line);
        let right = col()
            .id("sidebar-controls")
            .w(px(248.))
            .h_full()
            .flex_shrink_0()
            .overflow_y_scroll()
            .gap(px(13.))
            .text_size(px(12.))
            .child(selection)
            .child(rule())
            .child(
                row()
                    .flex_shrink_0()
                    .justify_between()
                    .child(tr("Icon style"))
                    .child(self.style_button(cx)),
            )
            .child(self.sidebar_choices(false, cx))
            .child(self.sidebar_choices(true, cx))
            .child(rule())
            .child(
                row()
                    .flex_shrink_0()
                    .justify_between()
                    .child(tr("Most Used"))
                    .child(self.used_button(cx)),
            )
            .child(
                row().flex_shrink_0().child(
                    editor_button("Clear History", "clock.arrow.circlepath")
                        .on_click(cx.listener(|app, _, w, cx| {
                            app.leave_field(w, cx);
                            app.clear_history(cx)
                        }))
                        .highlight(t.button, t.pressed, false),
                ),
            );
        let mut footer = row()
            .gap(px(4.))
            .flex_shrink_0()
            .child(button(tr("Reset to Default…"), "Ask to Reset", cx))
            .child(div().flex_1());
        for (redo, icon, name) in [
            (false, "arrow.uturn.backward", "Undo"),
            (true, "arrow.uturn.forward", "Redo"),
        ] {
            let enabled = cx.global::<jobs::Jobs>().layout_edit("Edit Sidebar", redo);
            footer = footer.child(
                tool(name, icon, name, enabled)
                    .when(enabled, |d| {
                        d.on_click(cx.listener(move |app, _, w, cx| {
                            app.leave_field(w, cx);
                            if cx.global::<jobs::Jobs>().layout_edit("Edit Sidebar", redo) {
                                app.undo(redo, cx)
                            }
                        }))
                    })
                    .highlight(rgba(0), if enabled { t.hover } else { rgba(0) }, false),
            );
        }
        col()
            .h(px(414.))
            .when(self.page.is_none(), |d| d.flex_shrink(1.).min_h(px(120.)))
            .when(self.page.is_some(), |d| d.min_h_0())
            .gap(px(12.))
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .gap(px(20.))
                    .child(left)
                    .child(right),
            )
            .child(footer.when(self.page.is_none(), |d| {
                d.child(main_button(tr("Done"), "Dismiss", cx).ml(px(10.)))
            }))
    }
    pub fn editor_sheet(&self, cx: &mut Cx) -> Div {
        sheet(642.)
            .child(heading(tr("Edit Sidebar")).flex_shrink_0())
            .child(self.sidebar_editor(cx))
    }
    fn look_panel(&self, cx: &mut Cx) -> Div {
        let t = look();
        let pressed = t.pressed;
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
                    .rounded(theme::round(6.))
                    .child(symbol(name, 13., t.ink))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.restyle(cx, |p| p.icon = name.to_owned())
                    }))
                    .highlight(rgba(0), if on { t.pressed } else { t.hover }, on)
            }))
        });
        col()
            .p(px(14.))
            .gap(px(12.))
            .rounded(theme::round(12.))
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
                            .flex_shrink_0()
                            .h(px(22.))
                            .px(px(9.))
                            .rounded(theme::round(6.))
                            .bg(t.button)
                            .hover(move |s| s.bg(pressed))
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
    fn moving_by_one_keeps_visibility_and_respects_section_boundaries() {
        let mut l = Layout::default();
        let app = Selection::place(FAVORITES, Path::new("/Applications"));
        l.toggle(&app);
        let before = l.clone();
        l.shift(&app, false);
        assert!(l == before);
        l.shift(&app, true);
        assert!(l.sections[0].items[1].hidden);
        l.shift(&app, false);
        assert!(l == before);
        let projects = Selection::header(PROJECTS);
        l.shift(&projects, true);
        assert!(l == before);
        l.shift(&projects, false);
        assert_eq!(l.sections[2].id, PROJECTS);
        l.remove(&projects);
        assert!(l.section(PROJECTS).is_some());
    }
    #[::core::prelude::v1::test]
    fn sidebar_appearance_round_trips_and_resets_without_losing_history() {
        let mut l: Layout = serde_json::from_str(r#"{"size":-1}"#).unwrap();
        assert!(l.style == IconStyle::Theme && l.spacing == 0);
        l.visit(Path::new("/projects"));
        l.style = IconStyle::Tile;
        l.spacing = 1;
        let mut restored: Layout =
            serde_json::from_slice(&serde_json::to_vec(&l).unwrap()).unwrap();
        assert!(restored == l);
        restored.reset_sidebar(&[]);
        assert!(restored.style == IconStyle::Theme && restored.spacing == 0);
        assert_eq!(restored.visits[Path::new("/projects")].count, 1);
        let redo = Kept::new(l.clone(), &restored).restore(&mut restored);
        assert!(restored == l);
        redo.restore(&mut restored);
        assert!(restored.style == IconStyle::Theme);
        let mut newer: Layout =
            serde_json::from_str(r#"{"style":"unknown","spacing":42}"#).unwrap();
        newer.normalize();
        assert!(newer.style == IconStyle::Theme && newer.spacing == 1);
    }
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
