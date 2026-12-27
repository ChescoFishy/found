//! Small windows in each theme's own colors, to choose one by looking.
use super::*;
use view::{col, row};

/// Four in a row of the settings window.
const WIDTH: f32 = 135.;

impl Browser {
    pub fn theme_picker(&mut self, cx: &mut Cx) -> Div {
        let folder = self.sample_folder(16., cx);
        let shown = look();
        let touches = self.settings.touches;
        let tiles = listed().map(|(id, _)| {
            let t = get_with_contrast(id, shown.dark, shown.contrast, touches);
            let name = t.theme.name;
            let on = self.settings.theme == id;
            col()
                .id(("theme", id))
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .w(px(WIDTH))
                .gap(px(5.))
                .items_center()
                .child(
                    div()
                        .p(px(2.))
                        .rounded(px(10.))
                        .border_2()
                        .border_color(if on { shown.accent } else { rgba(0) })
                        .child(sample(&t, folder.as_ref())),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(name),
                )
                .on_click(cx.listener(move |app, _, w, cx| app.run(name, w, cx)))
        });
        col()
            .gap_3()
            .child(
                row()
                    .id("themes")
                    .role(Role::RadioGroup)
                    .aria_label(tr("Themes"))
                    .flex_wrap()
                    .gap_2()
                    .children(tiles),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(shown.soft)
                    .child(tr(shown.theme.idea)),
            )
            .child(self.custom_themes(cx))
            .child(self.theme_options(cx))
    }
    /// What can be changed about every theme. It shows what is in force, the
    /// theme's own choice included.
    fn theme_options(&self, cx: &mut Cx) -> settings::Form {
        let t = look();
        let pill_path = t.pill_path;
        let rows = |_: &Browser| {
            let now = look().rows;
            [
                ("Plain", Rows::Plain),
                ("Lines", Rows::Lines),
                ("Alternating", Rows::Alternating),
            ]
            .map(|(title, value)| {
                settings::choice(tr(title), now == value, move |app, _, cx| {
                    app.touch(cx, |o| o.rows = Some(value))
                })
            })
            .into()
        };
        let dividers = |_: &Browser| {
            let now = look().dividers;
            [
                ("Hidden", Dividers::Hidden),
                ("Soft", Dividers::Soft),
                ("Strong", Dividers::Strong),
            ]
            .map(|(title, value)| {
                settings::choice(tr(title), now == value, move |app, _, cx| {
                    app.touch(cx, |o| o.dividers = Some(value))
                })
            })
            .into()
        };
        let mut level = |kind, label: &str, level: u8| {
            row()
                .gap(px(8.))
                .child(self.level_slider(kind, tr(label), level, 130., cx))
                .child(
                    div()
                        .w(px(36.))
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(t.soft)
                        .child(if level == 0 && kind == view::Slider::Gradient {
                            tr("Off")
                        } else {
                            format!("{}%", u32::from(level) * 100 / u32::from(STEPS))
                        }),
                )
        };
        let contrast = level(view::Slider::RowContrast, "Row contrast", t.row_contrast);
        let gradient = level(view::Slider::Gradient, "Gradients", t.gradient);
        settings::Form::default()
            .section(tr("Adjust the Theme"))
            .toggle(
                "path-bar",
                tr("Show the bar with the path and status"),
                t.bar_shown,
                cx,
                |app, _, cx| app.touch(cx, |o| o.no_bar = !o.no_bar),
            )
            .toggle(
                "pill-path",
                tr("Pill-shaped path bar"),
                t.pill_path,
                cx,
                move |app, _, cx| app.touch(cx, |o| o.pill_path = Some(!pill_path)),
            )
            .row(
                tr("Rows:"),
                row().child(settings::menu_button("rows", rows, self, cx)),
            )
            .when(t.rows != Rows::Plain, |f| {
                f.row(tr("Row contrast:"), contrast)
            })
            .row(
                tr("Dividers:"),
                row().child(settings::menu_button("dividers", dividers, self, cx)),
            )
            .row(tr("Gradients:"), gradient)
            .note(
                row()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(tr("These stay as they are when you choose another theme.")),
                    )
                    .when(self.settings.touches != Touches::default(), |d| {
                        d.child(
                            view::button(tr("Use Theme’s Own"), "Use Theme’s Own", cx)
                                .h(px(21.))
                                .text_color(t.ink),
                        )
                    }),
            )
    }
    /// Choose a theme or an appearance by name. Whether it was one.
    pub fn theme_command(&mut self, cmd: &str, cx: &mut Cx) -> bool {
        if let Some(id) = index(cmd) {
            self.set(cx, |s| s.wear(id, look().dark))
        } else if let Some(appearance) = Appearance::named(cmd) {
            self.set(cx, |s| s.appearance = appearance)
        } else {
            return false;
        }
        true
    }
    pub(super) fn touch(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Touches)) {
        change(&mut self.settings.touches);
        self.save(cx);
        cx.notify()
    }
}
/// How a chosen row is marked, at the size of a sample.
fn small(mark: Mark) -> Mark {
    match mark {
        Mark::Fill { corner, inset } => Mark::Fill {
            corner: corner.min(5.),
            inset: inset.min(4.),
        },
        Mark::Outline { corner, inset, .. } => Mark::Outline {
            corner: corner.min(5.),
            inset: inset.min(4.),
            width: 1.,
        },
        Mark::Underline { inset, .. } => Mark::Underline {
            inset: inset.min(4.),
            width: 1.,
        },
    }
}
/// A window in small: places at the left, a chosen file among others.
fn sample(t: &Look, native: Option<&platform::Picture>) -> Div {
    let solid = |c: Rgba| over(c, part(t.window, 1.));
    let line = |w: f32, c: Rgba| div().h(px(3.)).w(px(w)).rounded_full().bg(c);
    let places = col()
        .w(px(36.))
        .h_full()
        .overflow_hidden()
        .px(px(6.))
        .pt(px(12.))
        .gap(px(6.))
        .bg(t.side_fill())
        .children([18., 22., 14., 20.].map(|w| {
            row()
                .gap(px(2.))
                .child(div().size(px(3.)).rounded_full().bg(t.side_icon))
                .child(line(w, part(t.side_ink, 0.6)))
        }));
    let files = [("Paper", true), ("Sketches", false), ("Notes.txt", false)];
    let rows = files.into_iter().enumerate().map(|(i, (name, chosen))| {
        row()
            .relative()
            .h(px(19.))
            .px(px(7.))
            .gap(px(4.))
            .when_some(t.stripe.filter(|_| i % 2 == 1), |d, stripe| {
                d.child(plate(
                    small(t.theme.list.mark),
                    0.,
                    stripe,
                    None,
                    [false; 2],
                ))
            })
            .when_some(t.row_line, |d, line| {
                let line = div().absolute().left_0().right_0().bottom_0().bg(line);
                d.child(line.h(px(1.)))
            })
            .when(chosen, |d| {
                d.child(plate(
                    small(t.theme.list.mark),
                    0.,
                    t.chosen_fill(),
                    Some(t.mark),
                    [false; 2],
                ))
            })
            .child(match (i < 2, folder(t, 16.), native) {
                (true, Some(art), _) => div().relative().child(img(art).size(px(13.))),
                (true, None, Some(p)) => div().relative().child(img(p.image.clone()).size(px(13.))),
                (true, None, None) => div().relative().size(px(13.)),
                _ => div().relative().size(px(11.)).rounded(px(2.)).bg(t.faint),
            })
            .child(
                div()
                    .relative()
                    .font_family(t.theme.family)
                    .font_weight(t.weight(i < 2))
                    .text_size(px((t.theme.name_size * 0.68).min(11.)))
                    .text_color(if chosen { t.chosen } else { t.ink })
                    .child(name),
            )
    });
    let b = t.path_bar();
    let bar = || {
        div()
            .flex_shrink_0()
            .h(px(7.))
            .bg(t.bar_fill())
            .when(b.margin > 0., |d| {
                d.mx(px(3.))
                    .my(px(1.))
                    .rounded(px((b.corner * 0.28).min(3.5)))
            })
            .when(b.outlined, |d| d.border_1().border_color(t.line))
            .when(b.line, |d| {
                d.border_color(t.divider)
                    .when_else(b.top, |d| d.border_b_1(), |d| d.border_t_1())
            })
    };
    row()
        .w(px(WIDTH - 10.))
        .h(px(78.))
        .rounded(px(7.))
        .overflow_hidden()
        .border_1()
        .border_color(look().line)
        .bg(part(t.window, 1.))
        .child(places)
        .child(
            col()
                .flex_1()
                .h_full()
                .when(t.theme.modern, |d| d.bg(t.toolbar_base()))
                .child(div().h(px(12.)).flex_shrink_0().bg(t.head_fill()))
                .when(t.bar_shown && b.top, |d| d.child(bar()))
                .child(
                    col()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .bg(solid(t.list))
                        .children(rows),
                )
                .when(t.bar_shown && !b.top, |d| d.child(bar())),
        )
}
