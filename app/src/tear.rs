//! A tab in hand, from the moment it is pulled until it is let go of. It moves
//! within the strip it is in; pulled well away from there it hangs at the
//! pointer as a small window, and let go of like that it gets one of its own.
//! Over the top of another window it goes in among the tabs there at once, so
//! that one sees where it will be. With the only tab of a window it is the
//! window itself that goes there. Esc puts everything back.
use super::*;
use icons::Still;
use platform::windows;
use session::{Tab, TabId, Tabs};
use std::time::Duration;
use strip::{Face, HEIGHT};
use theme::Glide;
use view::*;

/// How far from a strip a tab has to be pulled to come out of it.
const PULL: f32 = 36.;
const CARD: Size<f32> = Size { width: 264., height: 178. };
const HEAD: f32 = 30.;
/// Around the card, for its shadow, and more of it below for the words.
const AROUND: f32 = 28.;
const BELOW: f32 = 62.;
const ROW: f32 = 20.;
const ROWS: usize = 7;
/// How much is left to see of a window whose only tab is in hand.
const SHADE: f32 = 0.45;

#[derive(Default)]
pub struct Carried(Option<Carry>);
impl Global for Carried {}
struct Carry {
    face: Face,
    /// The window it was pulled from, which hears of the pointer throughout.
    from: WindowId,
    /// At which part of its width it is held.
    part: f32,
    /// The window it is among the tabs of, and where the pointer is there.
    over: Option<(WindowId, f32)>,
    /// For the only tab of a window, where that was held.
    alone: Option<Point<Pixels>>,
    /// The picture at the pointer, once that is there.
    ghost: Option<WindowHandle<Ghost>>,
}
impl Carried {
    fn get(cx: &App) -> Option<&Carry> {
        cx.try_global::<Self>()?.0.as_ref()
    }
    pub fn id(cx: &App) -> Option<TabId> {
        Some(Self::get(cx)?.face.id)
    }
    /// The tab in hand if it is over the strip of this window, with where the
    /// pointer is and at which part of its width that holds it.
    pub fn over(window: WindowId, cx: &App) -> Option<(Face, f32, f32)> {
        let carry = Self::get(cx)?;
        let (_, x) = carry.over.filter(|(id, _)| *id == window)?;
        Some((carry.face.clone(), x, carry.part))
    }
    /// The one of the tabs of this window that is in hand.
    pub fn from(window: WindowId, cx: &App) -> Option<TabId> {
        Some(Self::get(cx).filter(|c| c.from == window)?.face.id)
    }
    /// A window is gone, and with it a tab that was pulled from there.
    pub fn closed(window: WindowId, cx: &mut App) {
        let Some(carry) = &mut cx.default_global::<Self>().0 else {
            return;
        };
        if carry.over.is_some_and(|(id, _)| id == window) {
            carry.over = None
        }
        if carry.from == window
            && let Some(carry) = cx.global_mut::<Self>().0.take()
        {
            dismiss(carry.ghost, Duration::ZERO, cx);
            tell(carry.over, cx)
        }
    }
}
/// Have the window a tab is held over draw again.
fn tell(over: Option<(WindowId, f32)>, cx: &mut App) {
    let Some((id, _)) = over else { return };
    let found = browsers(cx).into_iter().find(|b| b.window_id() == id);
    if let Some(browser) = found {
        browser.update(cx, |_, _, cx| cx.notify()).ok();
    }
}
fn browsers(cx: &App) -> Vec<WindowHandle<Browser>> {
    cx.windows().into_iter().filter_map(|w| w.downcast()).collect()
}
/// The picture fades, after so long.
fn dismiss(ghost: Option<WindowHandle<Ghost>>, wait: Duration, cx: &mut App) {
    let Some(ghost) = ghost else { return };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        ghost.update(cx, |ghost, _, cx| ghost.show(false, cx)).ok();
        cx.background_executor().timer(Duration::from_millis(350)).await;
        ghost.update(cx, |_, w, _| w.remove_window()).ok();
    })
    .detach()
}

