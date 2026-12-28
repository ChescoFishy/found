//! Back and forward with two fingers, as between the pages of a browser. An
//! arrow follows the fingers in from the side; letting go once it is all the
//! way in goes there, and moving back first calls it off.
use super::*;
use theme::look;

/// How far the fingers go before it is clear where they are heading.
const CLEAR: f32 = 6.;
/// How far they go for the arrow to be all the way in.
const ENOUGH: f32 = 80.;
const SIZE: f32 = 36.;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    Unsure,
    /// Forward, or else back.
    Going(bool),
    /// It was going, and the fingers are gone. What still rolls on is its own.
    Over,
    /// Scrolling, which is none of our business.
    Elsewhere,
}
/// The fingers on the trackpad, from when they touch it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Swipe {
    pane: usize,
    /// Whether back and forward lead anywhere, as it was at the start.
    leads: [bool; 2],
    moved: [f32; 2],
    way: Way,
}
impl Swipe {
    fn new(pane: usize, leads: [bool; 2]) -> Self {
        Self {
            pane,
            leads,
            moved: [0.; 2],
            way: Way::Unsure,
        }
    }
    /// The fingers moved. Whether that was for the swipe, and not to scroll.
    fn follow(&mut self, [x, y]: [f32; 2]) -> bool {
        self.moved[0] += x;
        self.moved[1] += y;
        let [x, y] = self.moved;
        if self.way == Way::Unsure && x.abs().max(y.abs()) >= CLEAR {
            let forward = x < 0.;
            let sideways = x.abs() > 1.5 * y.abs();
            self.way = if sideways && self.leads[usize::from(forward)] {
                Way::Going(forward)
            } else {
                Way::Elsewhere
            }
        }
        matches!(self.way, Way::Going(_))
    }
    /// Which way, and how much of the arrow is in: all of it is 1.
    fn going(&self) -> Option<(bool, f32)> {
        let Way::Going(forward) = self.way else {
            return None;
        };
        let x = self.moved[0];
        let far = if forward { -x } else { x };
        Some((forward, (far / ENOUGH).clamp(0., 1.)))
    }
    /// The fingers let go: which way to go, if they went far enough.
    fn end(&mut self) -> Option<bool> {
        let going = self.going();
        self.way = if going.is_some() {
            Way::Over
        } else {
            Way::Elsewhere
        };
        going.filter(|(_, part)| *part >= 1.).map(|(way, _)| way)
    }
}
impl Pane {
    /// Whether a swipe back or forward has somewhere to go. What can still
    /// scroll that way does so first.
    fn leads(&self) -> [bool; 2] {
        let ends = match self.opts.mode {
            1 if !self.rows.is_empty() => Some(&self.sideways),
            2 if self.shows_columns() => Some(&self.across),
            _ => None,
        };
        let ends = ends.map_or([true; 2], |scroll| {
            let x = f32::from(scroll.offset().x);
            let most = f32::from(scroll.max_offset().x);
            [x > -1., x < 1. - most]
        });
        [false, true].map(|way| ends[usize::from(way)] && self.history.can(way))
    }
}
impl Browser {
    /// Feels for swipes over a pane, before anything in it scrolls.
    pub fn swipes(&self, i: usize, cx: &mut Cx) -> impl IntoElement {
        let feel = cx.listener(move |app, (e, over): &(ScrollEvent, bool), w, cx| {
            app.swiped(i, *over, e, w, cx)
        });
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, place, w, _| {
                w.on_mouse_event(move |e: &ScrollEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture {
                        feel(&(e.clone(), place.should_handle_scroll(w)), w, cx)
                    }
                })
            },
        )
        .absolute()
        .inset_0()
    }
    fn swiped(&mut self, i: usize, over: bool, e: &ScrollEvent, w: &mut Window, cx: &mut Cx) {
        let ScrollDelta::Pixels(delta) = e.delta else {
            return;
        };
        if e.touch_phase == TouchPhase::Started {
            if over {
                let free = self.grab.is_none() && !cx.has_active_drag();
                self.swipe = (free && platform::swipes_between_pages())
                    .then(|| self.panes.get(i).map(|p| Swipe::new(i, p.leads())))
                    .flatten()
            } else if self.swipe.is_some_and(|s| s.pane == i) {
                self.swipe = None
            }
        }
        let Some(mut swipe) = self.swipe.filter(|s| s.pane == i) else {
            return;
        };
        let before = swipe.going();
        if e.touch_phase == TouchPhase::Ended {
            // The lists hear of this too: they wait for the end of a scroll.
            let way = swipe.end();
            self.swipe = Some(swipe);
            if let Some(forward) = way {
                self.leave_field(w, cx);
                self.activate(i, cx);
                self.run(if forward { "Forward" } else { "Back" }, w, cx)
            }
        } else {
            match platform::scrolling() {
                platform::Scrolling::Rolling => {
                    if swipe.way == Way::Over {
                        cx.stop_propagation()
                    }
                    return;
                }
                platform::Scrolling::Called => self.swipe = None,
                // Another device: that swipe is long gone.
                _ if swipe.way == Way::Over => self.swipe = None,
                platform::Scrolling::Fingers => {
                    if swipe.follow([delta.x.into(), delta.y.into()]) {
                        cx.stop_propagation()
                    }
                    self.swipe = Some(swipe)
                }
            }
        }
        if self.swipe.and_then(|s| s.going()) != before {
            cx.notify()
        }
    }
    /// The arrow at the side of a pane while a swipe goes on.
    pub fn swipe_arrow(&self, i: usize) -> Option<Div> {
        let swipe = self.swipe.filter(|s| s.pane == i)?;
        let (forward, part) = swipe.going().filter(|(_, part)| *part > 0.)?;
        let t = look();
        let (back, ink) = if part >= 1. {
            (t.accent, t.on_accent)
        } else {
            (t.panel, t.soft)
        };
        let side = px(part * (SIZE + 14.) - SIZE);
        let symbol = if forward {
            "chevron.right"
        } else {
            "chevron.left"
        };
        let arrow = view::row()
            .justify_center()
            .size(px(SIZE))
            .rounded_full()
            .bg(back)
            .border_1()
            .border_color(t.line)
            .shadow_md()
            .child(view::symbol(symbol, 15., ink));
        Some(
            view::row()
                .absolute()
                .top_0()
                .bottom_0()
                .when_else(forward, |d| d.right(side), |d| d.left(side))
                .opacity(part)
                .child(arrow),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn swipe(leads: [bool; 2], moves: &[[f32; 2]]) -> (Swipe, bool) {
        let mut swipe = Swipe::new(0, leads);
        let mut taken = false;
        for by in moves {
            taken = swipe.follow(*by)
        }
        (swipe, taken)
    }
    #[::core::prelude::v1::test]
    fn far_enough_goes_there_and_less_does_not() {
        let both = [true; 2];
        let (mut right, taken) = swipe(both, &[[4., 0.], [40., 3.], [50., 2.]]);
        assert!(taken);
        assert_eq!(right.end(), Some(false));
        assert_eq!(swipe(both, &[[-90., 5.]]).0.end(), Some(true));
        assert_eq!(swipe(both, &[[40., 0.]]).0.end(), None);
        assert_eq!(swipe(both, &[]).0.end(), None);
    }
    #[::core::prelude::v1::test]
    fn moving_back_calls_it_off() {
        let (mut s, taken) = swipe([true; 2], &[[120., 0.], [-60., 0.]]);
        assert!(taken);
        assert_eq!(s.going(), Some((false, 0.75)));
        assert_eq!(s.end(), None);
        // Past where it began it does not turn into the other way.
        let (mut s, _) = swipe([true; 2], &[[20., 0.], [-200., 0.]]);
        assert_eq!(s.going(), Some((false, 0.)));
        assert_eq!(s.end(), None);
    }
    #[::core::prelude::v1::test]
    fn scrolling_stays_scrolling() {
        // Down first, and only then to the side.
        let (mut s, taken) = swipe([true; 2], &[[1., 9.], [200., 0.]]);
        assert!(!taken);
        assert_eq!(s.end(), None);
        assert!(!swipe([true; 2], &[[8., 7.], [90., 0.]]).1);
        // Once it goes, a little up and down does not matter.
        assert!(swipe([true; 2], &[[8., 1.], [10., 60.]]).1);
    }
    #[::core::prelude::v1::test]
    fn nowhere_to_go_means_no_swipe() {
        let (mut s, taken) = swipe([false, true], &[[100., 0.]]);
        assert!(!taken && s.going().is_none());
        assert_eq!(s.end(), None);
        assert!(swipe([false, true], &[[-100., 0.]]).1);
    }
}
