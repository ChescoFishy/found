//! What there is to set: pages in a window of their own, and the view
//! options of one folder over its bar.
use super::*;
use locale::trf;
use view::{button, col, row, symbol};

pub const PAGES: [(&str, &str); 10] = [
    ("General", "gearshape"),
    ("Views", "square.grid.2x2"),
    ("Files", "doc"),
    ("Sidebar", "sidebar.leading"),
    ("Git", projects::BRANCH),
    ("Routines", "wand.and.stars"),
    ("Shortcuts", "keyboard"),
    (finder::PAGE, "arrow.triangle.swap"),
    ("Themes", "paintpalette"),
    (about::PAGE, "info.circle"),
];
/// How large the window is before its page says how high it has to be.
pub const WINDOW: Size<f32> = Size {
    width: 690.,
    height: 520.,
};

fn sort_direction_words(field: usize) -> [(&'static str, bool); 2] {
    match field {
        0 | 4 | LOCATION | BRANCH => [("A to Z", true), ("Z to A", false)],
        CHANGES => [("Most changes first", false), ("Fewest changes first", true)],
        3 => [("Largest first", false), ("Smallest first", true)],
        6 => [("Most first", false), ("Fewest first", true)],
        _ => [("Newest first", false), ("Oldest first", true)],
    }
}

/// The window is as high as its page, like every settings window of macOS.
fn as_high_as_needed() -> impl IntoElement {
    // The title, the tabs and the space around the page.
    const REST: f32 = 30. + 57. + 40.;
    let measure = |b: Bounds<Pixels>, w: &mut Window, cx: &mut App| {
        let now = w.viewport_size();
        // AppKit keeps the top edge fixed when resizing. Scroll long pages
        // before their last controls slip behind the Dock or off screen.
        let limit = w.display(cx).map_or(px(760.), |display| {
            let visible = display.visible_bounds();
            (visible.bottom() - w.bounds().top() - px(8.)).clamp(px(200.), px(760.))
        });
        let height = (b.size.height + px(REST)).ceil().clamp(px(200.), limit);
        if (now.height - height).abs() > px(1.) {
            w.defer(cx, move |w, _| w.resize(size(now.width, height)))
        }
    };
    canvas(measure, |_, _, _, _| {}).absolute().size_full()
}

/// Which columns the list has, two next to each other.
fn column_rows(form: Form, columns: &[Column], cx: &mut Cx) -> Form {
    let ids = [
        "", "modified", "created", "size", "kind", "opened", "opens", "location", "branch",
        "changes",
    ];
    let check = |field: usize, cx: &mut Cx| {
        let Some(column) = columns.iter().find(|c| c.field == field) else {
            return gpui::Empty.into_any_element();
        };
        let change = move |app: &mut Browser, _: &mut Window, cx: &mut Cx| {
            app.change_columns(cx, |all| toggle(all, field))
        };
        checkbox(ids[field], tr(title(field)), column.on, cx, change).into_any_element()
    };
    let own = columns.iter().any(|c| c.field == BRANCH);
    let pairs: &[(usize, usize)] = if own {
        &[(BRANCH, CHANGES), (LOCATION, 3), (1, 2), (5, 6), (4, 0)]
    } else {
        &[(1, 2), (5, 6), (3, 4)]
    };
    pairs.iter().fold(form, |form, &(left, right)| {
        form.pair(check(left, cx), check(right, cx))
    })
}

impl Browser {
    /// Change one of the settings that hold everywhere.
    pub fn set(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings);
        self.save(cx);
        cx.notify()
    }
    fn show_page(&mut self, name: &'static str, w: &mut Window, cx: &mut Cx) {
        self.leave_field(w, cx);
        self.hotkeys.cancel();
        self.active_slider = None;
        self.page = Some(name);
        if name == "Shortcuts" {
            self.prepare_shortcuts_page(cx);
        }
        w.focus(&self.focus, cx);
        w.set_window_title(&tr(name));
        cx.notify()
    }
    /// The page beside this one, with the keys that go through tabs elsewhere.
    pub fn turn_settings(&mut self, back: bool, w: &mut Window, cx: &mut Cx) -> bool {
        let Some(i) = PAGES.iter().position(|(name, _)| self.page == Some(name)) else {
            return false;
        };
        let n = PAGES.len();
        let next = (i + if back { n - 1 } else { 1 }) % n;
        self.show_page(PAGES[next].0, w, cx);
        true
    }
    pub fn settings_window(&mut self, page: &'static str, w: &Window, cx: &mut Cx) -> AnyElement {
        let t = theme::look();
        let tabs = PAGES.map(|(name, icon)| {
            let on = name == page;
            let color = if on { t.accent_text } else { t.soft };
            col()
                .id(name)
                .role(Role::Tab)
                .aria_label(tr(name))
                .aria_selected(on)
                .items_center()
                .justify_center()
                .gap(px(3.))
                .flex_shrink_0()
                .whitespace_nowrap()
                .min_w(px(64.))
                .h(px(48.))
                .px(px(3.))
                .rounded(theme::round(8.))
                .text_size(px(11.))
                .text_color(color)
                // Symbols differ in height; the words under them must not.
                .child(symbol(icon, 17., color).h(px(20.)))
                .child(tr(name))
                .on_click(cx.listener(move |app, _, w, cx| app.show_page(name, w, cx)))
                .highlight(rgba(0), if on { t.pressed } else { t.hover }, on)
        });
        let body = match page {
            "General" => self.general(cx).into_any_element(),
            "Views" => self.views_page(cx).into_any_element(),
            "Files" => self.files_page(cx).into_any_element(),
            "Sidebar" => self.sidebar_editor(cx).into_any_element(),
            "Git" => self.git_settings(cx).into_any_element(),
            "Routines" => self.routines_page(cx).into_any_element(),
            "Shortcuts" => self.shortcuts_page(w, cx).into_any_element(),
            finder::PAGE => self.finder_page(cx).into_any_element(),
            about::PAGE => self.about_page(cx).into_any_element(),
            _ => self.theme_picker(cx).into_any_element(),
        };
        col()
            .size_full()
            .bg(t.panel)
            .child(
                view::moves_window(div().id("settings-top"), cx)
                    .h(px(30.))
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(page)),
            )
            .child(
                row()
                    .id("pages")
                    .role(Role::TabList)
                    .flex_shrink_0()
                    .justify_center()
                    .gap(px(2.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(t.line)
                    .children(tabs),
            )
            .child(
                div()
                    .id("page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(page == "Themes", |d| d.track_scroll(&self.looks.scroll))
                    .px(px(26.))
                    .py(px(20.))
                    .child(theme::arrive(
                        div().relative().child(body).child(as_high_as_needed()),
                        page,
                        point(0., 4.),
                        t.theme.quick,
                    )),
            )
            .into_any_element()
    }
    /// Where new windows can begin.
    pub fn start_choices(&self) -> Vec<Choice> {
        let home = home();
        let now = self.settings.start.clone();
        let mut folders = vec![
            (tr("Last used folder"), None),
            (tr("Home"), Some(home.clone())),
        ];
        for place in ["Desktop", "Documents", "Downloads"] {
            folders.push((tr(place), Some(home.join(place))))
        }
        if let Some(chosen) = &now
            && !folders.iter().any(|(_, p)| p.as_ref() == Some(chosen))
        {
            folders.push((paths::shown(chosen), now.clone()))
        }
        let mut all: Vec<_> = folders
            .into_iter()
            .map(|(title, path)| {
                choice(title, path == now, move |app, _, cx| {
                    app.set(cx, |s| s.start = path)
                })
            })
            .collect();
        all.push(choice(tr("Other…"), false, |app, w, cx| {
            app.choose_folders(false, w, cx, |app, paths, cx| {
                app.set(cx, |s| s.start = paths.into_iter().next())
            })
        }));
        all
    }
    fn general(&self, cx: &mut Cx) -> Form {
        let s = &self.settings;
        let tabs = |app: &Browser| {
            let fresh = app.settings.fresh_tabs;
            [("Current folder", false), ("Same as new windows", true)]
                .map(|(title, value)| {
                    choice(tr(title), fresh == value, move |app, _, cx| {
                        app.set(cx, |s| s.fresh_tabs = value)
                    })
                })
                .into()
        };
        let changes = |app: &Browser| {
            let all = app.settings.everywhere;
            [
                ("Remember it for that folder", false),
                ("Change it in all folders", true),
            ]
            .map(|(title, value)| {
                choice(tr(title), all == value, move |app, _, cx| {
                    app.set(cx, |s| s.everywhere = value)
                })
            })
            .into()
        };
        let deleting = |app: &Browser| {
            let flies = app.settings.fly;
            [("Fades away", false), ("Flies to the Trash", true)]
                .map(|(title, value)| {
                    choice(tr(title), flies == value, move |app, _, cx| {
                        app.set(cx, |s| s.fly = value)
                    })
                })
                .into()
        };
        let own = s.own_views();
        Form::default()
            .section(tr("Startup & Windows"))
            .row(
                tr("New windows open:"),
                row().child(menu_button("start", Browser::start_choices, self, cx)),
            )
            .row(
                tr("New tabs open:"),
                row().child(menu_button("tabs", tabs, self, cx)),
            )
            .toggle(
                "restore",
                tr("Reopen windows and tabs from last time"),
                !s.no_restore,
                cx,
                |app, _, cx| {
                    app.set(cx, |s| s.no_restore = !s.no_restore);
                    session::Windows::save_all(cx)
                },
            )
            .toggle(
                "tab-bar",
                tr("Always show the tab bar"),
                s.always_show_tabs(),
                cx,
                |app, _, cx| app.set(cx, Settings::toggle_tab_bar),
            )
            .section(tr("Folder Settings"))
            .row(
                tr("When you change the view:"),
                row().child(menu_button("changes", changes, self, cx)),
            )
            .note(tr("Press ⌘J to change the view for one folder."))
            .when(own > 0, |f| {
                let text = if own == 1 {
                    tr("1 folder has its own settings")
                } else {
                    trf("%d folders have their own settings", &[&own])
                };
                f.status(String::new(), text, tr("Reset Views"), "Forget All", cx)
            })
            .section(tr("Interface"))
            .toggle(
                "motion",
                tr("Animate changes"),
                !s.still,
                cx,
                |app, _, cx| app.set(cx, |s| s.still = !s.still),
            )
            .when(!s.still, |f| {
                f.row(
                    tr("What you delete:"),
                    row().child(menu_button("deleting", deleting, self, cx)),
                )
            })
            .row(
                tr("Toolbar:"),
                row().child(button(tr("Customize Toolbar…"), "Customize Toolbar…", cx)),
            )
    }
    fn views_page(&self, cx: &mut Cx) -> Form {
        let rows = |app: &Browser| {
            let now = app.settings.density;
            [("Compact", -1), ("Standard", 0), ("Comfortable", 1)]
                .map(|(title, value)| {
                    choice(tr(title), now == value, move |app, _, cx| {
                        app.set(cx, |s| s.density = value)
                    })
                })
                .into()
        };
        let o = self.settings.base;
        let modes = ["square.grid.2x2", "list.bullet", "rectangle.split.3x1"];
        let modes = (0..3).map(|i| (MODES[i], modes[i], o.mode == i)).collect();
        let sorts = move |app: &Browser| {
            let now = app.settings.base.sort.0;
            context::SORT
                .map(|name| {
                    let n = FIELDS.iter().position(|f| *f == name).unwrap();
                    choice(tr(name), now == n, move |app, _, cx| {
                        app.change_view(cx, |o| o.sort = (n, n == 0 || n == 4))
                    })
                })
                .into()
        };
        let directions = move |app: &Browser| {
            let (n, up) = app.settings.base.sort;
            sort_direction_words(n)
                .map(|(title, value)| {
                    choice(tr(title), up == value, move |app, _, cx| {
                        app.change_view(cx, |o| o.sort.1 = value)
                    })
                })
                .into()
        };
        let form = Form::default()
            .section(tr("Layout"))
            .row(tr("View:"), segments(modes, cx))
            .row(
                tr("Row height:"),
                row().child(menu_button("density", rows, self, cx)),
            )
            .row(
                tr("Icon size:"),
                row()
                    .gap(px(8.))
                    .child(self.size_slider("icon-size", o.size, 130., None, cx))
                    .child(
                        div()
                            .w(px(40.))
                            .flex_shrink_0()
                            .text_right()
                            .whitespace_nowrap()
                            .text_size(px(11.))
                            .text_color(theme::look().soft)
                            .child(format!("{} px", o.size.round() as u32)),
                    )
                    .child(div().w(px(20.)).flex_shrink_0().children(
                        ((o.size - 72.).abs() > 0.5).then(|| {
                            reset_button(
                                "reset-global-icon-size",
                                trf("Reset to %@", &[&"72 px"]),
                                cx,
                                |app, _, cx| app.resize_icons(72., cx),
                            )
                        }),
                    )),
            )
            .row(
                tr("List zoom:"),
                row()
                    .gap(px(8.))
                    .child(self.zoom_slider("list-zoom", self.settings.zoom, 130., cx))
                    .child(
                        div()
                            .w(px(40.))
                            .flex_shrink_0()
                            .text_right()
                            .whitespace_nowrap()
                            .text_size(px(11.))
                            .text_color(theme::look().soft)
                            .child(format!("{}%", (self.settings.zoom * 100.).round() as u32)),
                    )
                    .child(div().w(px(20.)).flex_shrink_0().children(
                        ((self.settings.zoom - 1.0).abs() > 0.005).then(|| {
                            reset_button(
                                "reset-global-zoom",
                                trf("Reset to %@", &[&"100%"]),
                                cx,
                                |app, _, cx| app.set_zoom(1.0, true, cx),
                            )
                        }),
                    )),
            )
            .section(tr("Sorting"))
            .row(
                tr("Sort by:"),
                row().child(menu_button("sort", sorts, self, cx)),
            )
            .row(
                tr("Order:"),
                row().child(menu_button("direction", directions, self, cx)),
            )
            .toggle("first", tr("Folders first"), o.first, cx, |app, _, cx| {
                app.change_view(cx, |o| o.first = !o.first)
            })
            .section(tr("List Columns"));
        column_rows(form, &o.columns, cx).note(tr("For all folders without their own settings."))
    }
    fn files_page(&self, cx: &mut Cx) -> Form {
        let s = &self.settings;
        let dates = |app: &Browser| {
            let now = app.settings.dates;
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            (0..4)
                .map(|style| {
                    choice(
                        platform::date(time, style),
                        now == style,
                        move |app, _, cx| app.set(cx, |s| s.dates = style),
                    )
                })
                .collect()
        };
        let hidden = |app: &Browser| {
            let now = app.settings.hidden_mode();
            [
                ("Hide", AlwaysHidden::Off),
                ("Dot files (.)", AlwaysHidden::Dotfiles),
                ("All hidden files", AlwaysHidden::All),
            ]
            .map(|(title, value)| {
                choice(tr(title), now == value, move |app, _, cx| {
                    app.set(cx, |s| s.set_hidden_mode(value))
                })
            })
            .into()
        };
        let hidden_note = match s.hidden_mode() {
            AlwaysHidden::Off => tr(
                "Files starting with “.” and system-hidden items stay hidden. Press ⇧⌘. anytime to show them.",
            ),
            AlwaysHidden::Dotfiles => tr(
                "Always shows files starting with “.” while keeping system folders like Library hidden. Press ⇧⌘. to show everything.",
            ),
            AlwaysHidden::All => tr(
                "Always shows all hidden files in every folder, including files starting with “.” and Library.",
            ),
        };
        let shelf = |app: &Browser| {
            [
                ("Ask Every Time", ShelfAction::Ask),
                ("Copy", ShelfAction::Copy),
                ("Move", ShelfAction::Move),
            ]
            .map(|(title, action)| {
                choice(
                    tr(title),
                    app.settings.shelf_action == action,
                    move |app, _, cx| app.set(cx, |s| s.shelf_action = action),
                )
            })
            .into()
        };
        let sizes = |app: &Browser| {
            let now = app.settings.folder_sizes();
            [
                ("Off", FolderSizes::Off),
                ("Estimated (fast)", FolderSizes::Estimated),
                ("Exact", FolderSizes::Exact),
            ]
            .map(|(title, value)| {
                choice(tr(title), now == value, move |app, _, cx| {
                    app.set(cx, |s| s.set_folder_sizes(value))
                })
            })
            .into()
        };
        let sizes_note = match s.folder_sizes() {
            FolderSizes::Off => {
                tr("Folders show how many items they have. Get Info (⌘I) calculates exact sizes.")
            }
            FolderSizes::Estimated => tr(
                "Stops early on very large folders (shown with “>”) and skips network and cloud drives.",
            ),
            FolderSizes::Exact => tr(
                "Reads every file inside each folder. May take a while on large folders or ask macOS for access.",
            ),
        };
        let tracked = found_core::access::count();
        let tracked_text = match tracked {
            0 => tr("No items tracked yet"),
            1 => tr("1 item tracked"),
            n => trf("%d items tracked", &[&n]),
        };
        Form::default()
            .section(tr("Display"))
            .toggle(
                "extensions",
                tr("Show file extensions"),
                !s.hide_extensions,
                cx,
                |app, _, cx| app.set(cx, |s| s.hide_extensions = !s.hide_extensions),
            )
            .row(
                tr("Dates:"),
                row().child(menu_button("dates", dates, self, cx)),
            )
            .row(
                tr("Hidden files:"),
                row().child(menu_button("always-hidden", hidden, self, cx)),
            )
            .note(hidden_note)
            .section(tr("Archives"))
            .toggle(
                "archives",
                tr("Open archives like folders"),
                !s.unpack_archives,
                cx,
                |app, _, cx| app.set(cx, |s| s.unpack_archives = !s.unpack_archives),
            )
            .note(tr("Goes inside .zip, .tar and similar files without unpacking them. When off, opening one unpacks it."))
            .section(tr("Shelf"))
            .row(tr("Transfer files:"), row().child(menu_button("shelf-action", shelf, self, cx)))
            .note(tr("Copy keeps the originals. Move removes them from their original location after transfer."))
            .section(tr("Folder Sizes"))
            .row(
                tr("Calculate sizes:"),
                row().child(menu_button("sizes", sizes, self, cx)),
            )
            .note(sizes_note)
            .section(tr("Open History"))
            .when_else(
                tracked > 0,
                |f| {
                    f.status(
                        tr("Activity:"),
                        tracked_text.clone(),
                        tr("Clear"),
                        "Clear Open History",
                        cx,
                    )
                },
                |f| {
                    f.row(
                        tr("Activity:"),
                        div().pt(px(2.)).child(tracked_text.clone()),
                    )
                },
            )
            .note(tr("Used for Recently Opened and Most Opened."))
    }
    /// Everything that can differ for one folder in View Options (⌘J).
    fn view_form(&self, o: Options, b: Options, cx: &mut Cx) -> Form {
        let shown = |app: &Browser| app.settings.get(app.pane().base());
        let sorts = move |app: &Browser| {
            let now = shown(app).sort.0;
            context::SORT
                .map(|name| {
                    let n = FIELDS.iter().position(|f| *f == name).unwrap();
                    choice(tr(name), now == n, move |app, _, cx| {
                        app.change_view(cx, |o| o.sort = (n, n == 0 || n == 4))
                    })
                })
                .into()
        };
        // "Ascending" takes a moment to think about; what comes first does not.
        let directions = move |app: &Browser| {
            let (n, up) = shown(app).sort;
            sort_direction_words(n)
                .map(|(title, value)| {
                    choice(tr(title), up == value, move |app, _, cx| {
                        app.change_view(cx, |o| o.sort.1 = value)
                    })
                })
                .into()
        };
        let modes = ["square.grid.2x2", "list.bullet", "rectangle.split.3x1"];
        let modes = (0..3).map(|i| (MODES[i], modes[i], o.mode == i)).collect();
        let global_all_hidden = self.settings.always_hidden == AlwaysHidden::All;
        let reset_mode = (o.mode != b.mode).then(|| {
            let default_mode = b.mode;
            reset_button(
                "reset-view-mode",
                tr("Reset to default"),
                cx,
                move |app, _, cx| app.change_view(cx, |o| o.mode = default_mode),
            )
        });
        let reset_sort = (o.sort.0 != b.sort.0).then(|| {
            let default_sort = b.sort;
            reset_button(
                "reset-view-sort",
                trf("Reset to %@", &[&tr(FIELDS[default_sort.0])]),
                cx,
                move |app, _, cx| app.change_view(cx, |o| o.sort = default_sort),
            )
        });
        let reset_dir = (o.sort.0 == b.sort.0 && o.sort.1 != b.sort.1).then(|| {
            let default_up = b.sort.1;
            let words = sort_direction_words(b.sort.0);
            let dir_name = words
                .into_iter()
                .find(|(_, v)| *v == default_up)
                .map_or("", |(t, _)| t);
            reset_button(
                "reset-view-dir",
                trf("Reset to %@", &[&tr(dir_name)]),
                cx,
                move |app, _, cx| app.change_view(cx, |o| o.sort.1 = default_up),
            )
        });
        let reset_first = (o.first != b.first).then(|| {
            let default_first = b.first;
            reset_button(
                "reset-view-first",
                tr("Reset to default"),
                cx,
                move |app, _, cx| app.change_view(cx, |o| o.first = default_first),
            )
        });
        let reset_hidden = (!global_all_hidden && o.hidden != b.hidden).then(|| {
            let default_hidden = b.hidden;
            reset_button(
                "reset-view-hidden",
                tr("Reset to default"),
                cx,
                move |app, _, cx| app.change_view(cx, |o| o.hidden = default_hidden),
            )
        });
        let form = Form::compact()
            .row(
                tr("View:"),
                row()
                    .gap(px(6.))
                    .child(segments(modes, cx))
                    .children(reset_mode),
            )
            .gap()
            .row(
                tr("Sort by:"),
                row()
                    .gap(px(6.))
                    .child(menu_button("sort", sorts, self, cx))
                    .children(reset_sort),
            )
            .row(
                tr("Order:"),
                row()
                    .gap(px(6.))
                    .child(menu_button("direction", directions, self, cx))
                    .children(reset_dir),
            )
            .toggle("first", tr("Folders first"), o.first, cx, |app, _, cx| {
                app.change_view(cx, |o| o.first = !o.first)
            })
            .with_reset(reset_first)
            .when_else(
                global_all_hidden,
                |f| f.note(tr("All hidden files are always shown in Settings.")),
                |f| {
                    f.toggle(
                        "hidden",
                        tr("Show hidden files"),
                        o.hidden,
                        cx,
                        |app, _, cx| app.change_view(cx, |o| o.hidden = !o.hidden),
                    )
                    .with_reset(reset_hidden)
                },
            )
            .gap();
        let (slider_label, slider_control) = if o.mode == 0 {
            let reset_size = ((o.size - b.size).abs() > 0.5).then(|| {
                let default_size = b.size;
                let text = format!("{} px", default_size.round() as u32);
                reset_button(
                    "reset-view-icon-size",
                    trf("Reset to %@", &[&text]),
                    cx,
                    move |app, _, cx| app.change_view(cx, |o| o.size = default_size),
                )
            });
            (
                tr("Icon size:"),
                row()
                    .gap(px(6.))
                    .child(self.size_slider("icon-size", o.size, 130., None, cx))
                    .child(
                        div()
                            .w(px(40.))
                            .flex_shrink_0()
                            .text_right()
                            .whitespace_nowrap()
                            .text_size(px(11.))
                            .text_color(theme::look().soft)
                            .child(format!("{} px", o.size.round() as u32)),
                    )
                    .child(div().w(px(20.)).flex_shrink_0().children(reset_size)),
            )
        } else {
            (tr("Zoom:"), self.zoom_control(cx))
        };
        let shown = |o: &Options| {
            let on = o.columns.iter().filter(|c| c.on).map(|c| c.field);
            on.collect::<std::collections::BTreeSet<_>>()
        };
        let reset_columns = (shown(&o) != shown(&b)).then(|| {
            reset_button(
                "reset-columns",
                tr("Reset to default"),
                cx,
                move |app, _, cx| {
                    app.change_view(cx, |o| {
                        for c in &mut o.columns {
                            c.on = b.columns.iter().any(|d| d.field == c.field && d.on)
                        }
                    })
                },
            )
        });
        let form = form
            .row(slider_label, slider_control)
            .section(tr("List Columns"))
            .with_reset(reset_columns);
        column_rows(form, &o.columns, cx)
    }
    fn zoom_control(&self, cx: &mut Cx) -> Div {
        let reset_zoom = ((self.settings.zoom - 1.0).abs() > 0.005).then(|| {
            reset_button(
                "reset-view-zoom",
                trf("Reset to %@", &[&"100%"]),
                cx,
                |app, _, cx| app.set_zoom(1.0, true, cx),
            )
        });
        row()
            .gap(px(6.))
            .child(self.zoom_slider("view-zoom", self.settings.zoom, 130., cx))
            .child(
                div()
                    .w(px(40.))
                    .flex_shrink_0()
                    .text_right()
                    .whitespace_nowrap()
                    .text_size(px(11.))
                    .text_color(theme::look().soft)
                    .child(format!("{}%", (self.settings.zoom * 100.).round() as u32)),
            )
            .child(div().w(px(20.)).flex_shrink_0().children(reset_zoom))
    }
    /// The same for the list of projects, which is always a list and has more
    /// to sort by.
    fn projects_form(&self, cx: &mut Cx) -> Form {
        let list = &self.settings.project_list;
        let sorts = |app: &Browser| {
            let now = app.settings.project_list.sort.map(|(by, _)| by);
            let own = choice(tr(PROJECT_ORDER), now.is_none(), |app, _, cx| {
                app.sort_projects(None, cx)
            });
            let rest = context::SORT_PROJECTS.iter().filter_map(|name| {
                let n = titled(name)?;
                Some(choice(tr(name), now == Some(n), move |app, _, cx| {
                    app.sort_projects(Some((n, begins_low(n))), cx)
                }))
            });
            std::iter::once(own).chain(rest).collect()
        };
        let usual = ProjectList::beside(&Options::default().columns);
        let changed = list.columns != usual.columns || list.names != usual.names;
        let reset_columns = changed.then(|| {
            reset_button("reset-columns", tr("Reset to default"), cx, move |app, _, cx| {
                app.settings.project_list.names = usual.names;
                app.change_columns(cx, |all| {
                    if all.len() == usual.columns.len() {
                        all.copy_from_slice(&usual.columns)
                    }
                })
            })
        });
        let form = Form::compact()
            .row(tr("Sort by:"), row().child(menu_button("sort", sorts, self, cx)))
            .when_some(list.sort, |form, (by, _)| {
                let directions = move |app: &Browser| {
                    let up = app.settings.project_list.sort.is_some_and(|(_, up)| up);
                    let set = move |value| {
                        move |app: &mut Browser, _: &mut Window, cx: &mut Cx| {
                            app.sort_projects(Some((by, value)), cx)
                        }
                    };
                    let words = sort_direction_words(by).into_iter();
                    words.map(|(title, value)| choice(tr(title), up == value, set(value))).collect()
                };
                let button = menu_button("direction", directions, self, cx);
                form.row(tr("Order:"), row().child(button))
            })
            .gap()
            .row(tr("Zoom:"), self.zoom_control(cx))
            .section(tr("List Columns"))
            .with_reset(reset_columns);
        column_rows(form, &list.columns, cx)
    }
    /// How one folder is shown. What is changed here holds for this folder,
    /// also when changing the view elsewhere means all folders.
    pub fn view_options(&self, w: &Window, cx: &mut Cx) -> Stateful<Div> {
        if self.lists_projects() {
            let form = self.projects_form(cx);
            let own = tr("Has its own settings");
            return self.options_card(tr("Projects"), own, w).child(form);
        }
        let folder = self.pane().base();
        let s = &self.settings;
        let inside = s.applies_inside(folder);
        let others = s.exceptions(folder);
        let source = s.source(folder);
        let o = s.get(folder);
        let b = s.baseline(folder);
        let form = self
            .view_form(o, b, cx)
            .gap()
            .toggle(
                "inside",
                tr("Also apply to folders inside"),
                inside,
                cx,
                |app, _, cx| app.option("Apply Inside", cx),
            )
            .when(inside && others > 0, |f| {
                let text = if others == 1 {
                    tr("1 folder inside keeps its own")
                } else {
                    trf("%d folders inside keep their own", &[&others])
                };
                f.status(
                    String::new(),
                    text,
                    tr("Apply to All"),
                    "Replace Inside",
                    cx,
                )
            });
        let wide = |title: &str, cmd, on: bool, cx: &mut Cx| {
            if on {
                button(tr(title), cmd, cx)
            } else {
                view::disabled_button(tr(title), cmd)
            }
            .flex_1()
            .px(px(6.))
            .text_size(px(12.))
        };
        self.options_card(paths::shown(folder), source.words(), w)
            .child(form)
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(8.))
                    .child(wide(
                        "Use for All Folders",
                        "Use as Default",
                        o != s.base,
                        cx,
                    ))
                    .child(wide(
                        "Reset This Folder",
                        "Use Global",
                        source != Source::Global,
                        cx,
                    )),
            )
    }
    fn options_card(&self, title: String, about: String, w: &Window) -> Stateful<Div> {
        let t = theme::look();
        // It leaves the toolbar alone. In a low window it scrolls, so its
        // title stays in reach.
        let taken = self.view_options_offset(w)
            + if theme::look().theme.bar.top {
                8.
            } else {
                self.top() + 4.
            };
        let most = (w.viewport_size().height - px(taken)).max(px(120.));
        col()
            .id("view-options-panel")
            .max_h(most)
            .overflow_y_scroll()
            .w(px(390.))
            .p(px(18.))
            .gap(px(14.))
            .rounded(theme::round(12.))
            .bg(t.panel)
            .text_color(t.ink)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .occlude()
            .child(
                col()
                    .child(
                        div()
                            .truncate()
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
    }
    /// The system's own dialog, for folders that are not on show.
    pub fn choose_folders(
        &mut self,
        several: bool,
        w: &Window,
        cx: &mut Cx,
        then: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Cx) + 'static,
    ) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: several,
            prompt: Some(tr(if several { "Add" } else { "Choose" }).into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await {
                this.update(cx, |app, cx| then(app, paths, cx)).ok();
            }
        })
        .detach()
    }
    /// Commands while settings are in front. What is about files or a window
    /// with files goes to the one last used.
    pub fn run_in_settings(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) {
        if self.update_command(cmd, w, cx)
            || self.routine_command(cmd, w, cx)
            || self.about_command(cmd, w, cx)
            || self.finder_command(cmd, cx)
        {
            return;
        }
        match cmd {
            "Developer Apps"
            | "Developer Folders"
            | "Show Hidden Projects"
            | "Add Scan Folder"
            | "Git Apply"
                if self.page == Some("Git") =>
            {
                self.project_action(cmd, w, cx);
            }
            "Ask to Reset" | "Reset Sidebar" if self.page == Some("Sidebar") => {
                self.leave_field(w, cx);
                self.customize(cmd, w, cx);
            }
            "Reset Shortcuts" if self.page == Some("Shortcuts") => {
                self.reset_all_shortcuts(cx);
            }
            "Replace Shortcut" if self.page == Some("Shortcuts") => {
                self.resolve_shortcut_conflict(cx);
            }
            "Cancel Shortcut Conflict" if self.page == Some("Shortcuts") => {
                self.hotkeys.cancel();
            }
            "Undo" | "Redo" if self.page == Some("Sidebar") => {
                self.leave_field(w, cx);
                if cx
                    .global::<jobs::Jobs>()
                    .layout_edit("Edit Sidebar", cmd == "Redo")
                {
                    self.undo(cmd == "Redo", cx)
                }
            }
            "Dismiss" => self.dismiss(w, cx),
            "Close" => w.remove_window(),
            "Welcome to Found" => cx.defer(|cx| intro::open(None, cx)),
            "Minimize" => w.minimize_window(),
            "Zoom" => w.zoom_window(),
            "Hide Found" => cx.hide(),
            "Hide Others" => cx.hide_other_apps(),
            "Show All" => cx.unhide_other_apps(),
            "Quit Found" => menu::quit(cx),
            "About Found" => self.show_page(about::PAGE, w, cx),
            "Always Show Tab Bar" => self.set(cx, Settings::toggle_tab_bar),
            "Show Path Bar" => self.set(cx, |s| s.touches.no_bar ^= true),
            "Save Theme" => self.prompt("Save Theme", String::new(), w, cx),
            "Apply Theme Edit" if self.theme_prompt_open() => self.accept_theme(w, cx),
            "Use Theme’s Own" => self.set(cx, |s| s.touches = Default::default()),
            "New Window" => {
                let start = self.settings.first_folder();
                launch(Tabs::new(start), cx)
            }
            _ if self.theme_command(cmd, cx) => {}
            _ if MODES.contains(&cmd) => self.option(cmd, cx),
            "Forget All" | "Show Folder Sizes" | "Clear Open History" => self.option(cmd, cx),
            "Edit Sidebar" => {
                self.leave_field(w, cx);
                if !self.panel.is_empty() {
                    self.dismiss(w, cx);
                }
                self.hotkeys.cancel();
                self.active_slider = None;
                self.page = Some("Sidebar");
                w.set_window_title(&tr("Sidebar"));
            }
            "Customize Toolbar" | "Reset Toolbar" => cx.defer(move |cx| {
                let windows = cx.window_stack().unwrap_or_else(|| cx.windows());
                for w in windows.into_iter().filter_map(|w| w.downcast::<Browser>()) {
                    let done = w.update(cx, |app, w, cx| {
                        if app.page.is_none() {
                            w.activate_window();
                            app.run(cmd, w, cx)
                        }
                        app.page.is_none()
                    });
                    if done.is_ok_and(|done| done) {
                        break;
                    }
                }
            }),
            _ => {}
        }
        cx.notify()
    }
    /// One window for all settings. Asked for again, it comes to the front.
    pub fn open_settings(page: &'static str, cx: &mut App) {
        let open = cx.global::<session::Windows>().settings;
        if let Some(open) = open.and_then(|w| w.downcast::<Browser>())
            && open
                .update(cx, |app, w, cx| {
                    if page != "General" && app.page != Some(page) {
                        app.leave_field(w, cx);
                        if !app.panel.is_empty() {
                            app.dismiss(w, cx);
                        }
                        app.hotkeys.cancel();
                        app.active_slider = None;
                        app.page = Some(page);
                        if page == "Shortcuts" {
                            app.prepare_shortcuts_page(cx);
                        }
                        w.set_window_title(&tr(page));
                        cx.notify();
                    }
                    w.activate_window()
                })
                .is_ok()
        {
            return;
        }
        if cx.global::<session::Windows>().opening_settings {
            return;
        }
        cx.global_mut::<session::Windows>().opening_settings = true;
        let bounds = Bounds::centered(None, WINDOW.map(px), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(tr(page).into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(12.), px(10.))),
            }),
            app_owns_titlebar_drag: true,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let opened = cx.open_window(options, |w, cx| {
            let win = cx.global_mut::<session::Windows>();
            win.settings = Some(w.window_handle());
            win.opening_settings = false;
            cx.new(|cx| Browser::with_page(Tabs::new(home()), Some(page), w, cx))
        });
        cx.spawn(async move |cx| {
            let res = opened.await;
            cx.update(|cx| {
                let win = cx.global_mut::<session::Windows>();
                win.opening_settings = false;
                if let Ok(handle) = res {
                    win.settings = Some(handle.into());
                }
            })
        })
        .detach()
    }
}
