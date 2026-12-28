//! The four things Found does differently, acted out: first the way it goes in
//! Finder, then in Found. Each is a function of the seconds that have passed,
//! and holds still once it has made its point.
use super::*;
use theme::Look;

pub struct Words {
    pub title: &'static str,
    pub finder: &'static str,
    pub found: &'static str,
    /// When Finder's turn is over.
    pub turn: f32,
}
pub const WORDS: [Words; 4] = [
    Words {
        title: "Two folders, one window",
        finder: "Two windows, lined up by hand.",
        found: "Two panes side by side with ⇧⌘2. F5 copies across, F6 moves.",
        turn: 1.8,
    },
    Words {
        title: "Cut and paste files",
        finder: "Copy with ⌘C, then remember ⌥⌘V to move.",
        found: "⌘X and ⌘V, the same as with text.",
        turn: 2.5,
    },
    Words {
        title: "Gather first, drop once",
        finder: "One trip for every folder you pick from.",
        found: "Put files on the shelf with ⇧⌘S as you go, then drop them all in one place.",
        turn: 2.7,
    },
    Words {
        title: "One place to ask",
        finder: "Menus for commands, the sidebar for folders, search for files.",
        found: "⌥⌘K finds all three. Type a few letters and press Return.",
        turn: 2.2,
    },
];
pub const LENGTHS: [f32; 4] = [4.4, 5.0, 5.6, 4.6];

/// A small window in the theme that is on, without anything in it yet.
fn window(t: &Look, r: Bounds<f32>, title: String, corners: [f32; 2], lights: f32) -> Div {
    let [left, right] = corners;
    at(r.origin.x, r.origin.y, r.size.width, r.size.height)
        .rounded_tl(px(left))
        .rounded_bl(px(left))
        .rounded_tr(px(right))
        .rounded_br(px(right))
        .overflow_hidden()
        .bg(theme::over(t.list, t.panel))
        .text_color(t.ink)
        .child(
            row()
                .relative()
                .h(px(28.))
                // What is inside is not cut to the round corners by itself.
                .rounded_tl(px(left))
                .rounded_tr(px(right))
                .justify_center()
                .bg(theme::over(t.bar, t.panel))
                .border_b_1()
                .border_color(t.line)
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title)
                .child(
                    row()
                        .absolute()
                        .left(px(10.))
                        .top(px(10.))
                        .gap(px(5.))
                        .opacity(lights)
                        .children(
                            [0xFF5F57, 0xFEBC2E, 0x28C840]
                                .map(|c| div().size(px(8.)).rounded_full().bg(rgb(c))),
                        ),
                ),
        )
}
const ROW: f32 = 28.;
/// The top of a row in such a window.
fn row_top(i: usize) -> f32 {
    34. + ROW * i as f32
}
/// A name with its picture. `lit` is how much of the selection shows.
fn line(t: &Look, i: usize, picture: AnyElement, name: String, lit: f32) -> Div {
    div()
        .absolute()
        .left(px(6.))
        .right(px(6.))
        .top(px(row_top(i)))
        .h(px(ROW))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(6.))
                .bg(t.selection)
                .opacity(lit),
        )
        .child(
            row()
                .absolute()
                .inset_0()
                .px(px(8.))
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(if lit > 0.5 { t.chosen } else { t.ink })
                .child(
                    div()
                        .w(px(18.))
                        .flex()
                        .flex_shrink_0()
                        .justify_center()
                        .child(picture),
                )
                .child(div().truncate().child(name)),
        )
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<f32> {
    Bounds::new(point(x, y), size(w, h))
}
fn between(a: Bounds<f32>, b: Bounds<f32>, part: f32) -> Bounds<f32> {
    rect(
        lerp(a.origin.x, b.origin.x, part),
        lerp(a.origin.y, b.origin.y, part),
        lerp(a.size.width, b.size.width, part),
        lerp(a.size.height, b.size.height, part),
    )
}
/// Along an arch from one place to another.
fn arch(a: [f32; 2], b: [f32; 2], high: f32, part: f32) -> [f32; 2] {
    [
        lerp(a[0], b[0], part),
        lerp(a[1], b[1], part) - high * bump(part),
    ]
}
/// Shown from one moment to another, with soft ends.
fn during(t: f32, from: f32, to: f32) -> f32 {
    land(span(t, from, from + 0.2)) * (1. - span(t, to - 0.15, to))
}
/// How far a key is down that is pressed at `when`.
fn press(t: f32, when: f32) -> f32 {
    bump(span(t, when, when + 0.28))
}

