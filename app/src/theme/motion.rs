//! How Found moves: short, and never in the way. The next folder comes in from
//! the side you are heading to. Reduce Motion leaves only short fades.
use super::*;
use std::{rc::Rc, time::Duration};

#[derive(Clone, Copy, PartialEq)]
enum Motion {
    Off,
    Fade,
    Full,
}

thread_local! {
    // Like the current Look, chosen once before drawing each window.
    static MOTION: Cell<Motion> = const { Cell::new(Motion::Full) };
}
pub fn begin_frame(still: bool, cx: &App) {
    MOTION.set(if still || cx.reduce_motion() {
        Motion::Off
    } else if platform::reduce_motion() {
        Motion::Fade
    } else {
        Motion::Full
    });
}

/// Whether things may travel across the window at all.
pub fn moves() -> bool {
    MOTION.get() == Motion::Full
}

/// Whether nothing may move or fade.
pub fn is_still() -> bool {
    MOTION.get() == Motion::Off
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Heading {
    #[default]
    Elsewhere,
    Inward,
    Outward,
}
/// Leaves at once and lands softly: the theme's own curve, solved for time.
fn settle(curve: [f32; 4]) -> impl Fn(f32) -> f32 {
    let [x1, y1, x2, y2] = curve;
    let along = |a: f32, b: f32, s: f32| {
        3. * (1. - s).powi(2) * s * a + 3. * (1. - s) * s * s * b + s.powi(3)
    };
    move |t| {
        if t <= 0. || t >= 1. {
            return t.clamp(0., 1.);
        }
        let (mut low, mut high) = (0f32, 1f32);
        for _ in 0..12 {
            let middle = (low + high) / 2.;
            if along(x1, x2, middle) < t {
                low = middle
            } else {
                high = middle
            }
        }
        along(y1, y2, (low + high) / 2.)
    }
}
/// Bring something in once. The key says which arrival it is, so that drawing
/// it again, or files changing in it, does not start it over.
pub fn arrive<T: Styled + IntoElement + 'static>(
    content: T,
    key: impl Into<ElementId>,
    from: Point<f32>,
    ms: u64,
) -> AnyElement {
    let (from, ms) = match MOTION.get() {
        Motion::Off => return content.into_any_element(),
        Motion::Fade => (point(0., 0.), ms.min(90)),
        Motion::Full => (from, ms),
    };
    let easing = settle(look().theme.curve);
    content
        .with_animation(
            key,
            Animation::new(Duration::from_millis(ms)).with_easing(easing),
            move |content, part| {
                let left = 1. - part;
                content
                    .opacity(part)
                    .relative()
                    .left(px(from.x * left))
                    .top(px(from.y * left))
            },
        )
        .into_any_element()
}
/// Leave text and hit targets fully visible while a new selection settles.
pub fn emphasize(element: Div, key: impl Into<ElementId>) -> AnyElement {
    if MOTION.get() == Motion::Off {
        return element.into_any_element();
    }
    let theme = look().theme;
    let duration = Duration::from_millis(theme.quick.min(110));
    element
        .with_animation(
            key,
            Animation::new(duration).with_easing(settle(theme.curve)),
            |d, part| d.opacity(0.72 + 0.28 * part),
        )
        .into_any_element()
}

trait Interpolate: Copy + PartialEq {
    fn toward(self, end: Self, amount: f32) -> Self;
}
impl Interpolate for f32 {
    fn toward(self, end: Self, amount: f32) -> Self {
        self + (end - self) * amount
    }
}
impl Interpolate for Rgba {
    fn toward(self, end: Self, amount: f32) -> Self {
        // Interpolate premultiplied colors so a transparent starting color
        // cannot darken the first frames of a hover.
        let a = self.a.toward(end.a, amount);
        if a == 0. {
            return part(end, 0.);
        }
        let mix = |x: f32, y: f32| (x * self.a).toward(y * end.a, amount) / a;
        Rgba {
            r: mix(self.r, end.r),
            g: mix(self.g, end.g),
            b: mix(self.b, end.b),
            a,
        }
    }
}