/// What a window looks like from afar.
pub struct Ghost {
    title: String,
    symbol: &'static str,
    rows: Vec<(Option<Still>, String)>,
    /// As wide as the tab was, which it grows out of.
    tab: f32,
    part: f32,
    /// What letting go here does.
    does: &'static str,
    shown: bool,
    grown: Glide,
}
impl Ghost {
    fn show(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown != shown {
            self.shown = shown;
            cx.notify()
        }
    }
    /// Where in its window the pointer has hold of it.
    fn grip(part: f32) -> Point<Pixels> {
        point(px(AROUND + CARD.width * part), px(AROUND + HEAD / 2.))
    }
}
impl Render for Ghost {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>().clone();
        let t = theme::apply(&settings, None, w);
        theme::begin_frame(settings.still, cx);
        let grown = self.grown.to(f32::from(self.shown), w);
        let from = |start: f32, end: f32| start + (end - start) * grown;
        let width = from(self.tab.min(CARD.width), CARD.width);
        let left = AROUND + (CARD.width - width) * self.part;
        let light = |color| div().size(px(7.)).rounded_full().bg(rgb(color));
        let head = row()
            .relative()
            .h(px(HEAD))
            .flex_shrink_0()
            .rounded_t(px(10.))
            .justify_center()
            .gap(px(5.))
            .px(px(44.))
            .bg(theme::over(t.toolbar_base(), t.window))
            .border_b_1()
            .border_color(t.divider)
            .text_size(px(11.5))
            .child(
                row()
                    .absolute()
                    .left(px(10.))
                    .top(px((HEAD - 7.) / 2.))
                    .gap(px(5.))
                    .children([0xFF5F57, 0xFEBC2E, 0x28C840].map(light)),
            )
            .child(symbol(self.symbol, 11., t.accent))
            .child(div().min_w_0().truncate().child(self.title.clone()));
        let rows = self.rows.iter().map(|(still, name)| {
            row()
                .h(px(ROW))
                .gap(px(6.))
                .child(div().size(px(14.)).flex_shrink_0().children(still.as_ref().map(|s| s.show(14.))))
                .child(div().min_w_0().truncate().child(name.clone()))
        });
        let places = [30., 22., 34., 26.].map(|w| div().w(px(w)).h(px(4.)).rounded_full().bg(t.faint).opacity(0.5));
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                col()
                    .flex_shrink_0()
                    .w(px(56.))
                    .h_full()
                    .rounded_bl(px(10.))
                    .p(px(10.))
                    .gap(px(9.))
                    .bg(theme::over(t.sidebar, t.window))
                    .border_r_1()
                    .border_color(t.divider)
                    .children(places),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .px(px(10.))
                    .pt(px(4.))
                    .overflow_hidden()
                    .text_size(px(10.5))
                    .children(rows),
            );
        let shadow = BoxShadow::new(px(0.), px(8.), rgba(0x000000_50).into()).blur_radius(px(20.));
        let rim = BoxShadow::new(px(0.), px(0.), theme::part(t.accent, 0.75).into()).spread_radius(px(1.5));
        let card = col()
            .absolute()
            .left(px(left))
            .top(px(AROUND))
            .w(px(width))
            .h(px(from(HEAD, CARD.height)))
            .overflow_hidden()
            .rounded(px(10.))
            .bg(theme::over(t.list, t.window))
            .shadow(vec![shadow, rim])
            .child(head)
            .child(body);
        let words = row()
            .h(px(22.))
            .px(px(10.))
            .gap(px(5.))
            .rounded_full()
            .bg(t.accent_fill)
            .text_color(t.on_accent)
            .text_size(px(11.))
            .child(symbol("macwindow", 10., t.on_accent))
            .child(tr(self.does));
        let words = row()
            .absolute()
            .left(px(AROUND))
            .w(px(CARD.width))
            .top(px(AROUND + CARD.height + 12.))
            .justify_center()
            .child(words);
        div()
            .size_full()
            .relative()
            .font_family(t.theme.details)
            .text_color(t.ink)
            .opacity((grown * 1.4).min(1.))
            .when(grown > 0., |d| d.child(card).child(words))
    }
}