/// Pictures of a folder at the sizes the scenes need.
#[derive(Clone)]
pub(super) struct Folders {
    native: Option<platform::Picture>,
    side: f32,
}
impl Folders {
    pub fn show(&self) -> AnyElement {
        let place = div().size(px(self.side)).flex_shrink_0();
        match (theme::folder(&theme::look(), self.side), &self.native) {
            (Some(art), _) => place.child(platform::paint(art).size_full()),
            (None, Some(p)) => place.child(platform::paint(p.image.clone()).size_full()),
            (None, None) => place,
        }
        .into_any_element()
    }
}

impl Browser {
    pub(super) fn folders(&mut self, side: f32, cx: &mut Cx) -> Folders {
        Folders {
            native: self.sample_folder(side, cx),
            side,
        }
    }
    pub(super) fn scene(&mut self, step: usize, t: f32, cx: &mut Cx) -> Div {
        match step {
            1 => panes(t, self.folders(18., cx)),
            2 => cut(t, self.folders(96., cx)),
            3 => shelf(t, self.folders(76., cx)),
            _ => ask(t, self.folders(26., cx)),
        }
    }
}

/// Two windows someone drags around become the two halves of one.
fn panes(t: f32, folder: Folders) -> Div {
    let look = theme::look();
    let here = land(span(t, 0.1, 0.5));
    let drag = glide(span(t, 0.75, 1.5));
    let join = glide(span(t, 1.75, 2.35));
    let (left, right) = (rect(0., 60., 225., 236.), rect(225., 60., 225., 236.));
    let a = between(rect(8., 14., 262., 210.), left, join);
    let b = between(
        rect(lerp(96., 178., drag), lerp(112., 148., drag), 262., 210.),
        right,
        join,
    );
    let inner = lerp(10., 0., join);
    let copied = span(t, 3.35, 3.9);
    let landed = land(span(t, 3.85, 4.1));
    let file = |name: &str| (page(13., false).into_any_element(), tr(name));
    let dir = |name: &str| (folder.show(), tr(name));
    let chosen = land(span(t, 2.5, 2.7));
    let lines = [file("Notes.txt"), dir("Photos"), file("Budget.xlsx")];
    let source = window(&look, a, tr("Downloads"), [10., inner], 1.)
        .child(line(
            &look,
            0,
            page(13., true).into_any_element(),
            tr("Invoice.pdf"),
            chosen,
        ))
        .children(
            lines
                .into_iter()
                .enumerate()
                .map(|(i, (picture, name))| line(&look, i + 1, picture, name, 0.)),
        );
    let others = [dir("Receipts"), file("Contract.pdf"), dir("2026")];
    let target = window(&look, b, tr("Taxes"), [inner, 10.], 1. - join)
        .children(
            others
                .into_iter()
                .enumerate()
                .map(|(i, (picture, name))| line(&look, i, picture, name, 0.)),
        )
        .when(landed > 0., |d| {
            d.child(
                line(
                    &look,
                    3,
                    page(13., true).into_any_element(),
                    tr("Invoice.pdf"),
                    1. - span(t, 4.1, 4.4),
                )
                .opacity(landed),
            )
        })
        .border_l_1()
        .border_color(look.line);
    let start = [left.origin.x + 23., left.origin.y + row_top(0) + ROW / 2.];
    let end = [right.origin.x + 23., right.origin.y + row_top(3) + ROW / 2.];
    let [x, y] = arch(start, end, 46., glide(copied));
    div()
        .size_full()
        .opacity(here)
        // One shadow for the whole once they are one.
        .child(shade(a, 1. - join))
        .child(shade(rect(0., 60., 450., 236.), join))
        .child(source)
        .child(shade(b, 1. - join))
        .child(target)
        .when(t < 1.95, |d| {
            let tip = [b.origin.x + 120., b.origin.y + 16.];
            d.child(pointer(tip[0], tip[1]).opacity(1. - span(t, 1.6, 1.8)))
        })
        .when(copied > 0. && copied < 1., |d| {
            d.child(page_at(x, y, 13. + 15. * bump(copied), true))
        })
        .child(keys(&["F5"], 225., 330., press(t, 3.1)).opacity(land(span(t, 2.6, 2.85))))
}
fn shade(r: Bounds<f32>, part: f32) -> Div {
    at(r.origin.x, r.origin.y, r.size.width, r.size.height)
        .rounded(px(10.))
        .shadow(vec![BoxShadow {
            color: rgba(0x000000_73).into(),
            offset: point(px(0.), px(12.)),
            blur_radius: px(28.),
            spread_radius: px(-4.),
            inset: false,
        }])
        .opacity(part)
}

