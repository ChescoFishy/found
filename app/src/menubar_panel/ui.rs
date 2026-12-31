//! How the panel looks, and what the mouse does in it.
use super::tree::{Note, Row};
use super::*;
use context::Choices;
use files::even_digits;
use locale::trf;
use settings::ShelfAction;
use theme::look;
use view::{col, row, symbol, symbol_in, tip};

const HEAD: f32 = 46.;
const FOOT: f32 = 42.;
/// Two files with the same name take this much to compare.
const QUESTION: f32 = 460.;
/// Around the rows, above and below.
const PAD: f32 = 6.;
const INDENT: f32 = 14.;

type Act = Box<dyn Fn(&mut Browser, &mut Window, &mut Cx)>;
impl Browser {
    pub(super) fn bar_row_height(&self) -> f32 {
        theme::row_height_at(self.settings.density, 1.).max(26.)
    }
    /// The panel only grows while it is open: what jumps under the pointer is
    /// worse than some empty room.
    pub(crate) fn bar_fit(&mut self, cx: &mut Cx) {
        let rows = match self.bar.part {
            Part::Folders => self.bar.tree.rows.len(),
            Part::Shelf => self.shelf,
        };
        let asks = !self.panel.is_empty();
        if std::mem::replace(&mut self.bar.asked, asks) && !asks {
            // It was only this high for the question.
            self.bar.height = 0.
        }
        // Until it is read nobody knows how much there will be.
        let last = self.bar.tree.rows.last();
        if self.bar.part == Part::Folders
            && matches!(
                last,
                Some(Row::Note {
                    what: Note::Loading,
                    depth: 0,
                    ..
                })
            )
            && self.bar.height > 0.
            && !asks
        {
            return;
        }
        let list = rows as f32 * self.bar_row_height() + 2. * PAD;
        let foot = if self.bar_has_foot(cx) { FOOT } else { 0. };
        let least = if asks { QUESTION } else { 0. };
        let wanted = (HEAD + list + foot)
            .max(least)
            .clamp(LOWEST, self.bar.highest.max(LOWEST));
        if wanted <= self.bar.height {
            return;
        }
        self.bar.height = wanted.ceil();
        let height = f64::from(self.bar.height);
        let Some(window) = cx
            .windows()
            .into_iter()
            .find(|w| w.window_id() == self.window_id)
        else {
            return;
        };
        // gpui hears of the new size at once, so it must hold nothing then.
        cx.spawn(async move |_, cx| {
            let panel = window.update(cx, |_, w, _| native::Panel::of(w));
            if let Ok(Some(panel)) = panel {
                panel.fit(height)
            }
        })
        .detach()
    }
    fn bar_shows_shelf(&self) -> bool {
        self.settings.menu_bar.shelf
    }
    /// The files of the shelf can go to the folder on show.
    fn bar_place(&self) -> Option<&Path> {
        let at = self.bar.tree.at.as_deref();
        at.filter(|_| self.bar.part == Part::Folders && self.bar_shows_shelf() && self.shelf > 0)
    }
    fn bar_has_foot(&self, cx: &App) -> bool {
        self.bar_place().is_some()
            || (self.bar.part == Part::Shelf && self.shelf > 0)
            || self.message.is_some()
            || cx
                .global::<jobs::Jobs>()
                .of_window(self.window_id)
                .is_some()
    }

