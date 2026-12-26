//! How Found moves: short, and never in the way. The next folder comes in from
//! the side you are heading to. gpui plays only these fades when macOS asks for
//! reduced motion, and nothing at all with animations turned off.
use super::*;
use std::time::Duration;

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
    still: bool,
) -> AnyElement {
    if still {
        return content.into_any_element();
    }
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
#[::core::prelude::v1::test]
fn curves_start_and_end_where_they_should() {
    for theme in all() {
        let ease = settle(theme.curve);
        assert!(ease(0.) < 0.01 && ease(1.) > 0.99);
        assert!(ease(0.5) > 0.5, "{} leaves late", theme.name);
    }
}