/// A folder with its name, giving way a little when something falls in.
fn place(folder: &Folders, x: f32, y: f32, name: String, bumped: f32) -> Div {
    let side = folder.side;
    at(x - 70., y + 4. * bumped, 140., side + 26.)
        .child(
            div()
                .absolute()
                .left(px(70. - side / 2.))
                .top_0()
                .child(folder.show()),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .justify_center()
                .text_size(px(13.))
                .text_color(chalk(0.86))
                .child(name),
        )
}

/// The same file moved twice: with the keys of Finder, with those of Found.
fn cut(t: f32, folder: Folders) -> Div {
    let here = land(span(t, 0.1, 0.5));
    let (from, to) = ([96., 72.], [354., 72.]);
    let slow = glide(span(t, 1.65, 2.2));
    let again = land(span(t, 2.55, 2.8));
    let quick = glide(span(t, 4.1, 4.6));
    let taken = land(span(t, 3.3, 3.45));
    let found = t >= 2.5;
    let flight = if found { quick } else { slow };
    let [x, y] = arch(from, to, 44., flight);
    let shown = if found {
        again
    } else {
        here * (1. - span(t, 2.35, 2.5))
    };
    let fallen = bump(span(t, 2.15, 2.45)) + bump(span(t, 4.55, 4.85));
    div()
        .size_full()
        .child(
            div()
                .absolute()
                .inset_0()
                .opacity(here)
                .child(place(&folder, from[0], 104., tr("Downloads"), 0.))
                .child(place(&folder, to[0], 104., tr("Documents"), fallen)),
        )
        // What was cut waits faded, with its outline where it was.
        .when(taken > 0. && quick < 1., |d| {
            d.child(
                at(from[0] - 27., from[1] - 35., 54., 70.)
                    .rounded(px(7.))
                    .border_1()
                    .border_dashed()
                    .border_color(chalk(0.6))
                    .opacity(taken * (1. - span(quick, 0.5, 1.))),
            )
        })
        .child(
            page_at(x, y, 44., found)
                .opacity(shown * if quick > 0. { 1. } else { lerp(1., 0.5, taken) }),
        )
        .child(keys(&["⌘", "C"], 225., 290., press(t, 0.85)).opacity(during(t, 0.5, 1.2)))
        .child(keys(&["⌥", "⌘", "V"], 225., 290., press(t, 1.5)).opacity(during(t, 1.2, 2.5)))
        .child(keys(&["⌘", "X"], 225., 290., press(t, 3.15)).opacity(during(t, 2.75, 3.55)))
        .child(keys(&["⌘", "V"], 225., 290., press(t, 3.9)).opacity(land(span(t, 3.55, 3.75))))
}

