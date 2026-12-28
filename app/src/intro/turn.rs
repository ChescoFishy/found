//! How the welcome becomes the one for developers. The folder takes its file
//! back in and bursts: a wave of code goes over the window and leaves it in
//! other colors, branches shoot out behind it, and once they are all back in
//! the folder it lets go of a file in the new color. Going back is only quick.
use super::*;

/// The middle of the large folder.
const HEART: Point<f32> = Point {
    x: WIDTH / 2.,
    y: 226.,
};
/// When it bursts, when the branches are drawn in, and when the file is out.
const BURST: f32 = 0.5;
const BACK: f32 = 1.6;
const OUT: f32 = 2.2;
const LONG: f32 = 3.6;
const SHORT: f32 = 1.6;
/// The wave is past the farthest corner then.
const FAR: f32 = 700.;

pub fn length(dev: bool) -> f32 {
    if dev {
        LONG
    } else {
        SHORT
    }
}
/// Where the clock of the hello is, whose words come up from 3.1 on.
pub fn clock(dev: bool, u: f32) -> f32 {
    3.1 + u - if dev { OUT + 0.1 } else { 0.45 }
}
/// How far the wave is.
fn wave(dev: bool, u: f32) -> f32 {
    if dev {
        let x = span(u, BURST, BURST + 1.05);
        FAR * (1. - (1. - x) * (1. - x))
    } else {
        FAR * (1. - glide(span(u, 0., 0.65)))
    }
}
pub fn emblem(dev: bool, u: f32) -> Emblem {
    let still = Emblem {
        center: HEART,
        scale: 0.33,
        ..Emblem::opening(OPENED, point(0., 0.), 1.)
    };
    if !dev {
        return Emblem {
            flat: 1. - span(u, 0.35, 0.65),
            scale: 0.33 * (1. - 0.06 * bump(span(u, 0.35, 0.75))),
            ..still
        };
    }
    // It holds its breath, bursts, and is full again when they are back.
    let held = glide(span(u, 0., BURST - 0.05)) * (1. - span(u, BURST - 0.05, BURST + 0.05));
    let shiver = 0.016 * held * (u * 70.).sin();
    let burst = bump(span(u, BURST - 0.02, BURST + 0.4));
    let full = land(span(u, BACK + 0.2, OUT)) * (1. - land(span(u, OUT, OUT + 0.3)));
    let x = span(u, OUT, OUT + 0.55);
    // A little too far and back.
    let out = 1. + 2.9 * (x - 1.).powi(3) + 1.9 * (x - 1.).powi(2);
    let inside = 1. - glide(span(u, 0., 0.32));
    Emblem {
        center: point(HEART.x + 260. * shiver, HEART.y + 7. * held),
        scale: 0.33 * (1. - 0.12 * held + 0.15 * burst + 0.05 * full + 0.4 * shiver),
        out: if u < OUT { inside } else { out },
        flat: span(u, BURST, BURST + 0.12),
        glow: 1. + 0.6 * held,
        ..still
    }
}
/// The words that were there, on their way out.
pub fn before(dev: bool, u: f32) -> Div {
    let part = 1. - land(span(u, 0., if dev { 0.35 } else { 0.25 }));
    let (title, about, ..) = hello_words(!dev);
    // Those of the usual one fall toward the folder that breathes in.
    let y = |y: f32| y - 26. * (1. - part);
    let line = |y: f32| at(0., y, WIDTH, 40.).flex().justify_center();
    // As they looked there.
    wear(!dev);
    let buttons = row()
        .gap(px(12.))
        .child(pill("skip-before", tr("Skip to Setup"), false))
        .child(pill("start-before", tr("See What’s Different"), true));
    let question = question("developer-before", !dev);
    wear(dev);
    div()
        .absolute()
        .inset_0()
        .opacity(part)
        .when(part <= 0., |d| d.invisible())
        .child(line(y(352.)).child(if dev {
            div()
                .text_size(px(34.))
                .font_weight(FontWeight::BOLD)
                .child(tr(title))
        } else {
            div()
                .font_family(theme::MONO)
                .text_size(px(30.))
                .child(tr(title))
        }))
        .child(
            line(y(400.))
                .text_size(px(15.))
                .text_color(chalk(0.72))
                .child(tr(about)),
        )
        .child(line(y(456.)).child(buttons))
        .child(line(y(536.)).child(question))
}

