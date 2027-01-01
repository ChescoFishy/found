//! What of Found stands in the menu bar of macOS, as it is in the settings:
//! whether it does, and the folders someone put there, in their order.
use super::*;
use context::Choices;
use locale::trf;
use serde::{Deserialize, Serialize};

/// A folder or a project that is at hand in the menu bar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pin {
    pub path: PathBuf,
    /// It has an icon to itself too, beside the one of Found.
    pub own: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MenuBar {
    pub folders: bool,
    pub shelf: bool,
    pub pins: Vec<Pin>,
}
impl MenuBar {
    /// Whether Found has an icon there at all.
    pub fn is_on(&self) -> bool {
        self.folders || self.shelf
    }
    pub fn has(&self, path: &Path) -> bool {
        self.pins.iter().any(|p| p.path == path)
    }
    /// Whether this folder, or one inside of it, is there.
    pub fn is_within(&self, root: &Path) -> bool {
        self.pins.iter().any(|p| p.path.starts_with(root))
    }
    /// At the end, each only once. Whoever puts a folder there wants to see it.
    pub fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            if path.is_absolute() && !self.has(&path) {
                self.pins.push(Pin { path, own: false });
                self.folders = true
            }
        }
    }
    pub fn remove(&mut self, path: &Path) {
        self.pins.retain(|p| p.path != path)
    }
    /// In front of another one, or last.
    pub fn place(&mut self, path: &Path, before: Option<&Path>) {
        if before == Some(path) {
            return;
        }
        let Some(from) = self.pins.iter().position(|p| p.path == path) else {
            return;
        };
        let pin = self.pins.remove(from);
        let at = self
            .pins
            .iter()
            .position(|p| Some(p.path.as_path()) == before);
        self.pins.insert(at.unwrap_or(self.pins.len()), pin)
    }
    pub fn toggle_own(&mut self, path: &Path) {
        if let Some(pin) = self.pins.iter_mut().find(|p| p.path == path) {
            pin.own ^= true
        }
    }
    /// The folders with an icon to themselves.
    pub fn owners(&self) -> impl Iterator<Item = &Path> {
        let own = self.pins.iter().filter(|p| self.folders && p.own);
        own.map(|p| p.path.as_path())
    }
    /// Put right what someone's own editing left.
    pub fn normalize(&mut self) {
        let mut seen: Vec<PathBuf> = vec![];
        self.pins.retain(|p| {
            let new = p.path.is_absolute() && !seen.contains(&p.path);
            if new {
                seen.push(p.path.clone())
            }
            new
        })
    }
    /// Folders were moved or renamed. Each keeps its place in the list.
    pub fn moved(&mut self, moves: &load::Moves) {
        for pin in &mut self.pins {
            if let Some(to) = moves.place(&pin.path) {
                pin.path = to
            }
        }
        self.normalize()
    }
}
impl Browser {
    pub(super) fn change_pins(&mut self, cx: &mut Cx, change: impl FnOnce(&mut MenuBar)) {
        self.set(cx, |s| change(&mut s.menu_bar))
    }
    /// What the menus of folders say about the menu bar.
    pub fn menu_bar_line(&self, m: &mut Choices, path: &Path) {
        if archive::covers(path) {
            return;
        }
        let path = path.to_owned();
        let on = self.settings.menu_bar.folders && self.settings.menu_bar.has(&path);
        if on {
            m.add(tr("Remove from Menu Bar"), move |app, _, cx| {
                app.change_pins(cx, |bar| bar.remove(&path));
                if app.page.is_none() {
                    app.announce(tr("Removed from the menu bar"), "menubar.rectangle", cx)
                }
            });
        } else {
            m.add(tr("Add to Menu Bar"), move |app, _, cx| {
                app.change_pins(cx, |bar| {
                    // One that is in the list of a switched off menu bar.
                    bar.folders = true;
                    bar.add([path])
                });
                app.announce(tr("Added to the menu bar"), "menubar.rectangle", cx)
            });
        }
    }
    /// The rest that can be done to one that is there.
    pub(super) fn pin_lines(&self, m: &mut Choices, path: &Path) {
        let bar = &self.settings.menu_bar;
        let Some(i) = bar.pins.iter().position(|p| p.path == path) else {
            return;
        };
        let around: Vec<_> = bar.pins.iter().map(|p| p.path.clone()).collect();
        let to = path.to_owned();
        customize::moves(m, i, &around, move |app, before, cx| {
            app.change_pins(cx, |bar| bar.place(&to, before.as_deref()))
        });
        let (own, to) = (bar.pins[i].own, path.to_owned());
        m.line(
            tr("Own Icon in Menu Bar"),
            true,
            Some(own),
            None,
            move |app, _, cx| app.change_pins(cx, |bar| bar.toggle_own(&to)),
        );
    }
    /// The part of Settings about all of this.
    pub fn menu_bar_form(&self, form: settings::Form, cx: &mut Cx) -> settings::Form {
        let bar = &self.settings.menu_bar;
        let t = theme::look();
        let mut form = form
            .section(tr("Menu Bar"))
            .toggle(
                "menu-bar-folders",
                tr("Show folders and projects in the menu bar"),
                bar.folders,
                cx,
                |app, _, cx| app.change_pins(cx, |bar| bar.folders ^= true),
            )
            .toggle(
                "menu-bar-shelf",
                tr("Show the Shelf in the menu bar"),
                bar.shelf,
                cx,
                |app, _, cx| app.change_pins(cx, |bar| bar.shelf ^= true),
            )
            .note(tr("Found’s icon stays there without a window open. Drop files on it to put them on the Shelf."));
        if !bar.folders {
            return form;
        }
        let n = bar.pins.len();
        for i in 0..n {
            form = form.item(self.pin_row(i, n, &self.settings.menu_bar.pins[i], cx))
        }
        let words = match n {
            0 => tr("No folders yet"),
            _ => tr("Right-click a folder or a project to add it too"),
        };
        form.item(
            view::row()
                .min_h(px(36.))
                .px(px(12.))
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(if n == 0 { 13. } else { 11. }))
                        .text_color(t.soft)
                        .child(words),
                )
                .child(view::button(tr("Add Folder…"), "Add to Menu Bar", cx).h(px(21.))),
        )
    }
    fn pin_row(&self, i: usize, n: usize, pin: &Pin, cx: &mut Cx) -> Stateful<Div> {
        let t = theme::look();
        let missing = self.custom.is_missing(&pin.path);
        let title = self.pin_title(&pin.path);
        let tool = |id: &'static str, icon: &'static str, label: String, on: bool| {
            view::row()
                .id((id, i))
                .role(Role::Button)
                .aria_label(format!("{label}: {title}"))
                .flex_shrink_0()
                .justify_center()
                .size(px(22.))
                .rounded(theme::round(5.))
                .child(view::symbol(
                    icon,
                    11.,
                    if on { t.accent_text } else { t.soft },
                ))
                .tooltip(view::tip(label))
        };
        let shift = |by: isize| {
            let path = pin.path.clone();
            move |app: &mut Browser, cx: &mut Cx| {
                let pins = &app.settings.menu_bar.pins;
                let Some(pos) = pins.iter().position(|p| p.path == path) else {
                    return;
                };
                // Down is in front of the one after the next.
                let to = pos as isize + if by > 0 { 2 } else { -1 };
                let before = usize::try_from(to).ok().and_then(|i| pins.get(i));
                let before = before.map(|p| p.path.clone());
                app.change_pins(cx, |bar| bar.place(&path, before.as_deref()))
            }
        };
        let (up, down) = (shift(-1), shift(1));
        let (own, gone) = (pin.path.clone(), pin.path.clone());
        let still = |d: Stateful<Div>| d.opacity(0.3).aria_description(tr("Unavailable"));
        view::row()
            .id(("menu-bar-pin", i))
            .role(Role::ListItem)
            .aria_label(title.clone())
            .min_h(px(36.))
            .pl(px(12.))
            .pr(px(8.))
            .gap(px(8.))
            .child(view::symbol_in(
                18.,
                self.pin_symbol(&pin.path),
                14.,
                t.soft,
            ))
            .child(
                view::row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(px(200.))
                            .truncate()
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(t.soft)
                            .child(if missing {
                                tr("Not available now")
                            } else {
                                paths::short(&pin.path)
                            }),
                    ),
            )
            .child(
                tool(
                    "pin-own",
                    "menubar.arrow.up.rectangle",
                    tr("Own Icon in Menu Bar"),
                    pin.own,
                )
                .aria_selected(pin.own)
                .on_click(
                    cx.listener(move |app, _, _, cx| {
                        app.change_pins(cx, |bar| bar.toggle_own(&own))
                    }),
                )
                .highlight(rgba(0), t.pressed, pin.own),
            )
            .child(
                tool("pin-up", "chevron.up", tr("Move Up"), false)
                    .when(i == 0, still)
                    .when(i > 0, |d| {
                        d.on_click(cx.listener(move |app, _, _, cx| up(app, cx)))
                    })
                    .highlight(rgba(0), if i > 0 { t.pressed } else { rgba(0) }, false),
            )
            .child(
                tool("pin-down", "chevron.down", tr("Move Down"), false)
                    .when(i + 1 == n, still)
                    .when(i + 1 < n, |d| {
                        d.on_click(cx.listener(move |app, _, _, cx| down(app, cx)))
                    })
                    .highlight(rgba(0), if i + 1 < n { t.pressed } else { rgba(0) }, false),
            )
            .child(
                tool("pin-remove", "xmark", tr("Remove from Menu Bar"), false)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.change_pins(cx, |bar| bar.remove(&gone))
                    }))
                    .highlight(rgba(0), t.pressed, false),
            )
    }
    /// The button below that list.
    pub fn add_pins(&mut self, w: &Window, cx: &mut Cx) {
        self.choose_folders(true, w, cx, |app, paths, cx| {
            app.change_pins(cx, |bar| bar.add(paths))
        })
    }
    /// What a folder is called there: a project as in the list of projects, and
    /// a place of the sidebar as someone named it.
    pub(super) fn pin_title(&self, path: &Path) -> String {
        if let Some((title, _)) = self.projects.index.named(path) {
            return title;
        }
        let place = self.settings.layout.name_of(path);
        place.unwrap_or_else(|| paths::shown(path))
    }
    pub(super) fn pin_symbol(&self, path: &Path) -> &'static str {
        if self.projects.index.checkout(path).is_some() {
            return projects::BRANCH;
        }
        customize::place_symbol(path)
    }
}
pub(super) fn count_label(n: usize) -> String {
    match n {
        0 => tr("Shelf"),
        n => trf("Shelf (%d)", &[&n]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bar(paths: &[&str]) -> MenuBar {
        let mut bar = MenuBar::default();
        bar.add(paths.iter().map(PathBuf::from));
        bar
    }
    fn names(bar: &MenuBar) -> Vec<&str> {
        bar.pins.iter().map(|p| p.path.to_str().unwrap()).collect()
    }
    #[::core::prelude::v1::test]
    fn settings_from_before_the_menu_bar_still_load() {
        let s: Settings = serde_json::from_str(r#"{"theme":0,"split":0.4}"#).unwrap();
        assert_eq!(s.menu_bar, MenuBar::default());
        assert!(!s.menu_bar.is_on(), "nobody asked for an icon");
        assert!(!Settings::default().menu_bar.is_on());
        // Neither does a part that a later version has to add.
        let s: Settings =
            serde_json::from_str(r#"{"menu_bar":{"folders":true,"pins":[{"path":"/a"}],"new":1}}"#)
                .unwrap();
        assert!(s.menu_bar.folders && !s.menu_bar.shelf);
        assert_eq!(
            s.menu_bar.pins,
            [Pin {
                path: "/a".into(),
                own: false
            }]
        );
        let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(again.menu_bar, s.menu_bar);
    }
    #[::core::prelude::v1::test]
    fn each_folder_is_there_once_in_the_order_it_came() {
        let mut b = bar(&["/b", "/a", "/b", "relative", "/c"]);
        assert_eq!(names(&b), ["/b", "/a", "/c"]);
        assert!(b.folders, "adding one shows it");
        b.pins.push(Pin {
            path: "/a".into(),
            own: true,
        });
        b.pins.push(Pin {
            path: "x".into(),
            own: true,
        });
        b.normalize();
        assert_eq!(names(&b), ["/b", "/a", "/c"]);
        assert!(!b.pins[1].own, "the first one counts");
        b.remove(Path::new("/a"));
        b.remove(Path::new("/nowhere"));
        assert_eq!(names(&b), ["/b", "/c"]);
        assert!(b.has(Path::new("/c")) && !b.has(Path::new("/a")));
    }
    #[::core::prelude::v1::test]
    fn pins_change_places() {
        let mut b = bar(&["/a", "/b", "/c"]);
        b.place(Path::new("/c"), Some(Path::new("/a")));
        assert_eq!(names(&b), ["/c", "/a", "/b"]);
        b.place(Path::new("/c"), None);
        assert_eq!(names(&b), ["/a", "/b", "/c"]);
        // Where it is already, before one that is gone, and one that isn't there.
        b.place(Path::new("/b"), Some(Path::new("/b")));
        assert_eq!(names(&b), ["/a", "/b", "/c"]);
        b.place(Path::new("/a"), Some(Path::new("/gone")));
        assert_eq!(names(&b), ["/b", "/c", "/a"]);
        b.place(Path::new("/gone"), None);
        assert_eq!(names(&b), ["/b", "/c", "/a"]);
    }
    #[::core::prelude::v1::test]
    fn a_folder_with_a_pin_is_known() {
        let mut bar = MenuBar::default();
        bar.add([PathBuf::from("/a/tree/src")]);
        assert!(bar.is_within(Path::new("/a/tree")) && bar.is_within(Path::new("/a/tree/src")));
        assert!(!bar.is_within(Path::new("/a/tree/src/ui")) && !bar.is_within(Path::new("/a/tre")));
    }
    #[::core::prelude::v1::test]
    fn pins_go_with_their_folders() {
        let mut b = bar(&["/w/one", "/w/two/in", "/x"]);
        b.toggle_own(Path::new("/w/two/in"));
        let moved = vec![
            (PathBuf::from("/w/two"), PathBuf::from("/w/2")),
            (PathBuf::from("/w/one"), PathBuf::from("/x")),
        ];
        b.moved(&load::Moves::new(&moved, vec!["/gone".into()]));
        // Two that are the same folder now are one.
        assert_eq!(names(&b), ["/x", "/w/2/in"]);
        assert!(b.pins[1].own);
    }
    #[::core::prelude::v1::test]
    fn a_deleted_folder_keeps_its_place() {
        let mut b = bar(&["/w/one", "/x"]);
        b.moved(&load::Moves::new(&vec![], vec!["/w/one".into()]));
        // It can come back, from the Trash or with its disk.
        assert_eq!(names(&b), ["/w/one", "/x"]);
    }
    #[::core::prelude::v1::test]
    fn icons_of_their_own_need_the_folders_on() {
        let mut b = bar(&["/a", "/b"]);
        b.toggle_own(Path::new("/b"));
        assert_eq!(b.owners().collect::<Vec<_>>(), [Path::new("/b")]);
        b.folders = false;
        assert_eq!(b.owners().count(), 0);
        b.shelf = true;
        assert!(b.is_on());
    }
}