/// Three folders, a file in each, and all of them wanted in a fourth.
fn shelf(t: f32, folder: Folders) -> Div {
    const GOAL: [f32; 2] = [225., 292.];
    const TRAY: f32 = 192.;
    let here = land(span(t, 0.1, 0.5));
    let found = t >= 2.7;
    let homes = [82., 225., 368.];
    let names = ["Downloads", "Desktop", "Documents"];
    let tray = land(span(t, 2.75, 3.05)) * (1. - 0.75 * span(t, 5.1, 5.4));
    let poured = glide(span(t, 4.55, 5.1));
    let mut all = div().size_full();
    let mut fallen = bump(span(t, 5., 5.3));
    let mut files = vec![];
    let mut gathered = 0;
    let mut hand = None;
    for (i, home) in homes.into_iter().enumerate() {
        let n = i as f32;
        let start = [home, 44.];
        // Next to each other in the folder they are wanted in.
        let goal = [GOAL[0] + (n - 1.) * 19., GOAL[1] + 10.];
        let (spot, shown);
        if found {
            let hop = glide(span(t, 3.2 + 0.32 * n, 3.65 + 0.32 * n));
            gathered += usize::from(hop >= 1.);
            let seat = [225. + (n - 1.) * 34., TRAY + 26.];
            let [x, y] = arch(start, seat, 26., hop);
            spot = [
                lerp(x, goal[0], poured),
                lerp(y, goal[1], poured) - 14. * bump(poured),
            ];
            shown = land(span(t, 2.7, 2.95));
        } else {
            // There and back for every one of them.
            let out = 0.5 + 0.68 * n;
            let carried = glide(span(t, out, out + 0.42));
            let [x, y] = arch(start, goal, 0., carried);
            spot = [x, y];
            shown = here * (1. - span(t, 2.5, 2.7));
            fallen += bump(span(t, out + 0.36, out + 0.6));
            if t >= out && t < out + 0.68 {
                let back = glide(span(t, out + 0.42, out + 0.68));
                let next = homes[(i + 1).min(2)];
                hand = Some([
                    lerp(x, next, back) + 6.,
                    lerp(y, if i == 2 { y } else { 44. }, back) + 8.,
                ])
            }
        }
        files.push(page_at(spot[0], spot[1], 26., found && i == 0).opacity(shown));
        all = all.child(place(&folder, home, 34., tr(names[i]), 0.).opacity(here));
    }
    let badge = (gathered > 0).then(|| {
        div()
            .absolute()
            .right(px(-7.))
            .top(px(-7.))
            .size(px(20.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(PAPER))
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(0x1D1D22))
            .opacity(1. - span(t, 4.55, 4.7))
            .child(gathered.to_string())
    });
    all.child(place(&folder, GOAL[0], GOAL[1], tr("Presentation"), fallen).opacity(here))
        .child(
            at(125., TRAY, 200., 52.)
                .rounded(px(16.))
                .bg(chalk(0.13))
                .border_1()
                .border_color(chalk(0.26))
                .shadow_lg()
                .opacity(tray)
                .top(px(TRAY + 14. * (1. - land(span(t, 2.75, 3.05)))))
                .child(div().absolute().left(px(14.)).top(px(17.)).child(symbol(
                    "tray",
                    16.,
                    chalk(0.8),
                )))
                .children(badge),
        )
        .children(files)
        .children(hand.map(|[x, y]| pointer(x, y)))
}

