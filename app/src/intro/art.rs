//! What the introduction is drawn with: the folder and the file of Found's
//! icon as shapes that can move, and the small things the scenes are made of.
use super::*;
use std::sync::LazyLock;

pub const PAPER: u32 = 0xF7F7FA;
pub const SHADE: u32 = 0xC9CAD4;
pub const EMBER: u32 = 0xFF8F5C;
pub const FLAME: u32 = 0xF0371F;

/// How far `t` is between two moments, from 0 to 1.
pub fn span(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0., 1.)
}
pub fn lerp(a: f32, b: f32, part: f32) -> f32 {
    a + (b - a) * part
}
/// Leaves at once, lands softly.
pub fn land(x: f32) -> f32 {
    1. - (1. - x).powi(3)
}
/// Starts and ends at rest.
pub fn glide(x: f32) -> f32 {
    if x < 0.5 {
        4. * x.powi(3)
    } else {
        1. - (2. - 2. * x).powi(3) / 2.
    }
}
/// Goes a little too far and comes back.
pub fn spring(x: f32) -> f32 {
    const PULL: f32 = 1.5;
    1. + (PULL + 1.) * (x - 1.).powi(3) + PULL * (x - 1.).powi(2)
}
/// Up and down again once.
pub fn bump(x: f32) -> f32 {
    (x * std::f32::consts::PI).sin()
}
pub fn at(x: f32, y: f32, w: f32, h: f32) -> Div {
    div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
}
pub fn chalk(alpha: f32) -> Rgba {
    Rgba {
        a: alpha,
        ..rgb(0xFFFFFF)
    }
}
fn down(from: u32, to: u32, alpha: f32) -> Background {
    let stop = |c, at| linear_color_stop(Rgba { a: alpha, ..rgb(c) }, at);
    linear_gradient(180., stop(from, 0.), stop(to, 1.))
}
pub fn ground() -> Background {
    down(0x3D3E48, 0x17171B, 1.)
}

/// From the 1024 points the icon is drawn in to the window.
#[derive(Clone, Copy)]
struct Map {
    /// Where the middle of the folder is.
    center: Point<Pixels>,
    scale: f32,
}
impl Map {
    fn to(self, x: f32, y: f32) -> Point<Pixels> {
        self.center + point(px((x - 512.) * self.scale), px((y - 560.) * self.scale))
    }
}
/// A page with its corner folded, turned around its middle. In its own points
/// it is 330 wide and 550 high, as in the icon.
struct Page {
    middle: Point<Pixels>,
    scale: f32,
    degrees: f32,
}
impl Page {
    fn to(&self, x: f32, y: f32) -> Point<Pixels> {
        let (sin, cos) = self.degrees.to_radians().sin_cos();
        let (x, y) = ((x - 165.) * self.scale, (y - 275.) * self.scale);
        self.middle + point(px(x * cos - y * sin), px(x * sin + y * cos))
    }
    fn paint(&self, high: f32, colors: [u32; 2], fold: u32, alpha: f32, w: &mut Window) {
        const R: f32 = 34.;
        let mut p = PathBuilder::fill();
        p.move_to(self.to(R, 0.));
        p.line_to(self.to(204., 0.));
        p.line_to(self.to(330., 126.));
        p.line_to(self.to(330., high - R));
        p.curve_to(self.to(330. - R, high), self.to(330., high));
        p.line_to(self.to(R, high));
        p.curve_to(self.to(0., high - R), self.to(0., high));
        p.line_to(self.to(0., R));
        p.curve_to(self.to(R, 0.), self.to(0., 0.));
        p.close();
        if let Ok(path) = p.build() {
            w.paint_path(path, down(colors[0], colors[1], alpha))
        }
        let mut p = PathBuilder::fill();
        p.move_to(self.to(204., 0.));
        p.line_to(self.to(330., 126.));
        p.line_to(self.to(204. + R, 126.));
        p.curve_to(self.to(204., 126. - R), self.to(204., 126.));
        p.close();
        if let Ok(path) = p.build() {
            w.paint_path(path, down(fold, fold, alpha))
        }
    }
}
/// One of the files that lie around before Found tidies up.
struct Stray {
    from: Point<f32>,
    turn: f32,
    size: f32,
    leaves: f32,
}
const STRAYS: usize = 36;
/// When the first and the last of them are on their way.
const SWEEP: [f32; 2] = [1.0, 2.0];
const FLIGHT: f32 = 0.65;
pub const FILE_RISES: f32 = 2.75;

/// Scattered, but the same way every time.
fn stray(i: usize) -> Stray {
    let chance = |n: usize| {
        let x = ((i * 7 + n) as f32 * 12.9898).sin() * 43758.547;
        x - x.floor()
    };
    // Evenly around the folder, so no side stays empty.
    let angle = (i as f32 + chance(1) * 0.8) / STRAYS as f32 * std::f32::consts::TAU * 3.;
    let far = lerp(0.36, 1., chance(2));
    Stray {
        from: point(
            0.5 + 0.56 * far * angle.cos(),
            0.46 + 0.56 * far * angle.sin(),
        ),
        turn: lerp(-40., 40., chance(3)),
        size: lerp(0.08, 0.13, chance(4)),
        leaves: lerp(SWEEP[0], SWEEP[1], chance(5)),
    }
}

