//! What there is to set: five pages in a window of their own, and the view
//! options of one folder over its bar.
use super::*;
use locale::trf;
use view::{button, col, row, symbol};

pub const PAGES: [(&str, &str); 5] = [
    ("General", "gearshape"),
    ("Views", "square.grid.2x2"),
    ("Files", "doc"),
    ("Sidebar", "sidebar.leading"),
    ("Themes", "paintpalette"),
];
const LABEL: f32 = 190.;

impl Browser {
    /// Change one of the settings that hold everywhere.
    fn set(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings);
        self.save(cx);
        cx.notify()
    }
    pub fn settings_window(&self, page: &'static str, cx: &mut Cx) -> AnyElement {
        let t = theme::look();
        let tabs = PAGES.map(|(name, icon)| {
            let on = name == page;
            let color = if on { t.accent } else { t.soft };
            col()
                .id(name)
                .role(Role::Tab)
                .aria_label(tr(name))
                .aria_selected(on)
                .items_center()
                .justify_center()
                .gap(px(3.))
                .min_w(px(66.))
                .h(px(48.))
                .px(px(6.))
                .rounded(px(8.))
                .when(on, |d| d.bg(t.pressed))
                .hover(move |s| s.bg(t.hover))
                .text_size(px(11.))
                .text_color(color)
                .child(symbol(icon, 17., color))
                .child(tr(name))
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.page = Some(name);
                    w.set_window_title(&tr(name));
                    cx.notify()
                }))
        });
        let body = match page {
            "General" => self.general(cx).into_any_element(),
            "Views" => self
                .view_form(LABEL, self.settings.base, cx)
                .gap()
                .note(tr("For all folders without their own settings."))
                .into_any_element(),
            "Files" => self.files_page(cx).into_any_element(),
            "Sidebar" => self.sidebar_page(cx).into_any_element(),
            _ => self.theme_picker(cx).into_any_element(),
        };
        col()
            .size_full()
            .bg(t.panel)
            .child(
                div()
                    .h(px(30.))
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .window_control_area(WindowControlArea::Drag)
                    .child(tr(page)),
            )
            .child(
                row()
                    .id("pages")
                    .role(Role::TabList)
                    .justify_center()
                    .gap(px(4.))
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
                    .px(px(26.))
                    .py(px(20.))
                    .child(body),
            )
            .into_any_element()
    }
    fn general(&self, cx: &mut Cx) -> Form {
        let s = &self.settings;
        let start = |app: &Browser| {
            let home = home();
            let now = app.settings.start.clone();
            let mut folders = vec![
                (tr("The last folder used"), None),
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
        };
        let tabs = |app: &Browser| {
            let fresh = app.settings.fresh_tabs;
            [
                ("The folder on show", false),
                ("The same as new windows", true),
            ]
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
        let own = s.own_views();
        Form::new(LABEL)
            .row(
                tr("New windows open:"),
                row().child(menu_button("start", start, self, cx)),
            )
            .row(
                tr("New tabs open:"),
                row().child(menu_button("tabs", tabs, self, cx)),
            )
            .row(
                tr("At launch:"),
                checkbox(
                    "restore",
                    tr("Reopen windows and tabs from last time"),
                    !s.no_restore,
                    cx,
                    |app, _, cx| {
                        app.set(cx, |s| s.no_restore = !s.no_restore);
                        session::Windows::save_all(cx)
                    },
                ),
            )
            .row(
                tr("Tabs:"),
                checkbox(
                    "tab-bar",
                    tr("Always show the tab bar"),
                    !s.hide_tabs,
                    cx,
                    |app, _, cx| app.set(cx, |s| s.hide_tabs = !s.hide_tabs),
                ),
            )
            .gap()
            .row(
                tr("When you change the view:"),
                row().child(menu_button("changes", changes, self, cx)),
            )
            .note(tr(
                "Folders with their own settings always keep them. Press ⌘J in a folder to see and change them.",
            ))
            .when(own > 0, |f| {
                let text = if own == 1 {
                    tr("1 folder has its own settings")
                } else {
                    trf("%d folders have their own settings", &[&own])
                };
                f.status(String::new(), text, tr("Forget All"), "Forget All", cx)
            })
            .gap()
            .row(
                tr("Motion:"),
                checkbox("motion", tr("Animate changes"), !s.still, cx, |app, _, cx| {
                    app.set(cx, |s| s.still = !s.still)
                }),
            )
            .status(
                tr("Toolbar:"),
                tr("Buttons, order and labels"),
                tr("Customize…"),
                "Customize Toolbar…",
                cx,
            )
    }
    fn sidebar_page(&self, cx: &mut Cx) -> Form {
        Form::new(LABEL)
            .row(tr("Icon size:"), row().child(self.size_button(cx)))
            .row(tr("Most Used:"), row().child(self.used_button(cx)))
            .status(
                tr("Sections and folders:"),
                String::new(),
                tr("Edit Sidebar…"),
                "Edit Sidebar…",
                cx,
            )
            .note(tr(
                "You can also right-click anything in the sidebar, or drag it to another place.",
            ))
    }
    fn files_page(&self, cx: &mut Cx) -> Form {
        let s = &self.settings;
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
        Form::new(LABEL)
            .row(
                tr("Row height:"),
                row().child(menu_button("density", rows, self, cx)),
            )
            .row(
                tr("Dates:"),
                row().child(menu_button("dates", dates, self, cx)),
            )
            .gap()
            .row(
                tr("Names:"),
                checkbox(
                    "extensions",
                    tr("Show name extensions"),
                    !s.hide_extensions,
                    cx,
                    |app, _, cx| app.set(cx, |s| s.hide_extensions = !s.hide_extensions),
                ),
            )
            .row(
                tr("Sizes:"),
                checkbox("sizes", tr("Show folder sizes"), s.sizes, cx, |app, w, cx| {
                    app.run("Show Folder Sizes", w, cx)
                }),
            )
            .note(tr(
                "Adding up a folder reads everything in it. macOS may ask for access to some of your folders.",
            ))
    }
    /// Everything that can differ between folders, for all of them or for one.
    fn view_form(&self, label: f32, o: Options, cx: &mut Cx) -> Form {
        let page = self.page.is_some();
        let shown = move |app: &Browser| {
            if page {
                app.settings.base
            } else {
                app.settings.get(app.pane().base())
            }
        };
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
            let words = match n {
                0 | 4 => [("A to Z", true), ("Z to A", false)],
                3 => [("Largest first", false), ("Smallest first", true)],
                _ => [("Newest first", false), ("Oldest first", true)],
            };
            words
                .map(|(title, value)| {
                    choice(tr(title), up == value, move |app, _, cx| {
                        app.change_view(cx, |o| o.sort.1 = value)
                    })
                })
                .into()
        };
        let modes = ["square.grid.2x2", "list.bullet", "rectangle.split.3x1"];
        let modes = (0..3).map(|i| (MODES[i], modes[i], o.mode == i)).collect();
        let mut form = Form::new(label)
            .row(tr("View:"), segments(modes, cx))
            .gap()
            .row(
                tr("Sort by:"),
                row().child(menu_button("sort", sorts, self, cx)),
            )
            .row(
                "",
                row().child(menu_button("direction", directions, self, cx)),
            )
            .row(
                "",
                checkbox("first", tr("Folders first"), o.first, cx, |app, _, cx| {
                    app.change_view(cx, |o| o.first = !o.first)
                }),
            )
            .row(
                "",
                checkbox(
                    "hidden",
                    tr("Show hidden files"),
                    o.hidden,
                    cx,
                    |app, _, cx| app.change_view(cx, |o| o.hidden = !o.hidden),
                ),
            )
            .gap()
            .row(
                tr("Icon size:"),
                row()
                    .gap(px(8.))
                    .child(self.step_button("minus", -1., cx))
                    .child(
                        div()
                            .w(px(28.))
                            .text_center()
                            .child(format!("{:.0}", o.size)),
                    )
                    .child(self.step_button("plus", 1., cx)),
            );
        for field in 1..5 {
            let on = o.columns.iter().any(|c| c.field == field && c.on);
            let ids = ["", "modified", "created", "size", "kind"];
            let label = if field == 1 {
                tr("List columns:")
            } else {
                String::new()
            };
            form = form.row(
                label,
                checkbox(ids[field], tr(FIELDS[field]), on, cx, move |app, _, cx| {
                    app.change_view(cx, |o| o.toggle(field))
                }),
            )
        }
        form
    }
    fn step_button(&self, icon: &'static str, way: f32, cx: &mut Cx) -> Stateful<Div> {
        let t = theme::look();
        row()
            .id(icon)
            .role(Role::Button)
            .aria_label(tr(if way > 0. {
                "Larger Icons"
            } else {
                "Smaller Icons"
            }))
            .justify_center()
            .size(px(22.))
            .rounded(px(6.))
            .bg(t.button)
            .hover(move |s| s.bg(t.pressed))
            .child(symbol(icon, 11., t.ink))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.change_view(cx, |o| o.size = (o.size + way * 8.).clamp(40., 200.));
                cx.notify()
            }))
    }
    /// How one folder is shown. What is changed here holds for this folder,
    /// also when changing the view elsewhere means all folders.
    pub fn view_options(&self, cx: &mut Cx) -> Div {
        let t = theme::look();
        let folder = self.pane().base();
        let s = &self.settings;
        let inside = s.applies_inside(folder);
        let others = s.exceptions(folder);
        let source = s.source(folder);
        let o = s.get(folder);
        let form = self
            .view_form(110., o, cx)
            .gap()
            .row(
                "",
                checkbox(
                    "inside",
                    tr("Also apply to folders inside"),
                    inside,
                    cx,
                    |app, _, cx| app.option("Apply Inside", cx),
                ),
            )
            .when(inside && others > 0, |f| {
                let text = if others == 1 {
                    tr("1 folder inside keeps its own")
                } else {
                    trf("%d folders inside keep their own", &[&others])
                };
                f.status(String::new(), text, tr("Replace"), "Replace Inside", cx)
            });
        let wide = |title: &str, cmd, on: bool, cx: &mut Cx| {
            button(tr(title), cmd, cx)
                .w_full()
                .when(!on, |d| d.opacity(0.4))
        };
        col()
            .w(px(350.))
            .p(px(18.))
            .gap(px(14.))
            .rounded(px(12.))
            .bg(t.panel)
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
                            .child(paths::shown(folder)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(t.soft)
                            .child(source.words()),
                    ),
            )
            .child(form)
            .child(
                col()
                    .gap(px(6.))
                    .child(wide(
                        "Use as Default for All Folders",
                        "Use as Default",
                        o != s.base,
                        cx,
                    ))
                    .child(wide(
                        "Back to Global Settings",
                        "Use Global",
                        source != Source::Global,
                        cx,
                    )),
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
        match cmd {
            "Dismiss" => self.dismiss(w, cx),
            "Close" => w.remove_window(),
            "Minimize" => w.minimize_window(),
            "Zoom" => w.zoom_window(),
            "Hide Found" => cx.hide(),
            "Hide Others" => cx.hide_other_apps(),
            "Show All" => cx.unhide_other_apps(),
            "Quit Found" => menu::quit(cx),
            "About Found" => self.panel = cmd,
            "Always Show Tab Bar" => self.set(cx, |s| s.hide_tabs = !s.hide_tabs),
            "New Window" => {
                let start = self.settings.start.clone().unwrap_or_else(home);
                launch(Tabs::new(start), cx)
            }
            _ if let Some(theme) = theme::index(cmd) => self.set(cx, |s| s.theme = theme),
            _ if MODES.contains(&cmd) => self.option(cmd, cx),
            "Forget All" | "Show Folder Sizes" => self.option(cmd, cx),
            "Edit Sidebar" | "Customize Toolbar" | "Reset Toolbar" => cx.defer(move |cx| {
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
        if let Some(open) = open
            && open.update(cx, |_, w, _| w.activate_window()).is_ok()
        {
            return;
        }
        let bounds = Bounds::centered(None, size(px(620.), px(520.)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(tr(page).into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(12.), px(10.))),
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(540.), px(380.))),
            ..Default::default()
        };
        let opened = cx.open_window(options, |w, cx| {
            cx.new(|cx| Browser::with_page(Tabs::new(home()), Some(page), w, cx))
        });
        cx.spawn(async move |cx| {
            if let Ok(handle) = opened.await {
                cx.update(|cx| cx.global_mut::<session::Windows>().settings = Some(handle.into()))
            }
        })
        .detach()
    }
}
