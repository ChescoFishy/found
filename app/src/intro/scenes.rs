//! What Found does differently, acted out: first the way it goes in Finder,
//! then in Found. Each is a function of the seconds that have passed,
//! and holds still once it has made its point.
use super::*;
use locale::trf;
use theme::Look;

pub struct Words {
    pub title: &'static str,
    pub finder: &'static str,
    pub found: &'static str,
    /// When Finder's turn is over.
    pub turn: f32,
}
pub const WORDS: [Words; 6] = [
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
    Words {
        title: "Worktrees stay with their project",
        finder: "Every worktree is one more folder, somewhere in the list.",
        found: "One row per project. Its worktrees are under it, with what changed in each and what is not pushed yet.",
        turn: 1.8,
    },
    Words {
        title: "See the history of a project",
        finder: "Get Info shows the size and two dates.",
        found: "⌘I on a project draws its branches and versions. Click any of them to see the commits.",
        turn: 1.7,
    },
];
pub const LENGTHS: [f32; 6] = [4.4, 5.0, 5.6, 4.6, 4.2, 5.2];

/// A small window in the theme that is on, without anything in it yet.
pub(super) fn window(t: &Look, r: Bounds<f32>, title: String, corners: [f32; 2], lights: f32) -> Div {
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
pub(super) fn line(t: &Look, i: usize, picture: AnyElement, name: String, lit: f32) -> Div {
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
pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<f32> {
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
            TREES => trees(t, self.folders(20., cx)),
            6 => history(t),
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
            .bg(rgb(if dev() { MINT } else { colors().paper }))
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(colors().ink))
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

/// Folders that say nothing about each other become projects with what they
/// are made of.
fn trees(t: f32, folder: Folders) -> Div {
    const HIGH: f32 = 38.;
    const FIRST: f32 = 66.;
    let look = theme::look();
    let here = land(span(t, 0.1, 0.5));
    let sorted = glide(span(t, 1.8, 2.5));
    let known = |i: usize| land(span(t, 2.5 + 0.14 * i as f32, 2.85 + 0.14 * i as f32));
    struct Line {
        name: &'static str,
        /// Its name as a checkout, if it is one of a project.
        branch: Option<&'static str>,
        /// The row it is in: in Finder, and in Found.
        rows: [f32; 2],
        worktrees: usize,
        added: usize,
        removed: usize,
        ahead: usize,
    }
    let line = |name, branch, rows, worktrees, [added, removed, ahead]: [usize; 3]| Line {
        name,
        branch,
        rows,
        worktrees,
        added,
        removed,
        ahead,
    };
    let lines = [
        line("fix-login", Some("fix/login"), [0., 2.], 0, [42, 7, 0]),
        line("lantern", None, [1., 0.], 0, [0, 0, 0]),
        line("orbit", None, [2., 1.], 2, [0, 0, 1]),
        line(
            "themes-2",
            Some("feature/themes"),
            [3., 3.],
            0,
            [318, 24, 3],
        ),
        line("tide-api", None, [4., 4.], 0, [5, 5, 0]),
    ];
    let blend = |a: Rgba, part: f32| Rgba { a: a.a * part, ..a };
    let head = |title: &str| div().child(tr(title));
    let r = rect(0., 30., 450., FIRST + 5. * HIGH + 14.);
    let title = if sorted < 0.5 {
        "Developer".into()
    } else {
        tr("Projects")
    };
    let rows = lines.iter().enumerate().map(|(i, line)| {
        let row_at = lerp(line.rows[0], line.rows[1], sorted);
        let shown = known(line.rows[1] as usize);
        let inside = if line.branch.is_some() { sorted } else { 0. };
        let mark = |name: &str, color: Rgba| {
            div()
                .absolute()
                .left_0()
                .top_0()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .child(symbol(name, 15., color))
        };
        // The folder of a worktree turns into what it is.
        let picture = div()
            .relative()
            .size(px(20.))
            .flex_shrink_0()
            .child(div().absolute().opacity(1. - inside).child(folder.show()))
            .when(inside > 0., |d| {
                d.child(mark(projects::WORKTREES, look.accent_text).opacity(inside))
            });
        let name = match line.branch {
            Some(branch) if sorted > 0.5 => branch,
            _ => line.name,
        };
        let part = |text: String, color: Rgba| div().text_color(color).child(text);
        let mut state = vec![];
        if line.added > 0 {
            state.push(part(format!("+{}", line.added), look.added));
            state.push(part(format!("−{}", line.removed), look.danger));
        }
        if line.ahead > 0 {
            state.push(part(format!("↑{}", line.ahead), look.ink));
        }
        if state.is_empty() {
            state.push(part("–".into(), look.soft));
        }
        // The one that travels goes over the others.
        let lifted = if i == 0 { bump(sorted) } else { 0. };
        row()
            .absolute()
            .left(px(8.))
            .right(px(8.))
            .top(px(FIRST + HIGH * row_at))
            .h(px(HIGH - 2.))
            .pl(px(lerp(10., 34., inside)))
            .pr(px(10.))
            .gap(px(9.))
            .rounded(px(6.))
            .text_size(px(13.))
            .when(lifted > 0., |d| {
                d.bg(blend(theme::over(look.pressed, look.panel), lifted))
            })
            .child(picture)
            .child(
                div()
                    .font_weight(if line.branch.is_none() && sorted > 0.5 {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .child(name),
            )
            .when(line.worktrees > 0, |d| {
                d.child(
                    row()
                        .gap(px(4.))
                        .text_size(px(12.))
                        .text_color(look.accent_text)
                        .opacity(shown)
                        .child(symbol(projects::WORKTREES, 12., look.accent_text))
                        .child(line.worktrees.to_string()),
                )
            })
            .child(div().flex_1())
            .child(
                row()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .opacity(shown)
                    .children(state),
            )
    });
    let mut rows: Vec<_> = rows.collect();
    rows.rotate_left(1);
    let columns = row()
        .absolute()
        .left_0()
        .right_0()
        .top(px(28.))
        .h(px(28.))
        .px(px(18.))
        .justify_between()
        .border_b_1()
        .border_color(look.line)
        .text_size(px(11.5))
        .text_color(look.soft)
        .child(head("Name"))
        .child(head("Changes").opacity(sorted));
    div().size_full().opacity(here).child(shade(r, 1.)).child(
        window(&look, r, title, [10., 10.], 1.)
            .child(columns)
            .children(rows),
    )
}

/// What Finder says about a folder, and then where the project has been.
fn history(t: f32) -> Div {
    let look = theme::look();
    let here = land(span(t, 0.1, 0.5));
    let map = land(span(t, 1.9, 2.15));
    let r = rect(0., 14., 450., 330.);
    let hues = if look.dark {
        [0x50d4ba, 0xffb668]
    } else {
        [0x00897b, 0xc37010]
    };
    let paper = theme::over(look.field, theme::over(look.list, look.panel));
    let [mint, amber] = hues.map(|h| theme::readable(rgb(h), &[paper], 3.));
    let main = look.accent;
    let fact = |name: &str, value: String| {
        row()
            .gap(px(12.))
            .text_size(px(13.))
            .child(
                div()
                    .w(px(150.))
                    .flex()
                    .justify_end()
                    .text_color(look.soft)
                    .child(tr(name)),
            )
            .child(value)
    };
    let facts = col()
        .absolute()
        .left_0()
        .right_0()
        .top(px(96.))
        .gap(px(12.))
        .opacity(1. - span(t, 1.7, 1.9))
        .child(fact("Kind", tr("Folder")))
        .child(fact("Size", "48 MB".into()))
        .child(fact("Created", "2026-08-03".into()))
        .child(fact("Modified", "2026-12-28".into()));
    // Points of the map, in the window.
    const TRUNK_AT: f32 = 96.;
    type Way = (&'static [[f32; 2]], Rgba, f32, f32, bool);
    let ways: [Way; 3] = [
        (&[[TRUNK_AT, 58.], [TRUNK_AT, 262.]], main, 2.0, 2.9, false),
        (
            &[
                [TRUNK_AT, 142.],
                [TRUNK_AT, 166.],
                [322., 166.],
                [322., 190.],
            ],
            amber,
            2.6,
            3.1,
            false,
        ),
        (
            &[
                [TRUNK_AT, 198.],
                [TRUNK_AT, 232.],
                [240., 232.],
                [240., 262.],
            ],
            mint,
            2.8,
            3.3,
            true,
        ),
    ];
    let lines = canvas(
        |_, _, _| {},
        move |room, _, w, _| {
            for (points, color, from, to, dashed) in ways {
                trace(points, span(t, from, to), color, dashed, room.origin, w)
            }
        },
    )
    .absolute()
    .inset_0();
    let ink = Rgba { a: 0.1, ..look.ink };
    let dots = canvas(
        |_, _, _| {},
        move |room, _, w, _| {
            for x in (12..450).step_by(20) {
                for y in (40..330).step_by(20) {
                    let at = room.origin + point(px(x as f32), px(y as f32));
                    w.paint_quad(fill(Bounds::new(at, size(px(1.5), px(1.5))), ink))
                }
            }
        },
    )
    .absolute()
    .inset_0();
    let come = |from: f32| land(span(t, from, from + 0.25));
    let node = |x: f32, y: f32, wide: f32, icon: &str, name: &str, color: Rgba, on: f32| {
        let ground = theme::over(
            Rgba {
                a: lerp(0.1, 1., on),
                ..color
            },
            paper,
        );
        let ink = if on > 0.5 && color == main {
            look.chosen
        } else if on > 0.5 {
            theme::foreground(ground)
        } else {
            look.ink
        };
        at(x - wide / 2., y - 15., wide, 30.)
            .flex()
            .items_center()
            .gap(px(7.))
            .px(px(10.))
            .rounded(px(7.))
            .bg(ground)
            .border_1()
            .border_color(color)
            .text_size(px(12.5))
            .text_color(ink)
            .child(symbol(icon, 12., if on > 0.5 { ink } else { color }))
            .child(div().truncate().child(name.to_owned()))
    };
    let pill = |x: f32, y: f32, text: String, color: Rgba| {
        at(x - 48., y - 10., 96., 20.)
            .flex()
            .justify_center()
            .child(
                row()
                    .h(px(20.))
                    .px(px(8.))
                    .rounded(px(10.))
                    .bg(paper)
                    .border_1()
                    .border_color(Rgba { a: 0.45, ..color })
                    .text_size(px(11.))
                    .text_color(look.ink)
                    .child(text),
            )
    };
    let picked = land(span(t, 4.35, 4.5));
    let start = at(TRUNK_AT - 6., 52., 12., 12.)
        .rounded_full()
        .bg(paper)
        .border_2()
        .border_color(main);
    let card = at(196., 52., 232., 88.)
        .p(px(12.))
        .rounded(px(8.))
        .bg(look.panel)
        .border_1()
        .border_color(look.line)
        .shadow_lg()
        .opacity(picked)
        .flex()
        .flex_col()
        .gap(px(4.))
        .text_size(px(12.))
        .child(
            row()
                .justify_between()
                .font_weight(FontWeight::SEMIBOLD)
                .child("fix/login")
                .child(
                    row()
                        .gap(px(7.))
                        .font_weight(FontWeight::NORMAL)
                        .child(div().text_color(look.added).child("+42"))
                        .child(div().text_color(look.danger).child("−7")),
                ),
        )
        .children(
            ["Return to the page asked for", "Keep the session"].map(|text| {
                row()
                    .gap(px(7.))
                    .text_color(look.soft)
                    .child(div().size(px(5.)).rounded_full().bg(amber))
                    .child(div().truncate().child(tr(text)))
            }),
        );
    let commits = |n: usize| trf("%d commits", &[&n]);
    let drawn = div()
        .absolute()
        .inset_0()
        .opacity(map)
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(28.))
                .bottom_0()
                .rounded_b(px(10.))
                .bg(paper),
        )
        .child(dots)
        .child(lines)
        .child(start.opacity(come(2.05)))
        .child(pill(TRUNK_AT, 88., commits(12), main).opacity(come(2.2)))
        .child(node(TRUNK_AT, 127., 136., "shippingbox", "0.1.0", main, 0.).opacity(come(2.35)))
        .child(pill(TRUNK_AT, 183., commits(6), main).opacity(come(2.55)))
        .child(node(TRUNK_AT, 277., 136., projects::BRANCH, "main", main, 1.).opacity(come(2.8)))
        .child(
            node(
                322.,
                205.,
                150.,
                projects::BRANCH,
                "fix/login",
                amber,
                picked,
            )
            .opacity(come(3.05)),
        )
        .child(
            node(
                250.,
                277.,
                136.,
                projects::WORKTREES,
                "feature/themes",
                mint,
                0.,
            )
            .opacity(come(3.25)),
        )
        .when(picked > 0., |d| d.child(card));
    let come_in = glide(span(t, 3.7, 4.25));
    div()
        .size_full()
        .opacity(here)
        .child(shade(r, 1.))
        .child(
            window(&look, r, "orbit".into(), [10., 10.], 1.)
                .child(facts)
                .when(map > 0., |d| d.child(drawn)),
        )
        .when(come_in > 0., |d| {
            d.child(
                pointer(lerp(420., 352., come_in), lerp(330., 224., come_in))
                    .opacity(span(t, 3.7, 3.85)),
            )
        })
        .child(keys(&["⌘", "I"], 225., 358., press(t, 1.65)).opacity(land(span(t, 1.2, 1.4))))
}
/// So much of a line through some points, round at its corners.
fn trace(
    points: &[[f32; 2]],
    part: f32,
    color: Rgba,
    dashed: bool,
    zero: Point<Pixels>,
    w: &mut Window,
) {
    if part <= 0. {
        return;
    }
    const R: f32 = 9.;
    let long = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let total: f32 = points.windows(2).map(|p| long(p[0], p[1])).sum();
    let mut left = total * part;
    let mut p = PathBuilder::stroke(px(2.));
    if dashed {
        p = p.dash_array(&[px(5.), px(4.)]);
    }
    let on = |[x, y]: [f32; 2]| zero + point(px(x), px(y));
    p.move_to(on(points[0]));
    for (i, pair) in points.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]];
        let far = long(a, b);
        let toward = |by: f32| [lerp(a[0], b[0], by / far), lerp(a[1], b[1], by / far)];
        let turns = points.get(i + 2).filter(|_| left > far + R);
        let Some(&next) = turns else {
            p.line_to(on(toward(left.min(far))));
            break;
        };
        p.line_to(on(toward(far - R)));
        let on_next = long(b, next);
        let after = [
            lerp(b[0], next[0], R / on_next),
            lerp(b[1], next[1], R / on_next),
        ];
        p.curve_to(on(after), on(b));
        left -= far;
    }
    if let Ok(path) = p.build() {
        w.paint_path(path, color)
    }
}
#[::core::prelude::v1::test]
fn a_flight_ends_where_it_should() {
    let (a, b) = ([1., 2.], [30., 40.]);
    assert_eq!(arch(a, b, 9., 0.), a);
    let [x, y] = arch(a, b, 9., 1.);
    assert!((x - b[0]).abs() < 0.01 && (y - b[1]).abs() < 0.01);
}
