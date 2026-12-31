//! The side of the introduction: its steps as commits that come out of the
//! small folder. What Found does for projects is on a branch, and a click on
//! any of them goes there.
use super::*;

/// The middle of the small folder.
pub const ROOT: Point<f32> = Point { x: 44., y: 82. };
pub const NAMES: [&str; STEPS - 1] = [
    "Two panes",
    "Cut and paste",
    "Shelf",
    "Palette",
    "Projects",
    "History map",
    "Look",
    "Folders",
    "Finder",
    "Access",
    "Find projects",
];
const LANE: f32 = 19.;
const TOP: f32 = 152.;
const ROW: f32 = 33.;
/// Where the words begin.
const WORDS: f32 = 82.;

/// How far off the trunk one is at a step, or between two.
fn aside(s: f32) -> f32 {
    let (out, back) = (TREES as f32 - 1., THEME as f32 - 1.);
    glide(span(s, out, out + 1.)) * (1. - glide(span(s, back, back + 1.)))
}
/// Where a step is, all of them on one way down from the folder.
fn way(s: f32) -> Point<f32> {
    let first = TOP + ROW / 2.;
    let y = if s < 1. {
        lerp(ROOT.y + 20., first, s)
    } else {
        first + ROW * (s - 1.)
    };
    point(ROOT.x + LANE * aside(s), y)
}
fn color(s: f32) -> Rgba {
    rgb(if aside(s) > 0.5 { MINT } else { TRUNK })
}

/// The way from one step to another in one color.
fn stroke(zero: Point<Pixels>, from: f32, to: f32, color: Rgba, w: &mut Window) {
    if to <= from {
        return;
    }
    let mut p = PathBuilder::stroke(px(2.));
    let parts = ((to - from) * 20.).ceil().max(1.) as usize;
    for i in 0..=parts {
        let at = way(lerp(from, to, i as f32 / parts as f32));
        let at = zero + point(px(at.x), px(at.y));
        if i == 0 {
            p.move_to(at)
        } else {
            p.line_to(at)
        }
    }
    if let Ok(path) = p.build() {
        w.paint_path(path, color)
    }
}
fn paint(reached: f32, zero: Point<Pixels>, w: &mut Window) {
    let last = (STEPS - 1) as f32;
    let dim = rgb(0x3F4756);
    // The trunk goes on next to the branch.
    let (out, back) = (TREES as f32 - 1., THEME as f32);
    let [a, b] = [way(out), way(back)];
    w.paint_quad(fill(
        Bounds::new(
            zero + point(px(a.x - 1.), px(a.y)),
            size(px(2.), px(b.y - a.y)),
        ),
        dim,
    ));
    stroke(zero, 0., last, dim, w);
    let half = [0., out + 0.5, back - 0.5, last];
    for (i, ends) in half.windows(2).enumerate() {
        let lit = rgb(if i == 1 { MINT } else { TRUNK });
        stroke(zero, ends[0], ends[1].min(reached), lit, w)
    }
    for step in 1..STEPS {
        let s = step as f32;
        let at = way(s);
        let here = (1. - (reached - s).abs()).max(0.);
        let lit = reached >= s - 0.02;
        let r = lerp(4.5, 6.5, here);
        let dot = |r: f32| {
            let corner = zero + point(px(at.x - r), px(at.y - r));
            Bounds::new(corner, size(px(r * 2.), px(r * 2.)))
        };
        let ring = if lit { color(s) } else { dim };
        let inside = if lit && here < 0.5 { ring } else { rgb(DEEP) };
        // A gap in the line around each of them.
        w.paint_quad(fill(dot(r + 2.), rgb(DEEP)).corner_radii(px(r + 2.)));
        w.paint_quad(quad(
            dot(r),
            px(r),
            inside,
            px(2.),
            ring,
            BorderStyle::Solid,
        ))
    }
}

impl Browser {
    /// `part` is how much of it is in the window.
    pub(super) fn rail(&self, part: f32, w: &mut Window, cx: &mut Cx) -> Div {
        let step = self.intro.step;
        let reached = theme::distance("intro-reached", step as f32, w);
        let rows = NAMES.into_iter().enumerate().map(|(i, name)| {
            let n = i + 1;
            let on = n == step;
            let branch = match n {
                1 => Some(("main", TRUNK)),
                TREES => Some(("dev", MINT)),
                _ => None,
            };
            at(8., TOP + ROW * i as f32 + 1., RAIL - 16., ROW - 2.)
                .flex()
                .items_center()
                .pl(px(WORDS - 8.))
                .pr(px(10.))
                .rounded(px(6.))
                .text_size(px(13.))
                .text_color(chalk(if on {
                    0.96
                } else if n < step {
                    0.78
                } else {
                    0.58
                }))
                .id(("intro-step-name", n))
                .role(Role::Tab)
                .aria_label(tr(name))
                .aria_selected(on)
                .when_else(
                    on,
                    |d| d.bg(chalk(0.08)).font_weight(FontWeight::MEDIUM),
                    |d| d.hover(|s| s.bg(chalk(0.05))),
                )
                .child(div().flex_1().min_w_0().truncate().child(tr(name)))
                .children(branch.map(|(name, color)| {
                    div()
                        .flex_shrink_0()
                        .font_family(theme::MONO)
                        .text_size(px(11.))
                        .text_color(rgb(color))
                        .child(name)
                }))
                .on_click(cx.listener(move |app, _, _, cx| app.intro_to(n, cx)))
        });
        at(-RAIL * (1. - part), 0., RAIL, HEIGHT)
            .bg(rgb(DEEP))
            .border_r_1()
            .border_color(rgb(EDGE))
            .child(
                at(WORDS, ROOT.y - 19., RAIL - WORDS, 38.)
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Found"),
                    )
                    .child(
                        div()
                            .font_family(theme::MONO)
                            .text_size(px(11.))
                            .text_color(chalk(0.58))
                            .child(update::VERSION),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("intro-steps")
                    .role(Role::TabList)
                    .children(rows),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |room, _, w, _| paint(reached, room.origin, w),
                )
                .absolute()
                .inset_0(),
            )
    }
}
#[::core::prelude::v1::test]
fn the_branch_leaves_the_trunk_and_comes_back() {
    let x = |step: usize| way(step as f32).x;
    for step in 1..STEPS {
        let branch = (TREES..THEME).contains(&step);
        assert_eq!(x(step), ROOT.x + if branch { LANE } else { 0. }, "{step}");
    }
    assert!(way(STEPS as f32).y < HEIGHT);
}