/// The icon as it is at one moment.
#[derive(Clone, Copy)]
pub struct Emblem {
    pub center: Point<f32>,
    pub scale: f32,
    /// How far the file is out of the folder: 0 inside, 1 as in the icon.
    pub out: f32,
    pub alpha: f32,
    /// Seconds into the opening, while files are still flying around.
    pub sweep: Option<f32>,
}
impl Emblem {
    /// The opening: loose files come together and one comes out of them.
    pub fn opening(t: f32, center: Point<f32>, scale: f32) -> Self {
        let swallowed = span(t, SWEEP[0] + FLIGHT, SWEEP[1] + FLIGHT);
        let full = 0.05 * swallowed * (1. - land(span(t, FILE_RISES, FILE_RISES + 0.3)));
        let shiver = if swallowed > 0. && swallowed < 1. {
            0.012 * (t * 34.).sin()
        } else {
            0.
        };
        let here = land(span(t, 0.2, 0.8));
        Self {
            center: point(center.x, center.y + 10. * (1. - here)),
            scale: scale * (lerp(0.86, 1., here) + full + shiver),
            out: spring(span(t, FILE_RISES, FILE_RISES + 0.6)),
            alpha: here,
            sweep: (t < SWEEP[1] + FLIGHT).then_some(t),
        }
    }
    fn paint(self, room: Bounds<Pixels>, w: &mut Window) {
        let map = Map {
            center: room.origin + point(px(self.center.x), px(self.center.y)),
            scale: self.scale,
        };
        let s = self.scale;
        let around = |x: f32, y: f32, wide: f32, high: f32| {
            Bounds::new(map.to(x, y), size(px(wide * s), px(high * s)))
        };
        let shadow = |alpha: f32, blur: f32, color: u32| BoxShadow {
            color: Hsla::from(Rgba {
                a: alpha,
                ..rgb(color)
            }),
            offset: point(px(0.), px(0.)),
            blur_radius: px(blur * s),
            spread_radius: px(0.),
            inset: false,
        };
        // The glow of the one file that matters.
        let glow = self.out.clamp(0., 1.);
        if glow > 0. {
            w.paint_drop_shadows(
                around(330., 240., 380., 420.),
                Corners::all(px(190. * s)),
                &[shadow(0.34 * glow, 190., EMBER)],
            );
        }
        const R: f32 = 52.;
        let mut p = PathBuilder::fill();
        p.move_to(map.to(212., 730.));
        p.line_to(map.to(212., 348. + R));
        p.curve_to(map.to(212. + R, 348.), map.to(212., 348.));
        p.line_to(map.to(410., 348.));
        p.curve_to(map.to(447., 363.), map.to(432., 348.));
        p.line_to(map.to(477., 393.));
        p.curve_to(map.to(514., 408.), map.to(492., 408.));
        p.line_to(map.to(812. - R, 408.));
        p.curve_to(map.to(812., 408. + R), map.to(812., 408.));
        p.line_to(map.to(812., 730.));
        p.close();
        if let Ok(path) = p.build() {
            w.paint_path(path, down(0x8B8C98, 0x62636E, 1.))
        }
        if let Some(t) = self.sweep {
            self.strays(t, map, room, w)
        }
        if self.out > 0. {
            // It stands up straight inside and leans once it is out.
            Page {
                middle: map.to(lerp(512., 519., self.out), lerp(790., 479., self.out)),
                scale: s,
                degrees: 8. * self.out,
            }
            .paint(
                lerp(250., 550., self.out.min(1.)),
                [EMBER, FLAME],
                0xFFC4A6,
                1.,
                w,
            );
        }
        let front = around(212., 496., 600., 294.);
        w.paint_drop_shadows(
            front,
            Corners::all(px(56. * s)),
            &[shadow(0.4, 30., 0x000000)],
        );
        w.paint_quad(quad(
            front,
            px(56. * s),
            down(PAPER, SHADE, 1.),
            px((3. * s).max(0.5)),
            chalk(0.7),
            BorderStyle::Solid,
        ));
    }
    fn strays(self, t: f32, map: Map, room: Bounds<Pixels>, w: &mut Window) {
        let mouth = map.to(512., 470.);
        for i in 0..STRAYS {
            let s = stray(i);
            let shown = land(span(t, i as f32 * 0.012, 0.5 + i as f32 * 0.012));
            let part = span(t, s.leaves, s.leaves + FLIGHT).powf(1.7);
            if part >= 1. || shown <= 0. {
                continue;
            }
            // Idle they drift, slowly, each its own way.
            let drift = (t * 0.9 + i as f32).sin() * 5.;
            let from = room.origin
                + point(
                    room.size.width * s.from.x + px(drift),
                    room.size.height * s.from.y + px(-drift * 0.6),
                );
            // Over the edge of the folder and down into it.
            let over = point(
                from.x + (mouth.x - from.x) * 0.72,
                mouth.y - px(1500. * self.scale * 0.42),
            );
            let mix = |a: Pixels, b: Pixels, c: Pixels| {
                let q = 1. - part;
                a * (q * q) + b * (2. * q * part) + c * (part * part)
            };
            let spread = px((i as f32 % 7. - 3.) * 62. * self.scale);
            let page = Page {
                middle: point(
                    mix(from.x, over.x, mouth.x + spread),
                    mix(from.y, over.y, mouth.y),
                ),
                scale: lerp(s.size, self.scale * 0.42, part),
                degrees: s.turn * (1. - part) + drift * 0.8,
            };
            let gray = [0xA9AAB8, 0x8D8E9C, 0xBFC0CC][i % 3];
            page.paint(
                430.,
                [gray, 0x777885],
                0xDCDDE6,
                shown * lerp(0.5, 0.95, part),
                w,
            )
        }
    }
    pub fn show(self) -> Div {
        div().absolute().inset_0().opacity(self.alpha).child(
            canvas(|_, _, _| {}, move |room, _, w, _| self.paint(room, w))
                .absolute()
                .size_full(),
        )
    }
}