    pub fn bar_panel(&mut self, w: &mut Window, cx: &mut Cx) -> AnyElement {
        let t = look();
        if self.bar.asked == self.panel.is_empty() {
            self.bar_fit(cx)
        }
        let dropping = cx.has_active_drag() && self.bar_shows_shelf();
        let head = self.bar_head(cx);
        let body = match self.bar.part {
            Part::Folders => self.bar_folders(cx),
            Part::Shelf => self.bar_shelf(cx),
        };
        let foot = self.bar_foot(dropping, cx);
        let all = col()
            .id("menu-bar-panel")
            .role(Role::Group)
            .aria_label(tr(PAGE))
            .size_full()
            .child(head)
            .child(div().h(px(1.)).flex_shrink_0().mx(px(12.)).bg(t.line))
            .child(
                div()
                    .id("menu-bar-list")
                    .role(Role::List)
                    .aria_label(tr(match self.bar.part {
                        Part::Folders => "Folders",
                        Part::Shelf => "Shelf",
                    }))
                    .flex_1()
                    .min_h_0()
                    .child(body),
            )
            .children(foot);
        // There a drop can only mean the shelf.
        let all = if self.bar.part == Part::Shelf {
            session::shelf_target(all, cx)
        } else {
            all
        };
        // macOS rounds the corners of the window; pictures have to do it here.
        let picture = cfg!(feature = "snapshots");
        div()
            .relative()
            .size_full()
            .bg(t.panel)
            .overflow_hidden()
            .when(picture, |d| {
                d.h(px(self.bar.height))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(t.line)
            })
            .child(all)
            .children(self.floating(w, cx))
            .into_any_element()
    }
    /// A button with a symbol, for the top of the panel.
    fn bar_tool(
        &self,
        id: &'static str,
        icon: &'static str,
        label: String,
        act: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
        cx: &mut Cx,
    ) -> theme::Highlight {
        let t = look();
        row()
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .justify_center()
            .flex_shrink_0()
            .size(px(26.))
            .rounded(theme::round(6.))
            .child(symbol(icon, 14., t.soft))
            .tooltip(tip(label))
            .on_click(cx.listener(move |app, _, w, cx| act(app, w, cx)))
            .highlight(rgba(0), t.pressed, false)
    }
    fn bar_head(&mut self, cx: &mut Cx) -> Div {
        let t = look();
        let line = row()
            .h(px(HEAD - 1.))
            .flex_shrink_0()
            .px(px(10.))
            .gap(px(4.));
        let inside = self
            .bar
            .tree
            .at
            .clone()
            .filter(|_| self.bar.part == Part::Folders);
        if let Some(dir) = inside {
            let title = self.pin_title(&dir);
            let branch = self
                .projects
                .index
                .checkout(&dir)
                .map(|(tree, _)| (tree.branch.clone(), tree.changes.len()));
            let back = self.bar.tree.can_go_back();
            let icon = self.bar_picture(&dir, 18., cx);
            let open = dir.clone();
            let menu = dir.clone();
            return line
                .when(back, |d| {
                    d.child(self.bar_tool(
                        "menu-bar-back",
                        "chevron.left",
                        tr("Back"),
                        |app, _, cx| app.bar_back(cx),
                        cx,
                    ))
                })
                .child(
                    row()
                        .id("menu-bar-folder")
                        .role(Role::Heading)
                        .aria_label(title.clone())
                        .flex_1()
                        .min_w_0()
                        .gap(px(7.))
                        .pl(px(if back { 2. } else { 4. }))
                        .child(icon)
                        .child(
                            div()
                                .flex_shrink_0()
                                .max_w(px(190.))
                                .truncate()
                                .font_family(t.theme.family)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.))
                                .child(title),
                        )
                        .children(branch.map(|(branch, n)| branch_part(branch, n, t.soft).flex_1()))
                        .tooltip(tip(paths::short(&dir)))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |app, _, w, cx| {
                                app.bar_menu(menu.clone(), true, w, cx)
                            }),
                        ),
                )
                .child(self.bar_tool(
                    "menu-bar-open",
                    "macwindow",
                    tr("Open in Found"),
                    move |_, _, cx| show_in_found(open.clone(), None, cx),
                    cx,
                ));
        }
        let bar = &self.settings.menu_bar;
        let parts: Vec<_> = [
            (Part::Folders, tr("Folders"), bar.folders),
            (Part::Shelf, pins::count_label(self.shelf), bar.shelf),
        ]
        .into_iter()
        .filter(|(.., on)| *on)
        .collect();
        let several = parts.len() > 1;
        let tabs = parts.into_iter().map(|(part, title, _)| {
            let on = self.bar.part == part;
            if !several {
                return div()
                    .pl(px(6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title)
                    .into_any_element();
            }
            let tab = row()
                .id(match part {
                    Part::Folders => "menu-bar-tab-folders",
                    Part::Shelf => "menu-bar-tab-shelf",
                })
                .role(Role::Tab)
                .aria_label(title.clone())
                .aria_selected(on)
                .justify_center()
                .h(px(24.))
                .px(px(12.))
                .rounded(theme::pill())
                .text_size(px(12.))
                .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                .text_color(if on { t.ink } else { t.soft })
                .child(title)
                .on_click(cx.listener(move |app, _, _, cx| app.bar_show(part, cx)));
            // A drop on the name of the shelf goes there from anywhere.
            let tab = if part == Part::Shelf {
                session::shelf_target(tab, cx)
            } else {
                tab
            };
            tab.highlight(
                if on { t.pressed } else { rgba(0) },
                if on { t.pressed } else { t.hover },
                on,
            )
            .into_any_element()
        });
        let tabs: Vec<_> = tabs.collect();
        line.child(
            row()
                .id("menu-bar-parts")
                .when(several, |d| d.role(Role::TabList))
                .gap(px(2.))
                .children(tabs),
        )
        .child(div().flex_1())
        .child(self.bar_tool(
            "menu-bar-settings",
            "gearshape",
            tr("Settings…"),
            |_, _, cx| {
                close(cx);
                cx.defer(|cx| settings("General", cx))
            },
            cx,
        ))
        .child(self.bar_tool(
            "menu-bar-found",
            "macwindow",
            tr("Open Found"),
            |_, _, cx| {
                close(cx);
                cx.defer(|cx| open_found(None, cx))
            },
            cx,
        ))
    }
    fn bar_folders(&mut self, cx: &mut Cx) -> AnyElement {
        let t = look();
        let n = self.bar.tree.rows.len();
        if n == 0 {
            return self.bar_nothing(
                "menubar.rectangle",
                tr("Your folders and projects, always at hand"),
                tr("Right-click a folder or a project in Found and choose Add to Menu Bar."),
                Some((
                    tr("Add Folder…"),
                    Box::new(|_, _, cx| {
                        close(cx);
                        cx.defer(add_folders)
                    }),
                )),
                cx,
            );
        }
        let height = self.bar_row_height();
        let list = uniform_list(
            "menu-bar-rows",
            n,
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let rows = range.map(|i| app.bar_row(i, height, cx).into_any_element());
                rows.collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.bar.scroll)
        .py(px(PAD))
        .size_full();
        let scroll = self.bar.scroll.clone();
        let from = if self.bar.tree.inward {
            t.theme.travel
        } else {
            -t.theme.travel
        };
        let list = self.scrolled("menu-bar-bar", list, &scroll, cx);
        if self.bar.tree.arrival == 0 {
            return list.into_any_element();
        }
        theme::arrive(
            list,
            ("menu-bar-arrival", self.bar.tree.arrival),
            point(from, 0.),
            t.theme.standard,
        )
    }
    /// The icon of a folder, or of the project that it is.
    fn bar_picture(&mut self, dir: &Path, side: f32, cx: &mut Cx) -> Div {
        let icon = self
            .projects
            .index
            .checkout(dir)
            .and_then(|(_, icon)| icon.map(Path::to_owned));
        if let Some(icon) = icon
            && let Some(icon) = self.image_at(&icon, side, cx)
        {
            return icon;
        }
        if self.custom.is_missing(dir) {
            return self.plain_folder(side, cx);
        }
        self.picture_at(dir, side, cx)
    }
    fn bar_row(&mut self, i: usize, height: f32, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        // The list can still ask for one that was there when it was made.
        let Some(line) = self.bar.tree.rows.get(i).cloned() else {
            return div().id(i).h(px(height));
        };
        let depth = line.depth() as f32;
        let indent = (depth * INDENT).min(WIDTH - 210.);
        let base = row().id(i).w_full().h(px(height)).px(px(PAD));
        let path = match (&line, line.path()) {
            (_, Some(path)) => path.to_owned(),
            (Row::Note { what, dir, .. }, _) => {
                return self.bar_note(base, *what, dir.clone(), indent, cx);
            }
            _ => return base,
        };
        let on = self.bar.tree.cursor == Some(i);
        let ink = if on { t.chosen } else { t.ink };
        let soft = if on { t.chosen_soft } else { t.soft };
        let folder = line.is_folder();
        let open = folder && self.bar.tree.is_open(&line);
        let pin = matches!(line, Row::Pin(_));
        let missing = pin && self.custom.is_missing(&path);
        let (title, icon) = match &line {
            Row::Item { list, index, .. } => {
                let e = &list[*index];
                let icon = self.picture(e, 16., cx);
                let title = if self.settings.hide_extensions && !e.is_dir {
                    found_core::name::split_extension(&entry_name(e))
                        .0
                        .to_owned()
                } else {
                    entry_name(e).into_owned()
                };
                (title, icon)
            }
            _ => (self.pin_title(&path), self.bar_picture(&path, 16., cx)),
        };
        // A project says how it is; a file in one, what happened to it.
        let detail = if missing {
            let words = div().flex_shrink_0().text_color(soft).text_size(px(11.));
            Some(words.child(tr("Not available now")).into_any_element())
        } else if folder && let Some((tree, _)) = self.projects.index.checkout(&path) {
            let part = branch_part(tree.branch.clone(), tree.changes.len(), soft);
            Some(part.flex_shrink_0().max_w(px(150.)).into_any_element())
        } else {
            let mark = line.entry().and_then(|e| {
                let (_, mark) = self.projects.index.row_decoration(e, e.path.parent()?);
                mark.map(str::to_owned)
            });
            mark.map(|mark| {
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if on { ink } else { t.accent_text })
                    .child(mark)
                    .into_any_element()
            })
        };
        let faint = missing || line.entry().is_some_and(|e| e.is_hidden);
        let is_dir = pin || line.entry().is_some_and(|e| e.is_dir);
        let menu = path.clone();
        let chevron = if folder && !missing {
            symbol_in(
                14.,
                if open {
                    "chevron.down"
                } else {
                    "chevron.right"
                },
                9.,
                soft,
            )
            .id("disclose")
            .h_full()
            .role(Role::Button)
            .aria_label(tr(if open { "Collapse" } else { "Expand" }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.bar_turn(i, cx)
                }),
            )
            .into_any_element()
        } else {
            div().w(px(14.)).flex_shrink_0().into_any_element()
        };
        let cell = row()
            .id("cell")
            .role(Role::ListItem)
            .aria_label(title.clone())
            .aria_selected(on)
            .when(folder, |d| d.aria_expanded(open))
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(px(4. + indent))
            .pr(px(8.))
            .gap(px(6.))
            .rounded(theme::round(6.))
            .text_color(ink)
            .child(chevron)
            .child(icon.when(faint, |d| d.opacity(0.45)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_middle()
                    .font_family(t.theme.family)
                    .font_weight(if pin {
                        FontWeight::MEDIUM
                    } else {
                        t.weight(folder)
                    })
                    .text_size(px(13.))
                    .when(faint, |d| d.text_color(soft))
                    .child(title),
            )
            .children(detail)
            .when(pin, |d| d.tooltip(tip(paths::short(&path))))
            .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                app.bar.tree.cursor = Some(i);
                app.bar_open(i, e.modifiers().platform, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    app.bar.tree.cursor = Some(i);
                    app.bar_menu(menu.clone(), is_dir, w, cx)
                }),
            );
        let cell = if missing {
            cell
        } else {
            drag::source(cell, drag::Drag::new(vec![(path, is_dir)]))
        };
        let (plain, hover) = if on {
            (t.selection, t.selection)
        } else {
            (rgba(0), t.hover)
        };
        base.child(cell.highlight(plain, hover, on))
    }
    fn bar_note(
        &self,
        base: Stateful<Div>,
        what: Note,
        dir: PathBuf,
        indent: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let words = match what {
            Note::Loading => tr("Loading folder…"),
            Note::Empty => tr("This folder is empty"),
            Note::Error(libc::EPERM) => tr("Found can’t open this folder yet"),
            Note::Error(libc::EACCES) => tr("You don’t have permission to open this folder"),
            Note::Error(libc::ENOENT | libc::ENOTDIR) => tr("This folder is no longer here"),
            Note::Error(code) => platform::error(code),
        };
        let line = base
            .role(Role::Status)
            .aria_label(words.clone())
            .text_size(px(12.))
            .text_color(t.soft);
        // Below the name of the folder it is about.
        let inside = row()
            .w_full()
            .gap(px(6.))
            .pl(px(4. + indent + 14. + 6.))
            .child(div().min_w_0().truncate().child(words));
        match what {
            // Most folders are there before anyone could read this.
            Note::Loading => line.child(inside.with_animation(
                ("menu-bar-loading", self.bar.tree.arrival),
                Animation::new(Duration::from_millis(200)),
                |d, part| d.when(part < 1., |d| d.invisible()),
            )),
            Note::Error(code) => {
                let privacy = code == libc::EPERM;
                let label = if privacy {
                    access::button_label()
                } else {
                    tr("Try Again")
                };
                line.child(
                    inside.child(
                        div()
                            .id("help")
                            .role(Role::Button)
                            .aria_label(label.clone())
                            .flex_shrink_0()
                            .text_color(t.accent_text)
                            .child(label)
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if privacy {
                                    close(cx);
                                    cx.defer(access::open)
                                } else {
                                    app.bar.watched.clear();
                                    app.bar_read(vec![dir.clone()], cx)
                                }
                            })),
                    ),
                )
            }
            Note::Empty => line.child(inside),
        }
    }
    /// In place of a list that has nothing in it.
    pub(super) fn bar_nothing(
        &self,
        icon: &'static str,
        title: String,
        detail: String,
        action: Option<(String, Act)>,
        cx: &mut Cx,
    ) -> AnyElement {
        let t = look();
        col()
            .id("menu-bar-nothing")
            .role(Role::Status)
            .aria_label(title.clone())
            .size_full()
            .items_center()
            .justify_center()
            .text_center()
            .gap(px(4.))
            .px(px(28.))
            .py(px(12.))
            .child(symbol(icon, 24., t.faint).mb(px(4.)))
            .child(div().font_weight(FontWeight::MEDIUM).child(title))
            .child(div().text_size(px(12.)).text_color(t.soft).child(detail))
            .children(action.map(|(label, act)| {
                row()
                    .id("menu-bar-action")
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .mt(px(6.))
                    .h(px(24.))
                    .px(px(12.))
                    .rounded(theme::pill())
                    .child(label)
                    .on_click(cx.listener(move |app, _, w, cx| act(app, w, cx)))
                    .highlight(t.button, t.pressed, false)
            }))
            .into_any_element()
    }
    /// What is going on, what just happened, or what the shelf can do here.
    fn bar_foot(&mut self, dropping: bool, cx: &mut Cx) -> Option<AnyElement> {
        let t = look();
        let line = row()
            .id("menu-bar-foot")
            .h(px(FOOT))
            .flex_shrink_0()
            .px(px(12.))
            .gap(px(8.))
            .border_t_1()
            .border_color(t.line)
            .text_size(px(12.));
        let words = |text: String| div().flex_1().min_w_0().truncate().child(text);
        if let Some((title, part, state)) = cx.global::<jobs::Jobs>().of_window(self.window_id) {
            let percent = part.map(|p| format!("{:.0}%", (p * 100.).floor()));
            return Some(
                line.role(Role::Status)
                    .aria_label(title.clone())
                    .child(words(title))
                    .children(percent.map(|p| {
                        div()
                            .text_color(t.soft)
                            .font_features(even_digits())
                            .child(p)
                    }))
                    .children(state.map(|state| {
                        foot_button("menu-bar-stop", tr("Stop"), false).on_click(cx.listener(
                            move |_, _, _, cx| {
                                let stop = std::sync::atomic::Ordering::Relaxed;
                                state.cancelled.store(true, stop);
                                cx.notify()
                            },
                        ))
                    }))
                    .into_any_element(),
            );
        }
        if dropping && self.bar.part == Part::Folders {
            let line = line
                .text_color(t.soft)
                .child(symbol("square.stack.3d.up", 15., t.accent))
                .child(words(tr("Drop here for the Shelf")));
            return Some(session::shelf_target(line, cx).into_any_element());
        }
        if let Some((text, icon)) = self.message.clone() {
            let undo = self.offers_undo(cx);
            return Some(
                line.role(Role::Status)
                    .aria_label(text.clone())
                    .child(symbol(icon, 13., t.accent))
                    .child(words(text))
                    .when(undo, |d| {
                        d.child(
                            foot_button("menu-bar-undo", tr("Undo"), false)
                                .on_click(cx.listener(|app, _, _, cx| app.take_offer(cx))),
                        )
                    })
                    .into_any_element(),
            );
        }
        if self.bar.part == Part::Shelf {
            return (self.shelf > 0).then(|| self.bar_shelf_foot(line, cx));
        }
        let dir = self.bar_place()?.to_owned();
        let action = self.settings.shelf_action;
        let label = tr(match action {
            ShelfAction::Copy => "Copy Here",
            ShelfAction::Move => "Move Here",
            ShelfAction::Ask => "Place Here…",
        });
        let sealed = archive::covers(&dir);
        let all = cx.global::<session::Shelf>().drag_all();
        let count = row()
            .id("menu-bar-shelf-all")
            .role(Role::Group)
            .aria_label(pins::count_label(self.shelf))
            .aria_description(tr("Drag all shelf items"))
            .cursor_grab()
            .gap(px(6.))
            .child(symbol("square.stack.3d.up", 15., t.accent))
            .child(pins::count_label(self.shelf))
            .tooltip(tip(tr("Drag all shelf items")))
            .on_click(cx.listener(|app, _, _, cx| app.bar_show(Part::Shelf, cx)));
        let line = line
            .child(drag::source(count, all))
            .child(div().flex_1())
            .when(!sealed, |d| {
                d.child(
                    foot_button("menu-bar-place", label, true).on_click(cx.listener(
                        move |app, _, w, cx| app.bar_place_shelf(dir.clone(), action, w, cx),
                    )),
                )
            });
        Some(session::shelf_target(line, cx).into_any_element())
    }
    /// All that can be done to a file or a folder in the panel.
    pub(super) fn bar_menu(&mut self, path: PathBuf, is_dir: bool, w: &Window, cx: &mut Cx) {
        cx.notify();
        let mut m = Choices::default();
        let pinned = self.settings.menu_bar.has(&path);
        if pinned && self.custom.is_missing(&path) {
            self.menu_bar_line(&mut m, &path);
            return m.open(w, cx);
        }
        let to = path.clone();
        if is_dir {
            m.add(tr("Open in Found"), move |_, _, cx| {
                show_in_found(to, None, cx)
            });
            let to = path.clone();
            m.add(tr("Open in Terminal"), move |app, _, cx| {
                app.project_terminal(to);
                close(cx)
            });
            if self.projects.index.checkout(&path).is_some() {
                let to = path.clone();
                m.add(tr("Open in Editor"), move |app, _, cx| {
                    app.project_editor(vec![to]);
                    close(cx)
                });
            }
        } else {
            m.add(tr("Open"), move |app, _, cx| app.bar_open_file(to, cx));
        }
        m.rule();
        let to = path.clone();
        m.add(tr("Show in Its Folder"), move |_, _, cx| {
            if let Some(dir) = to.parent().map(Path::to_owned) {
                show_in_found(dir, Some(to), cx)
            }
        });
        let to = path.clone();
        m.add(tr("Show in Finder"), move |_, _, cx| {
            platform::reveal_in_finder(to);
            close(cx)
        });
        let to = path.clone();
        m.add(tr("Quick Look"), move |app, _, cx| {
            app.look_at(vec![to], cx)
        });
        m.rule();
        let to = path.display().to_string();
        m.add(tr("Copy Path"), move |app, _, cx| app.copy_text(to, cx));
        if self.bar_shows_shelf() {
            let to = path.clone();
            m.add(tr("Add to Shelf"), move |_, _, cx| {
                session::keep(vec![(to, is_dir)], cx)
            });
            if is_dir && self.shelf > 0 && !archive::covers(&path) {
                for (cmd, action) in [
                    ("Copy Shelf Here", ShelfAction::Copy),
                    ("Move Shelf Here", ShelfAction::Move),
                ] {
                    let to = path.clone();
                    m.add(tr(cmd), move |app, w, cx| {
                        app.bar_place_shelf(to, action, w, cx)
                    });
                }
            }
        }
        if is_dir {
            m.rule();
            self.pin_lines(&mut m, &path);
            self.menu_bar_line(&mut m, &path);
        }
        m.open(w, cx)
    }

    pub(super) fn bar_show(&mut self, part: Part, cx: &mut Cx) {
        let s = &self.settings.menu_bar;
        let there = match part {
            Part::Folders => s.folders,
            Part::Shelf => s.shelf,
        };
        if !there || self.bar.part == part {
            return;
        }
        self.bar.part = part;
        self.bar.typed = None;
        if cx.has_global::<Bar>() {
            cx.global_mut::<Bar>().last = part
        }
        self.bar_fit(cx);
        cx.notify()
    }
    pub(super) fn bar_turn(&mut self, i: usize, cx: &mut Cx) {
        self.bar.typed = None;
        let new = self.bar.tree.turn(i);
        self.bar_turned(new, cx)
    }
    pub(super) fn bar_enter(&mut self, dir: PathBuf, cx: &mut Cx) {
        self.bar.typed = None;
        self.bar.tree.enter(dir.clone());
        self.bar.scroll = Default::default();
        self.bar_turned(Some(dir), cx)
    }
    pub(super) fn bar_back(&mut self, cx: &mut Cx) {
        self.bar.typed = None;
        if self.bar.tree.back() {
            self.bar.scroll = Default::default();
            self.bar_reveal();
            self.bar_turned(None, cx)
        }
    }
    pub(super) fn bar_reveal(&self) {
        if let Some(i) = self.bar.tree.cursor {
            self.bar.scroll.scroll_to_item(i, ScrollStrategy::Nearest)
        }
    }
    /// What a click does, or Return: into a folder, and files in their app.
    pub(super) fn bar_open(&mut self, i: usize, in_found: bool, cx: &mut Cx) {
        let Some(row) = self.bar.tree.rows.get(i) else {
            return;
        };
        let Some(path) = row.path().map(Path::to_owned) else {
            return;
        };
        let leads = row.is_folder();
        // An archive opens like a folder, but in a window, where it can be
        // taken apart.
        let packed = row.entry().is_some_and(archive::enters);
        match (leads, in_found || packed) {
            (true, true) => show_in_found(path, None, cx),
            (true, false) => self.bar_enter(path, cx),
            (false, true) if packed => show_in_found(path, None, cx),
            (false, true) => {
                if let Some(dir) = path.parent().map(Path::to_owned) {
                    show_in_found(dir, Some(path), cx)
                }
            }
            (false, false) => self.bar_open_file(path, cx),
        }
    }
    pub(super) fn bar_open_file(&mut self, path: PathBuf, cx: &mut Cx) {
        #[cfg(feature = "snapshots")]
        snap::instead("open", &[&path]);
        if !cfg!(feature = "snapshots") {
            cx.background_executor()
                .spawn(async move {
                    // The alias of a folder is not for another app.
                    settings::record_access(std::slice::from_ref(&path));
                    platform::open(vec![path])
                })
                .detach();
        }
        close(cx)
    }
    /// Settings changed, here or in a window.
    pub fn bar_sync(&mut self, cx: &mut Cx) {
        if self.page != Some(PAGE) {
            return;
        }
        let bar = &self.settings.menu_bar;
        let pins = bar.pins.iter().map(|p| p.path.clone()).collect();
        let part = match self.bar.part {
            Part::Folders if !bar.folders => Part::Shelf,
            Part::Shelf if !bar.shelf => Part::Folders,
            part => part,
        };
        self.bar.part = part;
        self.bar.tree.set_pins(pins);
        // Hidden files may show now, or the order be another.
        self.bar_reload(cx);
        self.bar_fit(cx)
    }
    /// Folders were moved somewhere in Found.
    pub fn bar_follow(&mut self, moves: &load::Moves, cx: &mut Cx) {
        if self.page == Some(PAGE) && !moves.is_empty() {
            self.bar.tree.follow(moves);
            self.bar_reload(cx);
            cx.notify()
        }
    }
    /// Update tree paths after moves without triggering a separate reload yet.
    pub(crate) fn bar_follow_moves(&mut self, moves: &load::Moves) {
        if self.page == Some(PAGE) && !moves.is_empty() {
            self.bar.tree.follow(moves);
        }
    }
}
/// The branch of a project and how many files in it are not committed.
fn branch_part(branch: String, changes: usize, ink: Rgba) -> Div {
    row()
        .min_w_0()
        .gap(px(4.))
        .text_size(px(11.))
        .text_color(ink)
        .child(symbol(projects::BRANCH, 10., ink))
        .child(div().min_w_0().truncate().child(branch))
        .when(changes > 0, |d| {
            let label = match changes {
                1 => tr("1 uncommitted change"),
                n => trf("%d uncommitted changes", &[&n]),
            };
            d.child(
                row()
                    .id("changes")
                    .role(Role::Label)
                    .aria_label(label.clone())
                    .flex_shrink_0()
                    .ml(px(3.))
                    .gap(px(2.))
                    .child(symbol(projects::UNCOMMITTED, 10., ink))
                    .child(
                        div()
                            .font_features(even_digits())
                            .child(changes.to_string()),
                    )
                    .tooltip(tip(label)),
            )
        })
}
pub(super) fn foot_button(id: &'static str, label: String, main: bool) -> Stateful<Div> {
    let t = look();
    let (fill, over, ink) = if main {
        (t.accent_fill, t.accent_hover, t.on_accent)
    } else {
        (t.button, t.pressed, t.ink)
    };
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_shrink_0()
        .h(px(24.))
        .px(px(10.))
        .rounded(theme::pill())
        .text_color(ink)
        .bg(fill)
        .hover(move |s| s.bg(over))
        .child(label)
}
/// In a window of Found, with a file chosen or not. The panel has done its part.
pub(super) fn show_in_found(dir: PathBuf, file: Option<PathBuf>, cx: &mut App) {
    close(cx);
    cx.defer(move |cx| open_found(Some((dir, file)), cx))
}
/// From the empty panel: macOS asks which, and then they are there.
fn add_folders(cx: &mut App) {
    cx.activate(true);
    let answer = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: true,
        prompt: Some(tr("Add").into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = answer.await {
            cx.update(|cx| {
                let s = cx.global_mut::<Settings>();
                s.menu_bar.add(paths);
                s.store();
                open(Icon::Found, Some(Part::Folders), true, None, cx)
            })
        }
    })
    .detach()
}