const SIGNS: &[u8] = b"01{}[]()<>/\\=+-*#;:&|!$_";
/// The same for the same, and otherwise anything, from 0 to 1.
fn chance(a: usize, b: usize, c: usize) -> f32 {
    let x = ((a * 127 + b * 311 + c * 74) as f32 * 0.129_898).sin() * 43_758.547;
    x - x.floor()
}
fn sign(n: f32) -> char {
    SIGNS[(n * SIGNS.len() as f32) as usize % SIGNS.len()] as char
}
/// Letters that are found one after another among others.
pub fn decoded(text: &str, part: f32) -> Div {
    let count = text.chars().count();
    let done = part * (count as f32 + 4.) - 4.;
    let turn = (part * 26.) as usize;
    row().children(text.chars().enumerate().map(|(i, letter)| {
        let known = i as f32 <= done || part >= 1.;
        let shown = if known || letter == ' ' {
            letter
        } else {
            sign(chance(i, turn, 3))
        };
        div()
            .when(!known, |d| d.text_color(rgb(MINT)))
            // A row leaves out a space that stands for itself.
            .child(if shown == ' ' { '\u{a0}' } else { shown }.to_string())
    }))
}

/// Everything behind the folder.
pub fn behind(dev: bool, u: f32) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |room, _, w, cx| {
            let zero = room.origin;
            let r = wave(dev, u);
            // The ground is that of the one it becomes. Outside of the wave is
            // still the other, or inside of it when it draws in.
            wear(!dev);
            let other = ground();
            wear(dev);
            let disc = |r: f32| {
                let corner = zero + point(px(HEART.x - r), px(HEART.y - r));
                Bounds::new(corner, size(px(2. * r), px(2. * r)))
            };
            if !dev {
                w.paint_quad(fill(disc(r), rgb(SLATE)).corner_radii(px(r)));
                return ring(disc(r), r, 2., 0.7 * span(r, 0., 80.), MINT, w);
            }
            w.paint_quad(fill(room, other));
            if r <= 0. {
                return;
            }
            w.paint_quad(fill(disc(r), rgb(SLATE)).corner_radii(px(r)));
            code(u, r, zero, w, cx);
            branches(u, zero, w);
            let fades = 1. - span(u, BURST + 0.5, BURST + 1.05);
            ring(disc(r), r, 3., fades, MINT, w);
            let second = r - 46. - 60. * span(u, BURST, BURST + 1.);
            if second > 0. {
                ring(disc(second), second, 1.5, 0.6 * fades, TRUNK, w)
            }
            // The light of the burst itself, and of the file at the end.
            let flash = 1. - land(span(u, BURST, BURST + 0.45));
            let flash_r = 40. + 190. * land(span(u, BURST, BURST + 0.4));
            glow(disc(flash_r), flash_r, 0.9 * flash, 0xFFFFFF, w);
            let last = span(u, OUT + 0.05, OUT + 0.75);
            let last_r = 60. + 170. * land(last);
            if last > 0. {
                ring(disc(last_r), last_r, 2., 0.7 * (1. - last), MINT, w)
            }
        },
    )
    .absolute()
    .inset_0()
}
fn faded(color: u32, a: f32) -> Rgba {
    Rgba { a, ..rgb(color) }
}
fn ring(at: Bounds<Pixels>, r: f32, wide: f32, alpha: f32, color: u32, w: &mut Window) {
    if alpha > 0. && r > 0. {
        w.paint_quad(quad(
            at,
            px(r),
            rgba(0),
            px(wide),
            faded(color, alpha),
            BorderStyle::Solid,
        ))
    }
}
fn glow(at: Bounds<Pixels>, r: f32, alpha: f32, color: u32, w: &mut Window) {
    if alpha > 0. {
        let light = BoxShadow {
            color: faded(color, alpha).into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(r * 0.5),
            spread_radius: px(-r * 0.25),
            inset: false,
        };
        w.paint_drop_shadows(at, Corners::all(px(r)), &[light])
    }
}

/// A sign and the space after it, as wide as the font makes them.
const CELL: Size<f32> = Size {
    width: 2. * 0.602 * SIGN,
    height: 23.,
};
const SIGN: f32 = 14.;
/// The front of the wave is made of signs that change as it goes by.
fn code(u: f32, r: f32, zero: Point<Pixels>, w: &mut Window, cx: &mut App) {
    const BEHIND: f32 = 190.;
    const AHEAD: f32 = 26.;
    if r - BEHIND > FAR {
        return;
    }
    let beat = (u * 16.) as usize;
    let calm = 1. - span(u, BURST + 0.85, BURST + 1.25);
    let across = (WIDTH / CELL.width) as usize + 1;
    for line in 0..(HEIGHT / CELL.height) as usize + 1 {
        let y = line as f32 * CELL.height + 4.;
        let mut text = String::with_capacity(across);
        let mut runs = Vec::with_capacity(across);
        let mut any = false;
        for i in 0..across {
            let x = i as f32 * CELL.width + 6.;
            let far = (x + 5. - HEART.x).hypot(y + 9. - HEART.y);
            let part = if far > r {
                1. - (far - r) / AHEAD
            } else {
                (1. - (r - far) / BEHIND).powi(2)
            };
            // Not everywhere, and brighter in some places.
            let there = chance(i, line, 1);
            let alpha = part.clamp(0., 1.) * calm * if there < 0.3 { 0. } else { there };
            any |= alpha > 0.02;
            text.push(sign(chance(i, line, beat + (there * 9.) as usize)));
            text.push(' ');
            let color = match (there * 40.) as usize % 5 {
                0 => TRUNK,
                1 => PAPER,
                _ => MINT,
            };
            runs.push(TextRun {
                len: 2,
                font: font(theme::MONO),
                color: faded(color, alpha).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            })
        }
        if !any {
            continue;
        }
        let shaped = w
            .text_system()
            .shape_line(text.into(), px(SIGN), &runs, None);
        let at = zero + point(px(6.), px(y));
        shaped
            .paint(at, px(CELL.height), TextAlign::Left, None, w, cx)
            .ok();
    }
}