/// A reversible transition. Start at rest, and on a second click continue
/// from the visible value. No timers or frames remain after landing.
struct Tween<T> {
    from: T,
    to: T,
    since: Instant,
}
impl<T: Interpolate> Tween<T> {
    fn new(target: T, now: Instant) -> Self {
        Self {
            from: target,
            to: target,
            since: now,
        }
    }
    fn sample(&mut self, target: T, now: Instant, ms: u64, curve: [f32; 4]) -> T {
        if ms == 0 {
            *self = Self::new(target, now);
            return target;
        }
        let elapsed = now.duration_since(self.since);
        let value = if self.from == self.to || elapsed >= Duration::from_millis(ms) {
            self.from = self.to;
            self.to
        } else {
            let part = settle(curve)(elapsed.as_secs_f32() * 1000. / ms as f32);
            self.from.toward(self.to, part)
        };
        if target != self.to {
            self.from = value;
            self.to = target;
            self.since = now;
        }
        value
    }
    fn draw(&mut self, target: T, ms: u64, w: &Window) -> T {
        self.draw_along(target, ms, look().theme.curve, w)
    }
    fn draw_along(&mut self, target: T, ms: u64, curve: [f32; 4], w: &Window) -> T {
        let value = self.sample(target, Instant::now(), ms, curve);
        if value != target {
            w.request_animation_frame();
        }
        value
    }
}

/// A length that goes where it is told on the curve of the theme.
pub struct Glide {
    way: Tween<f32>,
    now: f32,
}
impl Glide {
    pub fn at(here: f32) -> Self {
        Self { way: Tween::new(here, Instant::now()), now: here }
    }
    /// Be there at once.
    pub fn put(&mut self, here: f32) {
        *self = Self::at(here)
    }
    /// One step closer. As long as it is not there, the window draws again.
    pub fn to(&mut self, there: f32, w: &Window) -> f32 {
        let ms = if moves() { look().theme.standard } else { 0 };
        self.now = self.way.draw(there, ms, w);
        self.now
    }
    pub fn now(&self) -> f32 {
        self.now
    }
}

/// Layout and hit testing use the same opening fraction. GPUI drops this
/// state with the window or section, including when a section is deleted.
pub fn opening(id: impl Into<ElementId>, open: bool, w: &mut Window) -> f32 {
    distance(id, f32::from(open), w)
}
pub fn distance(id: impl Into<ElementId>, target: f32, w: &mut Window) -> f32 {
    let theme = look().theme;
    travel(id, target, theme.standard, theme.curve, w)
}
fn travel(id: impl Into<ElementId>, target: f32, ms: u64, curve: [f32; 4], w: &mut Window) -> f32 {
    let ms = if moves() { ms } else { 0 };
    w.with_global_id(id.into(), |id, w| {
        w.with_element_state(id, |old: Option<Tween<f32>>, w| {
            let mut tween = old.unwrap_or_else(|| Tween::new(target, Instant::now()));
            (tween.draw_along(target, ms, curve, w), tween)
        })
    })
}

/// Rows are to be followed with the eye. On the curve of a theme most of the
/// way is over within two frames, so these set off more gently.
const FOLD: [f32; 4] = [0.4, 0.1, 0.2, 1.];
/// How far a group of rows is open, for `drawer` and `disclosure`.
pub fn unfolding(id: impl Into<ElementId>, open: bool, w: &mut Window) -> f32 {
    let ms = look().theme.standard * 4 / 3;
    travel(id, f32::from(open), ms, FOLD, w)
}
/// How much is left to see of a row that slides under the heading. It is gone
/// before the edge cuts through its name.
fn emerged(top: f32, height: f32, hidden: f32) -> f32 {
    (1. + (top - hidden) / (height * 0.6).max(1.)).clamp(0., 1.)
}
/// Rows, each with its height, that come out from under their heading and go
/// back there, one after the other. What is below moves along with them.
pub fn drawer(id: impl Into<ElementId>, open: f32, rows: Vec<(f32, AnyElement)>) -> Stateful<Div> {
    let height: f32 = rows.iter().map(|(h, _)| h).sum();
    let hidden = height * (1. - open);
    let mut top = 0.;
    let rows = rows.into_iter().map(|(h, row)| {
        let part = emerged(top, h, hidden);
        top += h;
        div().flex_shrink_0().h(px(h)).opacity(part).child(row)
    });
    let rows: Vec<_> = rows.collect();
    div()
        .id(id)
        .flex_shrink_0()
        .overflow_hidden()
        .h(px(height - hidden))
        .child(
            div()
                .flex()
                .flex_col()
                .relative()
                .top(px(-hidden))
                .h(px(height))
                .children(rows),
        )
}
/// The arrow of a group: to the right when closed, down when open, and it
/// turns with the rows in between.
pub fn disclosure(open: f32, color: Rgba) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, w, _| {
            let (sin, cos) = (open * std::f32::consts::FRAC_PI_2).sin_cos();
            let middle = bounds.center();
            let to = |x: f32, y: f32| middle + point(px(x * cos - y * sin), px(x * sin + y * cos));
            let mut p = PathBuilder::stroke(px(1.3));
            if let PathStyle::Stroke(line) = &mut p.style {
                line.line_cap = LineCap::Round;
                line.line_join = LineJoin::Round;
            }
            p.move_to(to(-1.7, -3.4));
            p.line_to(to(1.7, 0.));
            p.line_to(to(-1.7, 3.4));
            if let Ok(path) = p.build() {
                w.paint_path(path, color)
            }
        },
    )
    .size(px(10.))
    .flex_shrink_0()
}

