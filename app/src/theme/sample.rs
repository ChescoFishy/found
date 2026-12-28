//! A window in small, in a theme's own colors, type and shapes, to choose one
//! by looking. What a file window does with a theme is done here too.
use super::*;
use view::{col, row};

/// How a chosen row is marked, at the size of a sample.
fn small(mark: Mark) -> Mark {
    match mark {
        Mark::Fill { corner, inset } => Mark::Fill {
            corner: corner.min(4.),
            inset: inset.min(3.),
        },
        Mark::Outline { corner, inset, .. } => Mark::Outline {
            corner: corner.min(4.),
            inset: inset.min(3.),
            width: 1.,
        },
        Mark::Underline { inset, .. } => Mark::Underline {
            inset: inset.min(3.),
            width: 1.,
        },
    }
}
const CORNER: Pixels = px(6.);
fn line(w: f32, c: Rgba) -> Div {
    div().h(px(3.)).w(px(w)).rounded_full().bg(c)
}
/// Places at the left, tools and two tabs at the top, a chosen file among
/// others. `native` is the folder of macOS, for themes without their own.
pub(super) fn sample(t: &Look, native: Option<&platform::Picture>, room: Size<Pixels>) -> Div {
    let b = t.path_bar();
    let sheet = t.theme.margin > 0.;
    let ground = part(t.window, 1.);
    // What is cut off is cut off square, so what lies in a corner is round too.
    let foot = t.bar_shown && !b.top;
    let height = (t.theme.list.row * 0.6).clamp(12., 20.);
    let rest = f32::from(room.height) - 26. - if t.bar_shown { 9. } else { 0. };
    let fit = ((rest - if sheet { 4. } else { 0. }) / height).floor() as usize;
    row()
        .w(room.width)
        .h(room.height)
        .rounded(px(7.))
        .overflow_hidden()
        .border_1()
        .border_color(look().line)
        .bg(ground)
        .child(places(t, room))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded_r(CORNER)
                .when(t.theme.modern, |d| d.bg(t.toolbar_base()))
                .child(head(t))
                .child(tabs(t))
                .when(t.bar_shown && b.top, |d| d.child(bar(t)))
                .child(
                    col()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .bg(over(t.list, ground))
                        .when(!foot, |d| d.rounded_br(CORNER))
                        .when(sheet, |d| {
                            d.mx(px(4.))
                                .mb(px(4.))
                                .rounded(px(t.theme.corner.min(4.)))
                                .when(t.theme.outlined, |d| d.border_1().border_color(t.line))
                        })
                        .children(files(t, height, native).take(fit)),
                )
                .when(foot, |d| {
                    d.child(bar(t).when(b.margin == 0., |d| d.rounded_br(CORNER)))
                }),
        )
}
fn places(t: &Look, room: Size<Pixels>) -> Div {
    let row_height = (t.theme.side.row * 0.32).clamp(7.5, 11.);
    let fit = ((f32::from(room.height) - 13. - 4.) / row_height) as usize;
    col()
        .w((room.width * 0.27).floor())
        .flex_shrink_0()
        .h_full()
        .overflow_hidden()
        .px(px(6.))
        .pt(px(13.))
        .rounded_l(CORNER)
        .bg(t.side_fill())
        .border_r_1()
        .border_color(t.divider)
        .children(
            [16., 20., 12., 18., 14., 19., 13.]
                .into_iter()
                .take(fit)
                .map(|w| {
                    row()
                        .h(px(row_height))
                        .flex_shrink_0()
                        .gap(px(2.))
                        .child(div().size(px(3.)).rounded_full().bg(t.side_icon))
                        .child(line(w, part(t.side_ink, 0.6)))
                }),
        )
}
/// The name of the folder and one group of tools.
fn head(t: &Look) -> Div {
    let tray = t.tools == ToolStyle::Tray;
    let round = if tray { 9. } else { t.theme.chrome.corner / 3. };
    let dots = [false, true, false].map(|on| {
        div()
            .size(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(if tray { 5. } else { 1. }))
            .when(on, |d| d.bg(t.pressed))
            .child(div().size(px(2.)).rounded_full().bg(t.ink))
    });
    row()
        .h(px(14.))
        .flex_shrink_0()
        .pl(px(7.))
        .pr(px(5.))
        .justify_between()
        .rounded_tr(CORNER)
        .bg(t.head_fill())
        .child(line(16., t.ink))
        .child(
            row()
                .h(px(9.))
                .px(px(3.))
                .gap(px(2.))
                .rounded(px(round))
                .map(|d| match t.tools {
                    ToolStyle::Tray => d.bg(t.tool_fill()),
                    ToolStyle::Bare => d,
                    ToolStyle::Outline => d.border_1().border_color(t.line),
                })
                .children(dots),
        )
}
fn tabs(t: &Look) -> Div {
    let names = [(16., t.ink), (13., t.soft)];
    let strip = row().relative().h(px(10.)).flex_shrink_0();
    let edge = || {
        let edge = div().absolute().left_0().right_0().bottom_0();
        edge.h(px(1.)).bg(t.divider)
    };
    match t.tabs {
        TabStyle::Capsule => strip.px(px(5.)).pb(px(2.)).child(
            row()
                .flex_1()
                .h_full()
                .rounded_full()
                .bg(t.button)
                .children(names.into_iter().enumerate().map(|(i, (w, ink))| {
                    row()
                        .flex_1()
                        .h_full()
                        .justify_center()
                        .rounded_full()
                        .when(i == 0, |d| {
                            d.bg(if t.theme.modern { t.tool } else { t.pressed })
                        })
                        .child(line(w, ink).h(px(2.)))
                })),
        ),
        TabStyle::Flat => {
            strip
                .bg(t.button)
                .child(edge())
                .children(names.into_iter().enumerate().map(|(i, (w, ink))| {
                    row()
                        .relative()
                        .w(px(30.))
                        .h_full()
                        .pl(px(7.))
                        .border_r_1()
                        .border_color(t.divider)
                        .when(i == 0, |d| d.bg(over(t.tab_ground(), part(t.window, 1.))))
                        .child(line(w, ink).h(px(2.)))
                }))
        }
        TabStyle::Underline => {
            strip
                .px(px(7.))
                .gap(px(8.))
                .child(edge())
                .children(names.into_iter().enumerate().map(|(i, (w, ink))| {
                    row()
                        .relative()
                        .h_full()
                        .child(line(w, ink).h(px(2.)))
                        .when(i == 0, |d| {
                            let mark = div().absolute().left_0().right_0().bottom_0();
                            d.child(mark.h(px(1.)).bg(t.accent))
                        })
                }))
        }
    }
}
/// Names in the theme's type, as many as fit.
fn files(t: &Look, height: f32, native: Option<&platform::Picture>) -> impl Iterator<Item = Div> {
    const FILES: [(&str, bool); 6] = [
        ("Paper", true),
        ("Sketches", true),
        ("Notes.txt", false),
        ("Index.md", false),
        ("Photo.jpg", false),
        ("Budget.csv", false),
    ];
    FILES
        .into_iter()
        .enumerate()
        .map(move |(i, (name, is_folder))| {
            let chosen = i == 0;
            let behind = |fill: Background, edge| {
                plate(small(t.theme.list.mark), 0., fill, edge, [false; 2])
            };
            row()
                .relative()
                .h(px(height))
                .flex_shrink_0()
                .px(px(7.))
                .gap(px(4.))
                .when_some(t.stripe.filter(|_| i % 2 == 1), |d, stripe| {
                    d.child(behind(stripe.into(), None))
                })
                .when_some(t.row_line, |d, line| {
                    let edge = div().absolute().left_0().right_0().bottom_0();
                    d.child(edge.h(px(1.)).bg(line))
                })
                .when(chosen, |d| d.child(behind(t.chosen_fill(), Some(t.mark))))
                .child(match (is_folder, folder(t, 11.), native) {
                    (true, Some(art), _) => div().relative().child(platform::paint(art).size(px(11.))),
                    (true, None, Some(p)) => {
                        div().relative().child(platform::paint(p.image.clone()).size(px(11.)))
                    }
                    (true, None, None) => div().relative().size(px(11.)),
                    _ => div()
                        .relative()
                        .size(px(9.))
                        .mx(px(1.))
                        .rounded(px(2.))
                        .bg(t.faint),
                })
                .child(
                    div()
                        .relative()
                        .font_family(t.theme.family)
                        .font_weight(t.weight(is_folder))
                        .text_size(px((t.theme.name_size * 0.66).min(10.5)))
                        .text_color(if chosen { t.chosen } else { t.ink })
                        .child(name),
                )
        })
}
fn bar(t: &Look) -> Div {
    let b = t.path_bar();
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
}
