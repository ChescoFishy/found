//! Found in the place of Finder: what can be handed over, each of it acted out
//! on a small desktop and told in words under it.
use super::{setup::toggle, *};
use scenes::{line, rect, window};
use stand_in::Part;

/// When the click happens, and when everything has.
const CLICK: f32 = 1.1;
pub const LENGTH: f32 = 2.6;
const DESK: Size<f32> = Size {
    width: STAGE.width,
    height: 262.,
};
/// Middles of the two icons in the Dock, and of the one in the menu bar.
const FINDER: [f32; 2] = [199., 234.];
const FOUND: [f32; 2] = [251., 234.];
const SIGN: [f32; 2] = [388., 11.];

impl Browser {
    pub(super) fn replace_step(&mut self, t: f32, cx: &mut Cx) -> Div {
        self.watch_stand_in(cx);
        let part = self.intro.part;
        let whole = stand_in::is_whole(cx);
        let all = toggle("stand-in-all", tr("All of this"), whole)
            .h(px(31.))
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.defer(move |cx| stand_in::set(&stand_in::ALL, !whole, cx))
            }));
        let rows = stand_in::ALL.map(|one| {
            let on = stand_in::is_on(one, cx);
            toggle(one.id(), tr(one.title()), on)
                .h(px(31.))
                .when(one == part, |d| d.bg(chalk(0.07)))
                .on_hover(cx.listener(move |app, over: &bool, _, cx| {
                    if *over {
                        app.act_out(one, cx)
                    }
                }))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.act_out(one, cx);
                    cx.defer(move |cx| stand_in::set(&[one], !on, cx))
                }))
        });
        let list = col()
            .gap(px(1.))
            .child(all)
            .child(div().h(px(1.)).my(px(3.)).bg(chalk(0.12)))
            .children(rows);
        let come = land(span(t, 0.05, 0.45));
        let menu_bar = stand_in::is_on(Part::MenuBar, cx);
        let desk = self.desk(part, t, menu_bar, cx);
        let trouble = stand_in::trouble(part, cx);
        div()
            .size_full()
            .child(
                column(tr("Replace Finder"))
                    .when(!dev(), |d| d.top(px(layout().top - 14.)).gap(px(8.)))
                    .child(words(tr(
                        "Finder can’t be removed from a Mac, but Found can do its work.",
                    )))
                    .child(list)
                    .child(setup::note(tr(
                        "Point at one to see how it works. You can go back anytime in Settings > Finder.",
                    ))),
            )
            .child(
                stage()
                    .top(px(layout().stage.y + 12. * (1. - come)))
                    .opacity(come)
                    .child(desk)
                    .child(
                        col()
                            .absolute()
                            .top(px(DESK.height + 16.))
                            .left_0()
                            .right_0()
                            .gap(px(5.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr(part.title())),
                            )
                            .child(words(tr(part.note())).text_size(px(13.)).line_height(px(19.)))
                            .children(trouble.map(|text| {
                                row()
                                    .pt(px(4.))
                                    .gap(px(12.))
                                    .child(setup::note(tr(text)).flex_1().min_w_0())
                                    .child(
                                        pill("repair", tr("Open System Settings"), false)
                                            .bg(raised())
                                            .on_click(move |_, _, _| stand_in::repair(part)),
                                    )
                            })),
                    ),
            )
    }
    /// Show this one, from its beginning.
    fn act_out(&mut self, part: Part, cx: &mut Cx) {
        if self.intro.part != part {
            self.intro.part = part;
            self.intro.since = Instant::now();
            cx.notify()
        }
    }
    fn desk(&mut self, part: Part, t: f32, menu_bar: bool, cx: &mut Cx) -> Stateful<Div> {
        let look = theme::look();
        let folder = self.folders(19., cx);
        let clicked = t >= CLICK;
        // Only for what opens one.
        let opens = match part {
            Part::Windows => land(span(t, 1.75, 2.15)),
            Part::Files | Part::Archives => land(span(t, 1.25, 1.65)),
            Part::Login | Part::MenuBar => 0.,
        };
        let in_bar = menu_bar || part == Part::MenuBar;
        let sign = match part {
            // It comes with the session.
            Part::Login => land(span(t, 1.2, 1.6)),
            _ => 1.,
        };
        let in_dock = if in_bar { opens } else { sign };
        let file = |name: &str, lit: bool| (page(13., lit).into_any_element(), tr(name));
        let found = |title: String, lines: Vec<(AnyElement, String)>, chosen: usize| {
            let r = rect(142., 52. + 10. * (1. - opens), 236., 138.);
            let lines = lines.into_iter().enumerate().map(|(i, (picture, name))| {
                let lit = if i == chosen { opens } else { 0. };
                line(&look, i, picture, name, lit)
            });
            window(&look, r, title, [10., 10.], 1.)
                .border_1()
                .border_color(look.line)
                .shadow_lg()
                .children(lines)
                .opacity(opens)
        };
        let target = match part {
            Part::Windows => FINDER,
            Part::Files => [118., 141.],
            Part::Archives => [54., 70.],
            Part::Login => [225., 140.],
            Part::MenuBar => SIGN,
        };
        let way = glide(span(t, 0.35, 0.95));
        let pointer = pointer(lerp(300., target[0], way), lerp(170., target[1], way))
            .opacity(1. - span(t, 2.2, 2.5));
        let scene = match part {
            Part::Windows => {
                // Finder's own is there for a moment, and it says so.
                let there = span(t, 1.2, 1.35) * (1. - span(t, 1.65, 1.8));
                let r = rect(104., 40., 236., 138.);
                let own = window(&look, r, "Finder".into(), [10., 10.], 1.)
                    .border_1()
                    .border_color(look.line)
                    .shadow_lg()
                    .opacity(there);
                let lines = vec![
                    (folder.show(), tr("Photos")),
                    file("Notes.txt", false),
                    file("Budget.xlsx", false),
                ];
                div()
                    .child(own)
                    .child(found(tr("Documents"), lines, usize::MAX))
            }
            Part::Files => {
                let gone = 1. - span(t, 1.15, 1.3);
                let r = rect(20., 44., 190., 130.);
                let app = window(&look, r, tr("Another app"), [10., 10.], 1.)
                    .border_1()
                    .border_color(look.line)
                    .child(line(
                        &look,
                        0,
                        page(13., true).into_any_element(),
                        tr("Invoice.pdf"),
                        1.,
                    ));
                let menu = menu(&look, [70., 104.], span(t, 0.15, 0.35) * gone)
                    .child(item(&look, tr("Open"), false))
                    .child(item(&look, tr("Show in Finder"), way > 0.85))
                    .child(item(&look, tr("Copy"), false));
                let lines = vec![
                    file("Budget.xlsx", false),
                    file("Invoice.pdf", true),
                    file("Notes.txt", false),
                ];
                div()
                    .child(app)
                    .child(menu)
                    .child(found(tr("Downloads"), lines, 1))
            }
            Part::Archives => {
                let archive = at(18., 40., 72., 70.)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(8.))
                    .when(clicked, |d| d.bg(chalk(0.16)))
                    .pt(px(5.))
                    .child(symbol("doc.zipper", 34., rgb(0xFFFFFF)))
                    .child(div().text_size(px(11.)).child("Photos.zip"));
                let lines = vec![
                    (folder.show(), "2025".into()),
                    (folder.show(), "2026".into()),
                    file("Notes.txt", false),
                ];
                div()
                    .child(archive)
                    .child(found("Photos.zip".into(), lines, usize::MAX))
            }
            Part::Login => {
                let gone = 1. - span(t, 0.75, 1.1);
                div().child(
                    at(0., 0., DESK.width, DESK.height)
                        .bg(rgba(0x10131AD0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .opacity(gone)
                        .child(symbol("person.crop.circle.fill", 54., chalk(0.9)))
                        .child(
                            div()
                                .w(px(110.))
                                .h(px(20.))
                                .rounded_full()
                                .bg(chalk(0.2))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.))
                                .child("•••••"),
                        ),
                )
            }
            Part::MenuBar => div().child(
                menu(&look, [286., 26.], land(span(t, CLICK, 1.35)))
                    .w(px(132.))
                    .children(
                        ["New Window", "Open Finder", "Settings…", "Quit Found"]
                            .map(|name| item(&look, tr(name), false)),
                    ),
            ),
        };
        let press = 1. - 0.12 * bump(span(t, CLICK - 0.1, CLICK + 0.15));
        let app = |[x, y]: [f32; 2], side: f32| at(x - side / 2., y - side / 2., side, side);
        let finder = if part == Part::Windows {
            34. * press
        } else {
            34.
        };
        let dock = at(172., 212., 106., 44.)
            .rounded(px(13.))
            .bg(rgba(0xFFFFFF33))
            .border_1()
            .border_color(rgba(0xFFFFFF26));
        let front = match part {
            _ if opens > 0.5 => "Found".into(),
            Part::Files => tr("Another app"),
            _ => "Finder".into(),
        };
        let bar = at(0., 0., DESK.width, 22.)
            .rounded_t(px(11.))
            .bg(rgba(0x00000059))
            .flex()
            .items_center()
            .px(px(14.))
            .gap(px(12.))
            .text_size(px(11.))
            .child(div().font_weight(FontWeight::BOLD).child(front))
            .child(div().flex_1().text_color(chalk(0.8)).child(tr("File")))
            .child(div().child("9:41"));
        let desk = at(0., 0., DESK.width, DESK.height)
            .rounded(px(12.))
            .overflow_hidden()
            .bg(linear_gradient(
                160.,
                linear_color_stop(rgb(0x35507F), 0.),
                linear_color_stop(rgb(0x253252), 1.),
            ))
            .border_1()
            .border_color(chalk(0.14))
            .child(bar)
            .child(dock)
            .child(app(FINDER, finder).child(finder_face(finder)))
            .child(app(FOUND, 36.).opacity(in_dock).child(icon(36.)))
            .child(scene)
            .when(in_bar, |d| {
                let lit = part == Part::MenuBar && clicked;
                d.child(
                    app(SIGN, 24.)
                        .h(px(18.))
                        .top(px(SIGN[1] - 9.))
                        .rounded(px(4.))
                        .when(lit, |d| d.bg(chalk(0.22)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(sign)
                        .child(symbol("menu-bar", 14., rgb(0xFFFFFF))),
                )
            })
            .when(part != Part::Login, |d| d.child(pointer));
        div()
            .id("desk")
            .role(Role::Image)
            .aria_label(tr(part.title()))
            .child(desk)
    }
}
/// Two blues and two eyes: enough to know who it is.
fn finder_face(side: f32) -> Div {
    let eye = |x: f32| at(side * x, side * 0.3, 2., side * 0.16).bg(rgb(0x14304F));
    let half = |x: f32, color: u32| at(side * x, 0., side / 2., side).bg(rgb(color));
    let round = px(side * 0.23);
    div()
        .relative()
        .size(px(side))
        .rounded(round)
        .overflow_hidden()
        .child(half(0., 0x4DB2F7).rounded_l(round))
        .child(half(0.5, 0xD9ECFB).rounded_r(round))
        .child(eye(0.25))
        .child(eye(0.7))
        .child(
            at(side * 0.24, side * 0.66, side * 0.52, 2.)
                .rounded_full()
                .bg(rgb(0x14304F)),
        )
}
fn menu(look: &theme::Look, [x, y]: [f32; 2], there: f32) -> Div {
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(150.))
        .p(px(4.))
        .rounded(px(8.))
        .bg(look.panel)
        .border_1()
        .border_color(look.line)
        .shadow_lg()
        .text_color(look.ink)
        .text_size(px(11.))
        .opacity(there)
}
fn item(look: &theme::Look, name: String, lit: bool) -> Div {
    row()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(5.))
        .when(lit, |d| d.bg(look.accent).text_color(look.on_accent))
        .child(div().truncate().child(name))
}
