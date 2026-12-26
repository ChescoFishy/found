//! Small windows in each theme's own colors, to choose one by looking.
use super::*;
use view::{col, row};

const WIDTH: f32 = 148.;

impl Browser {
    pub fn theme_picker(&self, cx: &mut Cx) -> Div {
        let shown = look();
        let tiles = (0..all().count()).map(|id| {
            let t = get(id, shown.dark);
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
                        .child(sample(t)),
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
    }
}
/// A window in small: places at the left, a chosen file among others.
fn sample(t: &'static Look) -> Div {
    let solid = |c: Rgba| over(c, part(t.window, 1.));
    let line = |w: f32, c: Rgba| div().h(px(3.)).w(px(w)).rounded_full().bg(c);
    let places = col()
        .w(px(36.))
        .h_full()
        .px(px(6.))
        .pt(px(12.))
        .gap(px(6.))
        .bg(solid(t.sidebar))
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
            .when_some(t.stripe.filter(|_| i % 2 == 1), |d, stripe| d.bg(stripe))
            .when(chosen, |d| {
                d.child(plate(
                    match t.theme.list.mark {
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
                        Mark::Edge { .. } => Mark::Edge { width: 2. },
                    },
                    0.,
                    t.selection,
                    Some(t.mark),
                    [false; 2],
                ))
            })
            .child(match folder(t, 16.).filter(|_| i < 2) {
                Some(art) => div().relative().child(img(art).size(px(13.))),
                None => div().relative().size(px(11.)).rounded(px(2.)).bg(if i < 2 {
                    t.accent
                } else {
                    t.faint
                }),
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
    row()
        .w(px(WIDTH - 10.))
        .h(px(84.))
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
                .pt(px(12.))
                .child(col().flex_1().pt(px(3.)).bg(solid(t.list)).children(rows))
                .child(div().h(px(9.)).bg(solid(t.bar))),
        )
}