/// How far apart the lanes are the branches run in.
const LANE: f32 = 31.;
const COLORS: [u32; 5] = [TRUNK, MINT, 0xB79AFF, 0xFFB668, 0xFF89B6];
/// Out of the folder to both sides, into lanes next to each other.
fn branches(u: f32, zero: Point<Pixels>, w: &mut Window) {
    if u > OUT {
        return;
    }
    for lane in -7..=12_i32 {
        for (side, way) in [(0, -1.), (1, 1.)] {
            let n = (lane + 7) as usize * 2 + side;
            let off = lane as f32 * LANE;
            let late = 0.012 * lane.unsigned_abs() as f32 + 0.12 * chance(n, side, 5);
            let to = land(span(u, BURST + 0.02 + late, BURST + 0.75 + late));
            let back = span(u, BACK + late * 0.6, BACK + 0.42 + late * 0.6).powi(3);
            let reach = to * (1. - back);
            if reach <= 0.01 {
                continue;
            }
            let color = rgb(COLORS[(lane.unsigned_abs() as usize + side * 2) % COLORS.len()]);
            // Where it leaves the trunk and where it is in its lane.
            let leaves = 74. + 44. * chance(n, 2, 8);
            let bend = 60. + off.abs() * 0.55;
            let end = WIDTH / 2. + 20.;
            let on = |far: f32| {
                let x = far * end;
                let y = off * glide(span(x, leaves, leaves + bend));
                zero + point(px(HEART.x + way * x), px(HEART.y + 12. + y))
            };
            let mut p = PathBuilder::stroke(px(2.));
            let parts = (reach * 40.).ceil().max(2.) as usize;
            p.move_to(on(0.));
            for i in 1..=parts {
                p.line_to(on(reach * i as f32 / parts as f32))
            }
            if let Ok(path) = p.build() {
                w.paint_path(path, color)
            }
            let mut dot = |at: Point<Pixels>, r: f32, inside: Rgba| {
                let r = px(r);
                let room = Bounds::new(at - point(r, r), size(r * 2., r * 2.));
                w.paint_quad(quad(room, r, inside, px(2.), color, BorderStyle::Solid))
            };
            let settled = (leaves + bend) / end;
            let mut at = settled + 0.03 + 0.1 * chance(n, 4, 2);
            while at < 1. {
                let size = land(span(reach, at, at + 0.05));
                if size > 0. {
                    dot(
                        on(at),
                        5. * size + 1.5 * bump(span(reach, at, at + 0.12)),
                        rgb(SLATE),
                    )
                }
                at += 0.12 + 0.16 * chance(n, (at * 100.) as usize, 6)
            }
            if to < 1. || back > 0. {
                dot(on(reach), 4., color)
            }
        }
    }
}

#[::core::prelude::v1::test]
fn it_begins_as_the_one_and_ends_as_the_other() {
    for dev in [false, true] {
        wear(dev);
        let (first, last) = (emblem(dev, 0.), emblem(dev, length(dev)));
        assert_eq!(
            (first.flat, last.flat),
            if dev { (0., 1.) } else { (1., 0.) }
        );
        for one in [first, last] {
            assert!((one.out - 1.).abs() < 0.001 && (one.scale - 0.33).abs() < 0.001);
            assert_eq!(one.center, HEART);
        }
        // The words are all there by then.
        assert!(clock(dev, length(dev)) >= OPENED - 0.01, "{dev}");
        let corner = HEART.x.hypot(HEIGHT - HEART.y);
        assert!(corner < FAR);
    }
    wear(false);
}
#[::core::prelude::v1::test]
fn letters_are_as_many_and_end_as_they_should() {
    for i in 0..500 {
        let n = chance(i, i * 3, i % 7);
        assert!((0. ..1.).contains(&n));
        assert!(SIGNS.contains(&(sign(n) as u8)));
    }
}