impl Browser {
    /// The pointer has begun to pull one of the tabs, `at` this place in it.
    pub fn pick_up(&mut self, id: TabId, at: Point<Pixels>, w: &mut Window, cx: &mut Cx) {
        let Some(i) = self.place_of(id) else { return };
        let width = self.strip.width_of(id).unwrap_or(1.).max(1.);
        let part = (f32::from(at.x) / width).clamp(0., 1.);
        let pointer = w.mouse_position();
        let alone = (self.tabs.open.len() == 1).then_some(pointer);
        let carry = Carry {
            face: self.face(i),
            from: self.window_id,
            part,
            over: Some((self.window_id, f32::from(pointer.x))),
            alone,
            ghost: None,
        };
        cx.set_global(Carried(Some(carry)));
        cx.notify();
        // Icons that are not known yet are there by the time it comes out.
        self.first_rows(cx);
        let does = if alone.is_some() { "Move Window" } else { "New Window" };
        self.open_ghost(id, width, part, does, cx)
    }
    /// Opened with nothing in it yet, to be there without a wait.
    fn open_ghost(&self, id: TabId, tab: f32, part: f32, does: &'static str, cx: &mut Cx) {
        let room = size(
            px(CARD.width + 2. * AROUND),
            px(CARD.height + AROUND + BELOW),
        );
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(Point::default(), room))),
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::PopUp,
            focus: false,
            titlebar: None,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |w, cx| {
            windows::only_a_picture(w);
            windows::put_under_pointer(w, Ghost::grip(part));
            cx.new(|_| Ghost {
                title: String::new(),
                symbol: "folder",
                rows: vec![],
                tab,
                part,
                does,
                shown: false,
                grown: Glide::at(0.),
            })
        });
        cx.spawn(async move |this, cx| {
            let Ok(ghost) = opened.await else { return };
            let wanted = this.update(cx, |app, cx| {
                let away = Carried::get(cx).filter(|c| c.face.id == id)?.over.is_none();
                if let Some(carry) = &mut cx.global_mut::<Carried>().0 {
                    carry.ghost = Some(ghost)
                }
                // Pulled out faster than this could open.
                if away {
                    app.show_ghost(ghost, id, cx)
                }
                Some(())
            });
            if !matches!(wanted, Ok(Some(()))) {
                ghost.update(cx, |_, w, _| w.remove_window()).ok();
            }
        })
        .detach()
    }
    fn first_rows(&mut self, cx: &mut Cx) -> Vec<(Option<Still>, String)> {
        let first: Vec<_> = self.pane().rows.iter().take(ROWS).cloned().collect();
        // As large as in a list, where most of them are known from.
        let row = |e: Entry| (self.still(&e, 18., cx), entry_name(&e).into_owned());
        first.into_iter().map(row).collect()
    }
    /// The picture shows the tab as it is now.
    fn show_ghost(&mut self, ghost: WindowHandle<Ghost>, id: TabId, cx: &mut Cx) {
        let shown = self.tabs.open.get(self.tabs.index).is_some_and(|t| t.id == id);
        let rows = if shown { self.first_rows(cx) } else { vec![] };
        let face = self.place_of(id).map(|i| self.face(i));
        ghost
            .update(cx, |ghost, _, cx| {
                if let Some(face) = face {
                    ghost.title = face.name();
                    ghost.symbol = face.symbol()
                }
                if shown {
                    ghost.rows = rows
                }
                ghost.show(true, cx)
            })
            .ok();
    }
    /// The pointer moved. Does nothing unless a tab of this window is in hand.
    pub fn carry_tab(&mut self, at: Point<Pixels>, w: &mut Window, cx: &mut Cx) {
        let Some(carry) = Carried::get(cx).filter(|c| c.from == self.window_id) else {
            return;
        };
        let (id, part, was) = (carry.face.id, carry.part, carry.over);
        let (alone, ghost) = (carry.alone.is_some(), carry.ghost);
        // Where it is now. An event can be older than the last move of a window.
        let at = windows::pointer(w).unwrap_or(at);
        let over = self.strip_at(at, was.map(|(id, _)| id), ghost, w, cx);
        if let Some(carry) = &mut cx.global_mut::<Carried>().0 {
            carry.over = over
        }
        let own = self.window_id;
        let [before, now] = [was, over].map(|o| o.map(|(id, _)| id));
        let changed = before != now;
        if let Some(ghost) = ghost {
            if changed && now.is_none() {
                self.show_ghost(ghost, id, cx)
            }
            let follow = |ghost: &mut Ghost, w: &mut Window, cx: &mut Context<Ghost>| {
                ghost.show(now.is_none(), cx);
                windows::put_under_pointer(w, Ghost::grip(part))
            };
            ghost.update(cx, follow).ok();
        }
        if changed && (before == Some(own) || now == Some(own)) {
            let back = now == Some(own);
            if alone {
                // All of it is in hand, and only a shade stays where it was.
                windows::set_opacity(w, if back { 1. } else { SHADE })
            } else if back {
                self.show_again(id, cx)
            } else {
                // The window goes on without it.
                self.show_without(id, cx)
            }
        }
        let others = |o: &Option<(WindowId, f32)>| o.is_some_and(|(id, _)| id != own);
        if changed {
            tell(was.filter(|o| others(&Some(*o))), cx)
        }
        tell(over.filter(|o| others(&Some(*o))), cx);
        cx.notify()
    }
    fn show_without(&mut self, id: TabId, cx: &mut Cx) {
        let Some(i) = self.place_of(id) else { return };
        if i == self.tabs.index && self.tabs.open.len() > 1 {
            let next = if i + 1 < self.tabs.open.len() { i + 1 } else { i - 1 };
            self.switch_tab(next, cx)
        }
    }
    fn show_again(&mut self, id: TabId, cx: &mut Cx) {
        if let Some(i) = self.place_of(id) {
            self.switch_tab(i, cx)
        }
    }
    /// The strip the pointer is over, of any window. A tab stays in the one it
    /// is in until it is pulled well away from there.
    fn strip_at(
        &self,
        at: Point<Pixels>,
        now: Option<WindowId>,
        ghost: Option<WindowHandle<Ghost>>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Option<(WindowId, f32)> {
        let own = self.window_id;
        let mut others = browsers(cx);
        others.retain(|b| b.window_id() != own);
        let width = w.viewport_size().width;
        // Offscreen, the next window is at once to the right of this one.
        let staged = cfg!(feature = "snapshots");
        let there = |app: &Browser, w: &Window| {
            if staged { Some(at - point(width, px(0.))) } else { windows::pointer(w) }.filter(|_| app.page.is_none())
        };
        if now == Some(own) && self.is_on_strip(at, PULL, w) {
            return Some((own, at.x.into()));
        }
        for other in others.iter().filter(|b| now == Some(b.window_id())) {
            let held = other.update(cx, |app, w, _| {
                there(app, w).filter(|at| app.is_on_strip(*at, PULL, w))
            });
            if let Ok(Some(at)) = held {
                return Some((other.window_id(), at.x.into()));
            }
        }
        let above = ghost.and_then(|g| g.update(cx, |_, w, _| windows::number(w)).ok()?);
        let below = if staged { None } else { windows::under_pointer(above) };
        let seen = |w: &Window| staged || (below.is_some() && windows::number(w) == below);
        if seen(w) && self.is_on_strip(at, 0., w) {
            return Some((own, at.x.into()));
        }
        others.into_iter().find_map(|other| {
            let at = other.update(cx, |app, w, _| {
                let at = there(app, w).filter(|_| seen(w));
                at.filter(|at| app.is_on_strip(*at, 0., w))
            });
            Some((other.window_id(), at.ok()??.x.into()))
        })
    }
    /// Over the tabs or the toolbar, or no further than `slack` from there. A
    /// strip that is not on show counts too: it opens for a tab.
    fn is_on_strip(&self, at: Point<Pixels>, slack: f32, w: &Window) -> bool {
        let search = if self.needs_strip(w) { 38. } else { 0. };
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        let width = f32::from(w.viewport_size().width);
        (-slack..=width + slack).contains(&x)
            && (-slack..=self.top() + search + HEIGHT + slack).contains(&y)
    }
    /// The drag is over without the button having been let go of here.
    pub fn forget_carried(&mut self, w: &mut Window, cx: &mut Cx) {
        if Carried::from(self.window_id, cx).is_some() {
            self.put_back(w, cx);
        }
    }
    /// Esc: the tab goes back to where it was.
    pub fn put_back(&mut self, w: &mut Window, cx: &mut Cx) -> bool {
        let Some(id) = Carried::from(self.window_id, cx) else {
            return false;
        };
        let Some(carry) = cx.global_mut::<Carried>().0.take() else {
            return false;
        };
        cx.stop_active_drag(w);
        let own = self.window_id;
        windows::set_opacity(w, 1.);
        dismiss(carry.ghost, Duration::ZERO, cx);
        let over = carry.over.filter(|(id, _)| *id != own);
        // This window can be in the middle of drawing.
        cx.defer(move |cx| tell(over, cx));
        self.show_again(id, cx);
        cx.notify();
        true
    }
    /// The button is up.
    pub fn let_go_of_tab(&mut self, at: Point<Pixels>, w: &mut Window, cx: &mut Cx) {
        self.carry_tab(at, w, cx);
        let Some(id) = Carried::from(self.window_id, cx) else {
            return;
        };
        let over = Carried::get(cx).and_then(|c| c.over);
        let own = over.is_some_and(|(id, _)| id == self.window_id);
        let other = over.and_then(|(id, _)| browsers(cx).into_iter().find(|b| b.window_id() == id && !own));
        let place = match &other {
            Some(other) => other.update(cx, |app, w, cx| app.place_in_hand(w, cx)).ok().flatten(),
            None => self.place_in_hand(w, cx),
        };
        let Some(carry) = cx.global_mut::<Carried>().0.take() else {
            return;
        };
        cx.stop_active_drag(w);
        cx.notify();
        let Some(i) = self.place_of(id) else {
            return dismiss(carry.ghost, Duration::ZERO, cx);
        };
        // More can have been opened meanwhile, with a key.
        let alone = carry.alone.filter(|_| self.tabs.open.len() == 1);
        if carry.alone.is_some() && (own || other.is_none() || alone.is_none()) {
            windows::set_opacity(w, 1.)
        }
        if own {
            dismiss(carry.ghost, Duration::ZERO, cx);
            return self.move_tab(i, place.unwrap_or(i), cx);
        }
        if let Some(other) = other {
            dismiss(carry.ghost, Duration::ZERO, cx);
            let tab = if alone.is_some() {
                self.snapshot();
                w.remove_window();
                self.tabs.open[0].clone()
            } else {
                self.take_tab(i, cx)
            };
            other
                .update(cx, |app, w, cx| {
                    app.take_in(tab, place.unwrap_or(usize::MAX), cx);
                    w.activate_window()
                })
                .ok();
            return;
        }
        if let Some(grip) = alone {
            dismiss(carry.ghost, Duration::ZERO, cx);
            // Not in the middle of this: the window tells of its move.
            if let Some(window) = windows::Held::of(w).filter(|_| !w.is_fullscreen()) {
                cx.spawn(async move |_, _| window.put_under_pointer(grip)).detach()
            }
            return;
        }
        // As large as the one it came from, and held at the same part of it.
        let mut tabs = Tabs::default();
        tabs.place = self.tabs.place;
        tabs.open.push(self.take_tab(i, cx));
        let width = f32::from(w.viewport_size().width);
        let grip = point(px((width * carry.part).max(110.)), px(self.top() / 2.));
        // The picture stays until the window itself is there.
        dismiss(carry.ghost, Duration::from_millis(180), cx);
        launch_with(tabs, None, None, Some(grip), cx)
    }
    /// A tab of another window, which comes to the front.
    fn take_in(&mut self, tab: Tab, at: usize, cx: &mut Cx) {
        self.snapshot();
        let at = at.min(self.tabs.open.len());
        self.tabs.open.insert(at, tab);
        self.load_tab(at, cx)
    }
}