/// An arrow going round, to read something again. While `busy` it turns, and it
/// always ends upright after a whole round, so even a short reading is seen.
#[derive(IntoElement)]
pub struct Turning {
    pub id: ElementId,
    pub busy: bool,
    pub color: Rgba,
}
const ROUND: f32 = 0.8;
/// The rounds since it began, and in which one it is to end.
#[derive(Clone, Copy)]
struct Turns {
    since: Instant,
    last: Option<f32>,
}
impl Turns {
    /// Which part of a round it has gone, or nothing once it is at rest.
    fn part(&mut self, busy: bool, now: Instant) -> Option<f32> {
        let rounds = now.duration_since(self.since).as_secs_f32() / ROUND;
        if busy {
            self.last = None
        } else if self.last.is_none() {
            self.last = Some(rounds.ceil().max(1.))
        }
        self.last.is_none_or(|last| rounds < last).then(|| rounds.fract())
    }
}
impl RenderOnce for Turning {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        let Self { id, busy, color } = self;
        let part = w.with_global_id(id, |id, w| {
            w.with_element_state(id, |turns: Option<Option<Turns>>, w| {
                let now = Instant::now();
                let begun = || busy.then_some(Turns { since: now, last: None });
                let mut turns = turns.flatten().or_else(begun).filter(|_| moves());
                let part = turns.as_mut().and_then(|turns| turns.part(busy, now));
                if part.is_some() {
                    w.request_animation_frame()
                }
                (part.unwrap_or(0.), turns.filter(|_| part.is_some()))
            })
        });
        arrow_around(part, color)
    }
}
fn arrow_around(part: f32, color: Rgba) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, w, _| {
            const SIDE: f32 = 4.6;
            const GAP: f32 = 0.9;
            let turn = part * std::f32::consts::TAU;
            let middle = bounds.center();
            let to = |x: f32, y: f32| {
                let (sin, cos) = turn.sin_cos();
                middle + point(px(x * cos - y * sin), px(x * sin + y * cos))
            };
            let on = |angle: f32| to(SIDE * angle.cos(), SIDE * angle.sin());
            // From the upper right, where the arrow is, around to there.
            let start = -std::f32::consts::FRAC_PI_4;
            let mut p = PathBuilder::stroke(px(1.2));
            if let PathStyle::Stroke(line) = &mut p.style {
                line.line_cap = LineCap::Round;
                line.line_join = LineJoin::Round;
            }
            const STEPS: usize = 32;
            for n in 0..=STEPS {
                let along = n as f32 / STEPS as f32 * (std::f32::consts::TAU - GAP);
                let at = on(start + GAP + along);
                if n == 0 { p.move_to(at) } else { p.line_to(at) }
            }
            let tip = SIDE * std::f32::consts::FRAC_1_SQRT_2;
            p.move_to(to(tip, -tip - 2.9));
            p.line_to(to(tip, -tip));
            p.line_to(to(tip - 2.9, -tip));
            if let Ok(path) = p.build() {
                w.paint_path(path, color)
            }
        },
    )
    .size(px(14.))
    .flex_shrink_0()
}