/// Down through a menu, or a few letters.
fn ask(t: f32, folder: Folders) -> Div {
    let look = theme::look();
    let here = land(span(t, 0.1, 0.4)) * (1. - span(t, 1.95, 2.2));
    let float = |x: f32, y: f32, w: f32, h: f32| {
        at(x, y, w, h)
            .bg(look.panel)
            .text_color(look.ink)
            .border_1()
            .border_color(look.line)
            .shadow_lg()
    };
    let commands = [
        "Back",
        "Forward",
        "Enclosing Folder",
        "Home",
        "Desktop",
        "Documents",
        "Downloads",
        "Applications",
        "Go to Folder…",
    ];
    let reached = glide(span(t, 0.6, 1.7));
    let under = (reached * 8.4) as usize;
    let menus = ["File", "Edit", "View", "Go", "Window"];
    let bar = float(0., 14., 450., 28.)
        .rounded(px(8.))
        .flex()
        .items_center()
        .px(px(14.))
        .gap(px(4.))
        .text_size(px(12.))
        .children(menus.map(|name| {
            let on = name == "Go";
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(5.))
                .when(on, |d| d.bg(look.pressed))
                .child(tr(name))
        }));
    let menu = float(150., 46., 210., 9. * 26. + 12.)
        .rounded(px(10.))
        .p(px(5.))
        .text_size(px(12.))
        .children(commands.into_iter().enumerate().map(|(i, name)| {
            let on = i == under && t > 0.5;
            row()
                .h(px(26.))
                .px(px(10.))
                .rounded(px(6.))
                .when(on, |d| d.bg(look.selection).text_color(look.chosen))
                .child(tr(name))
        }));
    let open = land(span(t, 2.75, 3.));
    let query = tr("new");
    let typed = (span(t, 3.05, 3.65) * query.chars().count() as f32).round() as usize;
    let text: String = query.chars().take(typed).collect();
    let hits: [(AnyElement, String, String); 3] = [
        (folder.show(), tr("Newsletter"), tr("Documents")),
        (
            symbol("command", 15., look.accent_text).into_any_element(),
            tr("New Folder"),
            "⇧⌘N".into(),
        ),
        (
            page(17., true).into_any_element(),
            tr("New logo.pdf"),
            tr("Downloads"),
        ),
    ];
    let results = hits
        .into_iter()
        .enumerate()
        .map(|(i, (picture, name, detail))| {
            let part = land(span(t, 3.2 + 0.12 * i as f32, 3.5 + 0.12 * i as f32));
            let on = i == 0;
            row()
                .relative()
                .top(px(8. * (1. - part)))
                .opacity(part)
                .h(px(44.))
                .px(px(12.))
                .gap(px(12.))
                .rounded(px(8.))
                .text_size(px(14.))
                .when(on, |d| d.bg(look.selection).text_color(look.chosen))
                .child(
                    div()
                        .w(px(26.))
                        .flex()
                        .flex_shrink_0()
                        .justify_center()
                        .child(picture),
                )
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(if on { look.chosen_soft } else { look.soft })
                        .child(detail),
                )
        });
    let caret = div().w(px(1.5)).h(px(20.)).bg(look.accent);
    let palette = float(25., 40. - 14. * (1. - open), 400., 54. + 3. * 44. + 12.)
        .rounded(px(14.))
        .overflow_hidden()
        .opacity(open)
        .child(
            row()
                .h(px(54.))
                .px(px(16.))
                .gap(px(10.))
                .border_b_1()
                .border_color(look.line)
                .text_size(px(18.))
                .child(symbol("magnifyingglass", 16., look.soft))
                .child(row().gap(px(1.)).child(text).child(caret)),
        )
        .child(col().p(px(5.)).children(results));
    div()
        .size_full()
        .when(here > 0., |d| {
            d.child(bar.opacity(here))
                .child(menu.opacity(here))
                .child(pointer(238., 52. + 26. * 8.4 * reached).opacity(here))
        })
        .when(open > 0., |d| d.child(palette))
        .child(keys(&["⌥", "⌘", "K"], 225., 300., press(t, 2.6)).opacity(land(span(t, 2.2, 2.4))))
}
#[::core::prelude::v1::test]
fn a_flight_ends_where_it_should() {
    let (a, b) = ([1., 2.], [30., 40.]);
    assert_eq!(arch(a, b, 9., 0.), a);
    let [x, y] = arch(a, b, 9., 1.);
    assert!((x - b[0]).abs() < 0.01 && (y - b[1]).abs() < 0.01);
}