fn drawing(svg: &str) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.as_bytes().to_vec()))
}
/// A file standing still, `wide` points across.
pub fn page(wide: f32, chosen: bool) -> Img {
    static PAGES: LazyLock<[Arc<Image>; 2]> = LazyLock::new(|| {
        [("e9eaf0", "b4b5c2", "ffffff"), ("ff8f5c", "f0371f", "ffc4a6")].map(|(top, end, fold)| {
            drawing(&format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="264" height="344" viewBox="0 0 330 430">
                <linearGradient id="g" x2="0" y2="1"><stop stop-color="#{top}"/><stop offset="1" stop-color="#{end}"/></linearGradient>
                <path fill="url(#g)" d="M34 0H204L330 126V396A34 34 0 0 1 296 430H34A34 34 0 0 1 0 396V34A34 34 0 0 1 34 0Z"/>
                <path fill="#{fold}" d="M204 0L330 126H238A34 34 0 0 1 204 92Z"/></svg>"##
            ))
        })
    });
    img(PAGES[usize::from(chosen)].clone())
        .w(px(wide))
        .h(px(wide * 430. / 330.))
        .flex_shrink_0()
}
/// The same, placed by its middle.
pub fn page_at(x: f32, y: f32, wide: f32, chosen: bool) -> Div {
    let high = wide * 430. / 330.;
    at(x - wide / 2., y - high / 2., wide, high).child(page(wide, chosen))
}
/// The arrow of the mouse, by its tip.
pub fn pointer(x: f32, y: f32) -> Div {
    static ARROW: LazyLock<Arc<Image>> = LazyLock::new(|| {
        drawing(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="88" height="120" viewBox="0 0 22 30">
            <path fill="#111" stroke="#fff" stroke-width="1.8" stroke-linejoin="round" d="M2 2V22.5L6.8 18L10 26L13.6 24.5L10.4 16.8H17Z"/></svg>"##,
        )
    });
    at(x - 1.5, y - 1.5, 17., 23.).child(img(ARROW.clone()).size_full())
}
const KEY: f32 = 46.;
/// The keys of a shortcut next to each other, around `x`. All go down together.
pub fn keys(labels: &[&'static str], x: f32, y: f32, down_by: f32) -> Div {
    let gap = 8.;
    let wide = labels.len() as f32 * (KEY + gap) - gap;
    at(x - wide / 2., y, wide, KEY + 4.)
        .flex()
        .gap(px(gap))
        .children(labels.iter().map(|label| {
            div()
                .relative()
                .top(px(3. * down_by))
                .size(px(KEY))
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(11.))
                .bg(down(
                    if down_by > 0.5 { 0xE4E5EC } else { PAPER },
                    SHADE,
                    1.,
                ))
                .shadow(vec![BoxShadow {
                    color: rgb(0x85869A).into(),
                    offset: point(px(0.), px(4. - 3. * down_by)),
                    blur_radius: px(0.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .text_size(px(19.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(0x2A2B33))
                .child(*label)
        }))
}
#[::core::prelude::v1::test]
fn movements_begin_and_end_where_they_should() {
    for ease in [land, glide, spring] {
        assert!(ease(0.).abs() < 0.001 && (ease(1.) - 1.).abs() < 0.001);
    }
    assert_eq!((span(1., 2., 3.), span(9., 2., 3.)), (0., 1.));
}
#[::core::prelude::v1::test]
fn every_loose_file_is_in_the_folder_before_one_comes_out() {
    for i in 0..STRAYS {
        assert!(stray(i).leaves + FLIGHT <= FILE_RISES);
    }
    let done = Emblem::opening(10., point(0., 0.), 1.);
    assert!(done.sweep.is_none() && done.out == 1. && done.alpha == 1.);
    assert_eq!(done.scale, 1.);
}