/// Keep hover local to the control so identically named buttons in different
/// panes are independent. Never move the target under the pointer.
#[derive(IntoElement)]
pub struct Highlight {
    control: Stateful<Div>,
    base: Rgba,
    tint: Rgba,
    selected: bool,
}
pub trait HighlightExt {
    fn highlight(self, base: Rgba, tint: Rgba, selected: bool) -> Highlight;
}
impl HighlightExt for Stateful<Div> {
    fn highlight(self, base: Rgba, tint: Rgba, selected: bool) -> Highlight {
        Highlight {
            control: self,
            base,
            tint,
            selected,
        }
    }
}
impl Styled for Highlight {
    fn style(&mut self) -> &mut StyleRefinement {
        self.control.style()
    }
}
impl RenderOnce for Highlight {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        let Self {
            control,
            base,
            tint,
            selected,
        } = self;
        let id = Element::id(&control).unwrap();
        let (hover, color) = w.with_global_id(id, |id, w| {
            w.with_element_state(id, |old: Option<(Rc<Cell<bool>>, Tween<Rgba>)>, w| {
                let (hover, mut tween) = old.unwrap_or_else(|| {
                    (
                        Rc::new(Cell::new(false)),
                        Tween::new(if selected { tint } else { base }, Instant::now()),
                    )
                });
                let ms = match MOTION.get() {
                    Motion::Off => 0,
                    Motion::Fade => 80,
                    Motion::Full => look().theme.quick,
                };
                let color = tween.draw(if selected || hover.get() { tint } else { base }, ms, w);
                ((hover.clone(), color), (hover, tween))
            })
        });
        let view = w.current_view();
        control.bg(color).on_hover(move |inside, _, cx| {
            if hover.replace(*inside) != *inside && !selected && base != tint {
                cx.notify(view)
            }
        })
    }
}

#[::core::prelude::v1::test]
fn curves_start_and_end_where_they_should() {
    for theme in all() {
        let ease = settle(theme.curve);
        assert!(ease(0.) < 0.01 && ease(1.) > 0.99);
        assert!(ease(0.5) > 0.5, "{} leaves late", theme.name);
    }
}

#[::core::prelude::v1::test]
fn reversing_continues_from_the_visible_position_and_stops() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    for theme in all() {
        let mut slide = Tween::new(0f32, start);
        let mut sample = |target, time| slide.sample(target, at(time), 200, theme.curve);
        assert_eq!(sample(1., 0), 0.);
        let halfway = sample(1., 65);
        assert!(halfway > 0. && halfway < 1.);
        assert_eq!(sample(0., 65), halfway);
        assert!(sample(0., 80) < halfway);
        assert_eq!(sample(0., 265), 0.);
        assert_eq!(sample(0., 300), 0.);
        assert_eq!(slide.sample(1., at(310), 0, theme.curve), 1.);
        assert_eq!(slide.sample(1., at(311), 200, theme.curve), 1.);
    }
}
#[::core::prelude::v1::test]
fn an_arrow_ends_with_a_whole_round() {
    let since = Instant::now();
    let at = |rounds: f32| since + Duration::from_secs_f32(rounds * ROUND);
    let mut turns = Turns { since, last: None };
    assert!(turns.part(true, at(0.1)).is_some());
    // Done at once, and still all the way around.
    assert!(turns.part(false, at(0.2)).is_some() && turns.part(false, at(0.9)).is_some());
    // Asked again before that was over.
    assert!(turns.part(true, at(0.95)).is_some() && turns.part(true, at(2.5)).is_some());
    assert!(turns.part(false, at(2.6)).is_some() && turns.part(false, at(2.9)).is_some());
    assert!(turns.part(false, at(3.01)).is_none());
}
#[::core::prelude::v1::test]
fn rows_leave_from_the_top_and_stay_whole_when_open() {
    let part = |n: usize, open: f32| emerged(n as f32 * 28., 28., 3. * 28. * (1. - open));
    for n in 0..3 {
        assert_eq!(part(n, 1.), 1.);
        assert_eq!(part(n, 0.), 0.);
    }
    let half: Vec<_> = (0..3).map(|n| part(n, 0.5)).collect();
    assert!(half[0] == 0. && half[1] > 0. && half[1] < 1. && half[2] == 1.);
}
#[::core::prelude::v1::test]
fn transparent_highlights_keep_their_color() {
    let white = rgb(0xffffff);
    assert_eq!(rgba(0).toward(white, 0.5), part(white, 0.5));
    assert_eq!(white.toward(rgba(0), 0.5), part(white, 0.5));
    assert_eq!(rgba(0).toward(rgba(0), 0.5), rgba(0));
}
