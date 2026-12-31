//! The Shelf in the panel. It is the one of the windows, so what is put on it
//! or taken off it here is so there too, and the other way around.
use super::ui::foot_button;
use super::*;
use context::Choices;
use locale::trf;
use session::Shelf;
use settings::ShelfAction;
use theme::look;
use view::{row, symbol, tip};

impl Browser {
    pub(super) fn bar_shelf(&mut self, cx: &mut Cx) -> AnyElement {
        let n = cx.global::<Shelf>().0.len();
        if n == 0 {
            return self.bar_nothing(
                "square.stack.3d.up",
                tr("The Shelf is empty"),
                tr("Drag files onto the icon in the menu bar to keep them here, then drag them out where you need them."),
                None,
                cx,
            );
        }
        let height = self.bar_shelf_height();
        let list = uniform_list(
            "menu-bar-shelf",
            n,
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let some = cx.global::<Shelf>().0.get(range.clone());
                let some = some.unwrap_or_default().to_vec();
                let rows = range.zip(some);
                let rows = rows.map(|(i, file)| app.bar_shelf_row(i, file, height, cx));
                rows.collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.bar.shelf_scroll)
        .py(px(6.))
        .size_full();
        let scroll = self.bar.shelf_scroll.clone();
        self.scrolled("menu-bar-shelf-bar", list, &scroll, cx)
            .into_any_element()
    }
    fn bar_shelf_height(&self) -> f32 {
        theme::row_height_at(self.settings.density, 1.).max(26.)
    }
    fn bar_shelf_row(
        &mut self,
        i: usize,
        (path, is_dir): (PathBuf, bool),
        height: f32,
        cx: &mut Cx,
    ) -> AnyElement {
        let t = look();
        let on = self.bar.shelf_cursor == Some(i);
        let ink = if on { t.chosen } else { t.ink };
        let soft = if on { t.chosen_soft } else { t.soft };
        let place = path.parent().map(paths::shown).unwrap_or_default();
        let (gone, menu, open) = (path.clone(), path.clone(), path.clone());
        let pressed = t.pressed;
        let cell = row()
            .id("cell")
            .group("shelf-line")
            .role(Role::ListItem)
            .aria_label(name(&path))
            .aria_selected(on)
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(px(10.))
            .pr(px(4.))
            .gap(px(7.))
            .rounded(theme::round(6.))
            .text_color(ink)
            .child(self.picture_at(&path, 16., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_middle()
                    .font_family(t.theme.family)
                    .child(name(&path)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(px(96.))
                    .truncate()
                    .text_size(px(11.))
                    .text_color(soft)
                    .child(place),
            )
            .child(
                div()
                    .id("take-off")
                    .role(Role::Button)
                    .aria_label(format!("{}: {}", tr("Remove from Shelf"), name(&path)))
                    .size(px(20.))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .hover(move |s| s.bg(pressed))
                    .child(symbol("xmark", 9., soft))
                    .tooltip(tip(tr("Remove from Shelf")))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.bar_take_off(&gone, cx)
                    })),
            )
            .tooltip(tip(paths::short(&path)))
            .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                app.bar.shelf_cursor = Some(i);
                // It is there to be dragged, so one click only chooses it.
                if e.click_count() == 2 {
                    app.bar_open_shelved(open.clone(), is_dir, cx)
                }
                cx.notify()
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    app.bar.shelf_cursor = Some(i);
                    app.bar_shelf_menu(menu.clone(), is_dir, w, cx)
                }),
            );
        let cell = drag::source(cell, drag::Drag::shelf([(path, is_dir)]));
        let (plain, hover) = if on {
            (t.selection, t.selection)
        } else {
            (rgba(0), t.hover)
        };
        row()
            .id(i)
            .w_full()
            .h(px(height))
            .px(px(6.))
            .child(cell.highlight(plain, hover, on))
            .into_any_element()
    }
    /// Below the list: all of it at once.
    pub(super) fn bar_shelf_foot(&self, line: Stateful<Div>, cx: &mut Cx) -> AnyElement {
        let t = look();
        let all = cx.global::<Shelf>().drag_all();
        let hover = t.hover;
        let handle = row()
            .id("menu-bar-shelf-all")
            .role(Role::Group)
            .aria_label(tr("Drag all shelf items"))
            .cursor_grab()
            .min_w_0()
            .h(px(26.))
            .ml(px(-6.))
            .px(px(6.))
            .gap(px(6.))
            .rounded(theme::round(6.))
            .hover(move |s| s.bg(hover))
            .child(symbol("square.stack.3d.up", 15., t.accent))
            .child(div().min_w_0().truncate().child(match self.shelf {
                1 => tr("Drag the file"),
                n => trf("Drag all %d", &[&n]),
            }));
        line.child(drag::source(handle, all))
            .child(div().flex_1())
            .when(
                self.settings
                    .menu_bar
                    .pins
                    .iter()
                    .any(|p| !self.custom.is_missing(&p.path)),
                |d| {
                d.child(
                    foot_button("menu-bar-send", tr("Send To…"), false).on_click(cx.listener(
                        |app, _, w, cx| {
                            let mut m = Choices::default();
                            let files = cx.global::<Shelf>().paths();
                            app.send_lines(&mut m, files);
                            m.open_inside(w, cx)
                        },
                    )),
                )
            })
            .child(
                foot_button("menu-bar-clear", tr("Clear"), false)
                    .on_click(cx.listener(|app, _, _, cx| app.bar_clear_shelf(cx))),
            )
            .into_any_element()
    }
    /// The folders of the menu bar, for files to go to.
    fn send_lines(&self, m: &mut Choices, files: Vec<PathBuf>) {
        let titles = match self.settings.shelf_action {
            ShelfAction::Copy => vec![("Copy To", ShelfAction::Copy)],
            ShelfAction::Move => vec![("Move To", ShelfAction::Move)],
            ShelfAction::Ask => vec![
                ("Copy To", ShelfAction::Copy),
                ("Move To", ShelfAction::Move),
            ],
        };
        for (title, action) in titles {
            m.sub(tr(title), |m| {
                for pin in &self.settings.menu_bar.pins {
                    if self.custom.is_missing(&pin.path) {
                        continue;
                    }
                    let (files, to) = (files.clone(), pin.path.clone());
                    m.add(self.pin_title(&to), move |app, w, cx| {
                        app.place_shelf(files, to, action, w, cx)
                    });
                }
            });
        }
    }
    fn bar_shelf_menu(&mut self, path: PathBuf, is_dir: bool, w: &Window, cx: &mut Cx) {
        cx.notify();
        let mut m = Choices::default();
        let to = path.clone();
        m.add(tr("Open"), move |app, _, cx| {
            app.bar_open_shelved(to, is_dir, cx)
        });
        let to = path.clone();
        m.add(tr("Show in Its Folder"), move |_, _, cx| {
            if let Some(dir) = to.parent().map(Path::to_owned) {
                ui::show_in_found(dir, Some(to), cx)
            }
        });
        let to = path.clone();
        m.add(tr("Quick Look"), move |app, _, cx| {
            app.look_at(vec![to], cx)
        });
        let to = path.display().to_string();
        m.add(tr("Copy Path"), move |app, _, cx| app.copy_text(to, cx));
        m.rule();
        self.send_lines(&mut m, vec![path.clone()]);
        m.rule();
        m.add(tr("Remove from Shelf"), move |app, _, cx| {
            app.bar_take_off(&path, cx)
        });
        m.add(tr("Clear Shelf"), |app, _, cx| app.bar_clear_shelf(cx));
        m.open(w, cx)
    }
    pub(super) fn bar_open_shelved(&mut self, path: PathBuf, is_dir: bool, cx: &mut Cx) {
        if is_dir && !found_core::name::is_package_name(&name(&path)) {
            ui::show_in_found(path, None, cx)
        } else {
            self.bar_open_file(path, cx)
        }
    }
    pub(super) fn bar_take_off(&mut self, path: &Path, cx: &mut Cx) {
        cx.global_mut::<Shelf>().0.retain(|(p, _)| p != path);
        let left = cx.global::<Shelf>().0.len();
        let cursor = self.bar.shelf_cursor.filter(|_| left > 0);
        self.bar.shelf_cursor = cursor.map(|i| i.min(left - 1))
    }
    pub(super) fn bar_clear_shelf(&mut self, cx: &mut Cx) {
        cx.global_mut::<Shelf>().0.clear();
        self.bar.shelf_cursor = None
    }
    /// All of the shelf goes into a folder. Where a window would open a question
    /// over itself, here a menu asks: the panel closes for anything else.
    pub(super) fn bar_place_shelf(
        &mut self,
        dir: PathBuf,
        action: ShelfAction,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let files = cx.global::<Shelf>().paths();
        if action != ShelfAction::Ask {
            return self.place_shelf(files, dir, action, w, cx);
        }
        let mut m = Choices::default();
        for (title, action) in [
            ("Copy Here", ShelfAction::Copy),
            ("Move Here", ShelfAction::Move),
        ] {
            let (files, dir) = (files.clone(), dir.clone());
            m.add(tr(title), move |app, w, cx| {
                app.place_shelf(files, dir, action, w, cx)
            });
        }
        m.open(w, cx)
    }
}
