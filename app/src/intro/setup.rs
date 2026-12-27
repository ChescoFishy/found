//! The last three steps: how Found looks, how it shows folders, and being let
//! in by macOS. Everything chosen holds at once and can be seen right there.
use super::*;
use settings::{AlwaysHidden, FolderSizes, MODES};

impl Browser {
    pub(super) fn theme_step(&mut self, t: f32, cx: &mut Cx) -> Div {
        let folder = self.sample_folder(16., cx);
        let tiles = theme::listed().enumerate().map(|(i, (id, theme))| {
            let on = self.settings.theme == id;
            let name = theme.name;
            // They arrive one after the other, from the top left.
            let since = 0.08 + 0.035 * i as f32;
            let part = land(span(t, since, since + 0.4));
            let (x, y) = ((i % 3) as f32 * 151., (i / 3) as f32 * 104.);
            at(x, y + 14. * (1. - part), 140., 98.)
                .id(("look", id))
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .opacity(part)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.))
                .child(
                    div()
                        .p(px(2.))
                        .rounded(px(10.))
                        .border_2()
                        .border_color(if on { rgb(EMBER) } else { rgba(0) })
                        .hover(move |s| if on { s } else { s.border_color(chalk(0.35)) })
                        .child(theme::miniature(id, self.settings.touches, folder.as_ref())),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(chalk(if on { 1. } else { 0.72 }))
                        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(name),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.set(cx, |s| s.theme = id);
                }))
        });
        let tiles: Vec<_> = tiles.collect();
        let idea = theme::look().theme.idea;
        div()
            .size_full()
            .child(
                column(tr("Pick a look"))
                    .child(words(tr(
                        "A theme changes folders, type and spacing, not only colors. Each one has a light and a dark side and follows your Mac.",
                    )))
                    .child(theme::arrive(
                        div()
                            .pt(px(10.))
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(chalk(0.94))
                            .child(tr(idea)),
                        ("idea", self.settings.theme),
                        point(0., 4.),
                        200,
                    )),
            )
            .child(
                stage()
                    .top(px(64.))
                    .id("looks")
                    .role(Role::RadioGroup)
                    .aria_label(tr("Themes"))
                    .children(tiles),
            )
    }
    pub(super) fn folders_step(&mut self, t: f32, cx: &mut Cx) -> Div {
        let mode = self.settings.base.mode;
        let icons = ["square.grid.2x2", "list.bullet", "rectangle.split.3x1"];
        let modes = row()
            .p(px(3.))
            .gap(px(3.))
            .rounded(px(10.))
            .bg(chalk(0.09))
            .children((0..3).map(|i| {
                let on = mode == i;
                let ink = if on { rgb(0x1D1D22) } else { chalk(0.85) };
                row()
                    .id(MODES[i])
                    .role(Role::RadioButton)
                    .aria_label(tr(MODES[i]))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .flex_1()
                    .h(px(30.))
                    .justify_center()
                    .rounded(px(7.))
                    .when_else(on, |d| d.bg(rgb(PAPER)), |d| d.hover(|s| s.bg(chalk(0.1))))
                    .child(symbol(icons[i], 14., ink))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.change_view(cx, |o| o.mode = i);
                        cx.notify()
                    }))
            }));
        let s = &self.settings;
        let (sizes, hidden, endings) = (
            s.folder_sizes() != FolderSizes::Off,
            s.hidden_mode() == AlwaysHidden::All,
            !s.hide_extensions,
        );
        let start = self
            .start_choices()
            .into_iter()
            .find(|c| c.on)
            .map(|c| c.title)
            .unwrap_or_default();
        let options = col()
            .pt(px(4.))
            .gap(px(2.))
            .child(
                toggle("sizes", tr("Show folder sizes in lists"), sizes).on_click(cx.listener(
                    move |app, _, _, cx| {
                        app.set(cx, |s| {
                            s.set_folder_sizes(if sizes {
                                FolderSizes::Off
                            } else {
                                FolderSizes::Estimated
                            })
                        })
                    },
                )),
            )
            .child(
                toggle("endings", tr("Show file extensions"), endings).on_click(
                    cx.listener(move |app, _, _, cx| app.set(cx, |s| s.hide_extensions = endings)),
                ),
            )
            .child(
                toggle("unseen", tr("Show hidden files"), hidden).on_click(cx.listener(
                    move |app, _, _, cx| {
                        app.set(cx, |s| {
                            s.set_hidden_mode(if hidden {
                                AlwaysHidden::Off
                            } else {
                                AlwaysHidden::All
                            })
                        })
                    },
                )),
            )
            .child(
                option(tr("New windows open:"))
                    .id("first")
                    .role(Role::ComboBox)
                    .aria_label(start.clone())
                    .hover(|s| s.bg(chalk(0.07)))
                    .child(
                        row()
                            .gap(px(6.))
                            .flex_shrink_0()
                            .text_color(chalk(0.94))
                            .child(start)
                            .child(symbol("chevron.up.chevron.down", 9., chalk(0.72))),
                    )
                    .on_click(cx.listener(|app, _, w, cx| {
                        let mut m = context::Choices::default();
                        for c in app.start_choices() {
                            m.line(c.title, true, Some(c.on), None, c.set);
                        }
                        m.open(w, cx)
                    })),
            );
        let part = land(span(t, 0.1, 0.5));
        let sample = self.sample_window(cx);
        div()
            .size_full()
            .child(
                column(tr("Set up your folders"))
                    .gap(px(16.))
                    .child(modes)
                    .child(options)
                    .child(note(tr("Everything here is also in Settings (⌘,)."))),
            )
            .child(
                stage()
                    .top(px(STAGE.origin.y + 18. + 16. * (1. - part)))
                    .opacity(part)
                    .child(sample),
            )
    }
    /// A window that shows what the choices next to it do.
    fn sample_window(&mut self, cx: &mut Cx) -> Div {
        let mode = self.settings.base.mode;
        let sizes = self.settings.sizes;
        let endings = !self.settings.hide_extensions;
        let hidden = self.settings.hidden_mode() == AlwaysHidden::All;
        let big = self.folders(58., cx);
        let little = self.folders(20., cx);
        let t = theme::look();
        struct File {
            name: String,
            ending: &'static str,
            size: &'static str,
            /// A folder; what is in it counts only if asked for.
            dir: bool,
            unseen: bool,
        }
        let make = |name: String, ending, size, dir, unseen| File {
            name,
            ending,
            size,
            dir,
            unseen,
        };
        let files: Vec<_> = [
            make(tr("Invoices"), "", "48 MB", true, false),
            make(tr("Photos"), "", "12.6 GB", true, false),
            make(".config".into(), "", "2 MB", true, true),
            make(tr("Newsletter"), ".pdf", "3.1 MB", false, false),
            make(tr("Budget"), ".xlsx", "84 KB", false, false),
            make(".env".into(), "", "1 KB", false, true),
            make(tr("Presentation"), ".key", "22 MB", false, false),
        ]
        .into_iter()
        .filter(|f| hidden || !f.unseen)
        .collect();
        let full = |f: &File| {
            if endings {
                format!("{}{}", f.name, f.ending)
            } else {
                f.name.clone()
            }
        };
        let faded = |f: &File| if f.unseen { 0.55 } else { 1. };
        let small = |f: &File| {
            div()
                .w(px(22.))
                .flex()
                .flex_shrink_0()
                .justify_center()
                .child(if f.dir {
                    little.show()
                } else {
                    page(14., f.ending == ".pdf").into_any_element()
                })
        };
        let line = |f: &File, on: bool| {
            row()
                .relative()
                .h(px(30.))
                .px(px(10.))
                .gap(px(8.))
                .rounded(px(7.))
                .text_size(px(12.5))
                .when(on, |d| d.bg(t.selection).text_color(t.chosen))
                .child(small(f).opacity(faded(f)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .opacity(faded(f))
                        .child(full(f)),
                )
        };
        let body = match mode {
            0 => div()
                .flex()
                .flex_wrap()
                .p(px(14.))
                .children(files.iter().map(|f| {
                    col()
                        .w(px(105.))
                        .h(px(104.))
                        .items_center()
                        .gap(px(6.))
                        .opacity(faded(f))
                        .child(
                            div()
                                .h(px(60.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(if f.dir {
                                    big.show()
                                } else {
                                    page(40., f.ending == ".pdf").into_any_element()
                                }),
                        )
                        .child(div().text_size(px(12.)).child(full(f)))
                })),
            1 => col()
                .p(px(8.))
                .children(files.iter().enumerate().map(|(i, f)| {
                    let on = f.ending == ".pdf";
                    line(f, on)
                        .when(i % 2 == 1 && !on, |d| d.bg(t.hover))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(if on { t.chosen_soft } else { t.soft })
                                .child(if f.dir && !sizes { "–" } else { f.size }),
                        )
                })),
            _ => row().size_full().items_start().children((0..2).map(|side| {
                let within: Vec<_> = if side == 0 {
                    files
                        .iter()
                        .map(|f| line(f, f.dir && f.size == "48 MB"))
                        .collect()
                } else {
                    ["2024", "2025", "2026"]
                        .map(|year| line(&make(year.into(), "", "", true, false), false))
                        .into()
                };
                col()
                    .w(px(224.))
                    .h_full()
                    .p(px(8.))
                    .when(side == 0, |d| d.border_r_1().border_color(t.line))
                    .children(within)
            })),
        };
        let kind = (mode, sizes, endings, hidden);
        let key = format!("{kind:?}");
        let frame = at(0., 0., 450., 330.);
        frame
            .rounded(px(12.))
            .overflow_hidden()
            .bg(theme::over(t.list, t.panel))
            .border_1()
            .border_color(t.line)
            .shadow_2xl()
            .text_color(t.ink)
            .font_family(t.theme.family)
            .child(
                row()
                    .relative()
                    .h(px(34.))
                    .rounded_t(px(11.))
                    .justify_center()
                    .bg(theme::over(t.bar, t.panel))
                    .border_b_1()
                    .border_color(t.line)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Documents"))
                    .child(
                        row()
                            .absolute()
                            .left(px(12.))
                            .top(px(12.))
                            .gap(px(6.))
                            .children(
                                [0xFF5F57, 0xFEBC2E, 0x28C840]
                                    .map(|c| div().size(px(10.)).rounded_full().bg(rgb(c))),
                            ),
                    ),
            )
            .child(div().h(px(294.)).child(theme::arrive(
                body,
                SharedString::from(key),
                point(0., 3.),
                180,
            )))
    }
    pub(super) fn access_step(&mut self, t: f32, cx: &mut Cx) -> Div {
        let open = self.intro.access == Some(true);
        let explain = if open {
            tr("Full Disk Access is on. Found can open every folder without asking again.")
        } else {
            tr(
                "macOS guards the desktop, documents, downloads and more. With Full Disk Access you allow it once, not folder by folder.",
            )
        };
        let steps = [
            "Open the list with the button.",
            "Turn on Found.",
            "Choose Quit & Reopen. You come back right here.",
        ];
        let list = col()
            .gap(px(8.))
            .children(steps.into_iter().enumerate().map(|(i, text)| {
                row()
                    .items_start()
                    .gap(px(10.))
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .child(
                        div()
                            .w(px(12.))
                            .flex_shrink_0()
                            .text_color(chalk(0.72))
                            .child((i + 1).to_string()),
                    )
                    .child(div().flex_1().min_w_0().child(tr(text)))
            }));
        let words = column(tr(if open {
            "Found is let in"
        } else {
            "Let Found in"
        }))
        .child(words(explain))
        .when(!open, |d| {
            d.child(list.pt(px(4.)))
                .child(
                    row().pt(px(6.)).child(
                        pill("privacy", tr("Open Privacy Settings…"), false)
                            .bg(chalk(0.13))
                            .on_click(|_, _, _| platform::full_access_settings()),
                    ),
                )
                .child(note(tr(
                    "You can skip this. macOS then asks the first time you open each of those folders.",
                )))
        });
        div()
            .size_full()
            .child(words)
            .child(stage().child(self.access_picture(t, open, cx)))
    }
    /// The switch to look for, being turned on, and the folders behind it.
    fn access_picture(&mut self, t: f32, open: bool, cx: &mut Cx) -> Div {
        // Until it is on for real this only shows how it is done.
        let on = if open { 1. } else { glide(span(t, 0.9, 1.15)) };
        let folder = self.folders(76., cx);
        let names = ["Desktop", "Documents", "Downloads"];
        let look = theme::look();
        let folders = names.into_iter().enumerate().map(|(i, name)| {
            let n = i as f32;
            let part = land(span(t, 0.05 + 0.08 * n, 0.45 + 0.08 * n));
            let lock = if on > 0.5 {
                "lock.open.fill"
            } else {
                "lock.fill"
            };
            at(20. + 143. * n, 40. + 12. * (1. - part), 124., 120.)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .opacity(part)
                .child(
                    div()
                        .relative()
                        .opacity(lerp(0.55, 1., on))
                        .child(folder.show()),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(chalk(0.86))
                        .child(tr(name)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(76.))
                        .top(px(50.))
                        .size(px(26.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(if on > 0.5 { 0x2F9E57 } else { 0x55566A }))
                        .child(symbol(lock, 12., rgb(0xFFFFFF))),
                )
        });
        let part = land(span(t, 0.25, 0.65));
        let card = at(45., 218. + 14. * (1. - part), 360., 60.)
            .rounded(px(14.))
            .bg(look.panel)
            .text_color(look.ink)
            .border_1()
            .border_color(look.line)
            .shadow_lg()
            .opacity(part)
            .flex()
            .items_center()
            .px(px(16.))
            .gap(px(12.))
            .child(
                div()
                    .relative()
                    .size(px(32.))
                    .rounded(px(8.))
                    .bg(ground())
                    .child(
                        Emblem {
                            center: point(16., 17.),
                            scale: 0.036,
                            ..Emblem::opening(OPENED, point(0., 0.), 1.)
                        }
                        .show(),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .child("Found"),
            )
            .child(switch(on, look.pressed));
        let come = glide(span(t, 0.35, 0.85));
        div()
            .size_full()
            .children(folders)
            .child(card)
            .when(!open, |d| {
                d.child(
                    pointer(lerp(330., 376., come), lerp(330., 252., come))
                        .opacity(span(t, 0.35, 0.5)),
                )
            })
    }
    /// Look again every second for as long as this step is on.
    pub(super) fn watch_access(&mut self, cx: &mut Cx) {
        self.intro.watch = Some(cx.spawn(async move |this, cx| {
            loop {
                let look = cx
                    .background_executor()
                    .spawn(async { platform::has_full_access() });
                let open = look.await;
                let more = this.update(cx, |app, cx| {
                    if app.intro.access.replace(open) != Some(open) {
                        cx.notify()
                    }
                });
                if more.is_err() || open {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await
            }
        }))
    }
}
fn words(text: String) -> Div {
    div()
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(chalk(0.76))
        .child(text)
}
fn note(text: String) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(chalk(0.68))
        .child(text)
}
/// A line of the setup: its name at the left, room for a control at the right.
fn option(title: String) -> Div {
    row()
        .h(px(36.))
        .mx(px(-10.))
        .px(px(10.))
        .gap(px(10.))
        .rounded(px(8.))
        .text_size(px(13.5))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(title.trim_end_matches(':').to_owned()),
        )
}
fn toggle(id: &'static str, title: String, on: bool) -> Stateful<Div> {
    #[derive(IntoElement)]
    struct Moving(bool);
    impl RenderOnce for Moving {
        fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
            switch(
                theme::distance("intro-switch", f32::from(self.0), w),
                chalk(0.2),
            )
        }
    }
    option(title.clone())
        .child(Moving(on))
        .id(id)
        .role(Role::CheckBox)
        .aria_label(title)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .hover(|s| s.bg(chalk(0.07)))
}
fn switch(on: f32, off: Rgba) -> Div {
    div()
        .relative()
        .flex_shrink_0()
        .w(px(36.))
        .h(px(20.))
        .rounded_full()
        .bg(off)
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .bg(rgb(0x2F9E57))
                .opacity(on),
        )
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(px(lerp(2., 14., on)))
                .w(px(20.))
                .h(px(16.))
                .rounded_full()
                .bg(rgb(0xFFFFFF))
                .shadow_sm(),
        )
}
