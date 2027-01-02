//! The row of tabs. It is laid out by hand instead of by gpui, so that each tab
//! has a place to glide to: a new one grows in, a closed one shrinks away, and
//! the others make room for the one that is dragged, also when it comes from
//! another window (see `tear.rs`).
use super::*;
use session::{Tab, TabId};
use tear::Carried;
use theme::{Glide, TabStyle, look};
use view::*;

pub const HEIGHT: f32 = 34.;
/// Beside the names, where a tab does not get narrower.
const AROUND: f32 = 48.;
/// This close to the end of a strip that scrolls, a dragged tab scrolls it.
const NEAR: f32 = 28.;

/// What a tab shows, whichever window it is in.
#[derive(Clone)]
pub struct Face {
    pub id: TabId,
    pub path: PathBuf,
    pub projects: bool,
}
impl Face {
    pub fn symbol(&self) -> &'static str {
        if self.projects {
            projects::PROJECTS
        } else {
            customize::tab_symbol(&self.path)
        }
    }
    pub fn name(&self) -> String {
        if self.projects { tr("Projects") } else { name(&self.path) }
    }
}
/// A tab as it stands in the strip now, or will once all are at rest.
struct Shown {
    face: Face,
    title: String,
    /// How much of the title is its own name; the rest tells it from another.
    own: usize,
    /// Which one of this window it is. One from another window has none yet.
    index: Option<usize>,
    x: f32,
    width: f32,
}
struct Plan {
    tabs: Vec<Shown>,
    /// How far all of them reach, and how much of that there is room for.
    total: f32,
    room: f32,
    /// Which one is in hand, and where its left edge is.
    held: Option<(usize, f32)>,
}
struct Slot {
    x: Glide,
    width: Glide,
    /// How much of it is there already.
    part: Glide,
    /// How much it has of the accent, as the one in hand or just let go of.
    lit: Glide,
    /// Where it was last drawn, and as what.
    at: (f32, f32),
    title: String,
    symbol: &'static str,
    on: bool,
}
/// A tab that was closed, on its way out.
struct Going {
    slot: Slot,
    /// The tab it stood after, which it stays with.
    after: Option<TabId>,
    id: TabId,
}
#[derive(Default)]
pub struct Strip {
    slots: HashMap<TabId, Slot>,
    /// Those of `slots` in the order they were last drawn.
    order: Vec<TabId>,
    going: Vec<Going>,
    scroll: ScrollHandle,
    /// Scrolls to the open tab, once that has a place.
    reveal: bool,
    aim: Option<(Glide, f32)>,
    /// Where the one in hand would go, and how wide it is there.
    mark: Option<(Glide, Glide)>,
    total: Option<Glide>,
    room: f32,
    /// How far the strip itself is open.
    pub open: f32,
}
impl Strip {
    pub fn reveal(&mut self) {
        self.reveal = true
    }
    pub fn width_of(&self, id: TabId) -> Option<f32> {
        Some(self.slots.get(&id)?.at.1)
    }
    /// It is not on show, so nothing in it has a place to come from.
    pub fn forget(&mut self) {
        self.slots.clear();
        self.order.clear();
        self.going.clear();
        self.aim = None;
        self.mark = None;
        self.total = None
    }
}

/// Widths as a row of flexible boxes would have them: as much as they want, and
/// with less room all give in, those with long names the most.
fn shares(wanted: &[f32], room: f32, least: f32, most: f32) -> Vec<f32> {
    let fit = |w: f32| w.clamp(least, most);
    let all: Vec<_> = wanted.iter().map(|w| fit(*w)).collect();
    if all.iter().sum::<f32>() <= room {
        return all;
    }
    let mut fixed: Vec<_> = wanted.iter().map(|w| (*w < least).then_some(least)).collect();
    loop {
        let used: f32 = wanted.iter().zip(&fixed).map(|(w, f)| f.unwrap_or(*w)).sum();
        let free = |i: usize| fixed[i].is_none().then_some(wanted[i] - AROUND);
        let weight: f32 = (0..wanted.len()).filter_map(free).sum();
        let size = |i: usize| match free(i) {
            Some(own) if weight > 0. => wanted[i] + (room - used) * own / weight,
            Some(_) => wanted[i],
            None => fixed[i].unwrap_or(least),
        };
        let sizes: Vec<_> = (0..wanted.len()).map(size).collect();
        let off: f32 = sizes.iter().map(|s| fit(*s) - s).sum();
        let mut done = true;
        for (i, s) in sizes.iter().enumerate() {
            let over = fit(*s) - s;
            if fixed[i].is_none() && over != 0. && over * off >= 0. {
                fixed[i] = Some(fit(*s));
                done = false
            }
        }
        if done {
            return sizes.into_iter().map(fit).collect();
        }
    }
}
/// Where among the others one goes whose left edge is held at `x`.
fn nearest(x: f32, others: &[f32], gap: f32) -> usize {
    let mut left = 0.;
    for (i, width) in others.iter().enumerate() {
        if x < left + (width + gap) / 2. {
            return i;
        }
        left += width + gap
    }
    others.len()
}

impl Browser {
    pub fn place_of(&self, id: TabId) -> Option<usize> {
        self.tabs.open.iter().position(|t| t.id == id)
    }
    pub fn face(&self, i: usize) -> Face {
        let tab: &Tab = &self.tabs.open[i];
        let on = self.tabs.index == i;
        let path = if on { self.pane().base() } else { tab.path() };
        let projects = if on {
            self.pane().find.projects
        } else {
            tab.shows_projects()
        };
        Face { id: tab.id, path: path.to_owned(), projects }
    }
    /// Whether the strip is to be there, also for a tab that is held over it.
    pub fn wants_strip(&self, cx: &App) -> bool {
        self.shows_tabs() || Carried::over(self.window_id, cx).is_some()
    }
    /// Where the first tab begins in the window, before any scrolling.
    fn strip_start(&self) -> f32 {
        let inside = match look().tabs {
            TabStyle::Capsule => 9.,
            TabStyle::Flat => 0.,
            TabStyle::Underline => 8.,
        };
        self.side_width() + inside
    }
    fn plan(&self, w: &Window, cx: &App) -> Plan {
        let style = look().tabs;
        let held = Carried::over(self.window_id, cx);
        let away = Carried::from(self.window_id, cx);
        let mut faces: Vec<(Face, Option<usize>)> = (0..self.tabs.open.len())
            .map(|i| (self.face(i), Some(i)))
            .filter(|(face, _)| away != Some(face.id))
            .collect();
        if let Some((face, ..)) = &held {
            faces.push((face.clone(), self.place_of(face.id)))
        }
        let paths: Vec<_> = faces.iter().map(|(f, _)| f.path.as_path()).collect();
        let named = paths::told_apart(&paths);
        let mut tabs: Vec<_> = faces
            .into_iter()
            .zip(named)
            .map(|((face, index), (own, rest))| {
                let (own, rest) = if face.projects { (tr("Projects"), None) } else { (own, rest) };
                let len = own.len();
                let title = paths::titled(own, rest);
                Shown { face, title, own: len, index, x: 0., width: 0. }
            })
            .collect();
        // What is beside the tabs: the edges, and the button for a new one.
        let whole = f32::from(w.viewport_size().width) - self.side_width();
        let room = match style {
            TabStyle::Capsule => whole - 51.,
            TabStyle::Flat => whole - 36.,
            TabStyle::Underline => whole - 44.,
        }
        .max(0.);
        let gap = if style == TabStyle::Capsule { 1. } else { 0. };
        let n = tabs.len() as f32;
        let widths = match style {
            TabStyle::Capsule => {
                let each = ((room - gap * (n - 1.)) / n.max(1.)).max(112.);
                vec![each; tabs.len()]
            }
            TabStyle::Flat => shares(&vec![180.; tabs.len()], room, 96., 180.),
            TabStyle::Underline => {
                let wanted: Vec<_> = tabs.iter().map(|t| text_width(&t.title, w) + AROUND).collect();
                shares(&wanted, room, 96., 220.)
            }
        };
        for (tab, width) in tabs.iter_mut().zip(&widths) {
            tab.width = *width
        }
        let total = widths.iter().sum::<f32>() + gap * (n - 1.).max(0.);
        let held = held.and_then(|(_, at, part)| {
            let tab = tabs.pop()?;
            let scrolled = f32::from(self.strip.scroll.offset().x);
            let x = at - self.strip_start() - scrolled - part * tab.width;
            let x = x.clamp(0., (total - tab.width).max(0.));
            let place = nearest(x, &widths[..tabs.len()], gap);
            tabs.insert(place, tab);
            Some((place, x))
        });
        let mut x = 0.;
        for tab in &mut tabs {
            tab.x = x;
            x += tab.width + gap
        }
        Plan { tabs, total, room, held }
    }
    /// Where the tab in hand would go if it was let go of now.
    pub fn place_in_hand(&self, w: &Window, cx: &App) -> Option<usize> {
        Some(self.plan(w, cx).held?.0)
    }
    /// Bring everything in the strip a step closer to where it belongs.
    fn glide(&mut self, plan: &Plan, w: &Window, cx: &App) {
        let shown = self.tabs.open.get(self.tabs.index).map(|t| t.id);
        let strip = &mut self.strip;
        // While the window or the sidebar changes its size, tabs keep up.
        let jump = std::mem::replace(&mut strip.room, plan.room) != plan.room;
        let first = strip.order.is_empty();
        // In hand, or put into a window of its own.
        let carried = Carried::id(cx);
        let order: Vec<_> = plan.tabs.iter().map(|t| t.face.id).collect();
        let before = std::mem::replace(&mut strip.order, order);
        for (n, id) in before.iter().enumerate() {
            if strip.order.contains(id) {
                continue;
            }
            let Some(slot) = strip.slots.remove(id) else { continue };
            if carried != Some(*id) && theme::moves() && !jump {
                let after = before[..n].iter().rfind(|id| strip.order.contains(id)).copied();
                strip.going.push(Going { slot, after, id: *id })
            }
        }
        let gap = if look().tabs == TabStyle::Capsule { 1. } else { 0. };
        let mut end = 0.;
        for (n, tab) in plan.tabs.iter().enumerate() {
            let in_hand = plan.held.filter(|(held, _)| *held == n);
            let slot = strip.slots.entry(tab.face.id).or_insert_with(|| {
                // It grows out of the edge of the one before it.
                let grows = !first && in_hand.is_none();
                Slot {
                    x: Glide::at(if grows { end } else { tab.x }),
                    width: Glide::at(if grows { 0. } else { tab.width }),
                    part: Glide::at(if first { 1. } else { 0. }),
                    lit: Glide::at(0.),
                    at: Default::default(),
                    title: String::new(),
                    symbol: "",
                    on: false,
                }
            });
            if jump {
                slot.x.put(tab.x);
                slot.width.put(tab.width)
            }
            let width = slot.width.to(tab.width, w);
            let x = match in_hand {
                Some((_, x)) => {
                    slot.x.put(x);
                    x
                }
                None => slot.x.to(tab.x, w),
            };
            slot.part.to(1., w);
            slot.lit.to(f32::from(in_hand.is_some()), w);
            slot.at = (x, width);
            slot.title.clone_from(&tab.title);
            slot.symbol = tab.face.symbol();
            slot.on = shown == Some(tab.face.id);
            if in_hand.is_none() {
                end = x + width + gap
            }
        }
        let slots = &strip.slots;
        strip.going.retain_mut(|going| {
            let slot = &mut going.slot;
            let place = |id| slots.get(&id).map(|s| s.at.0 + s.at.1 + gap);
            let x = going.after.and_then(place).unwrap_or(0.);
            slot.at = (x, slot.width.to(0., w));
            slot.part.to(0., w) > 0.
        });
        strip.mark = plan.held.map(|(n, _)| {
            let tab = &plan.tabs[n];
            let new = || (Glide::at(tab.x), Glide::at(tab.width));
            let (mut x, mut width) = strip.mark.take().filter(|_| !jump).unwrap_or_else(new);
            x.to(tab.x, w);
            width.to(tab.width, w);
            (x, width)
        });
        let total = strip.total.get_or_insert_with(|| Glide::at(plan.total));
        if jump {
            total.put(plan.total)
        }
        let total = total.to(plan.total, w);
        self.scroll_strip(plan, total, shown, jump || first, w)
    }
    fn scroll_strip(&mut self, plan: &Plan, total: f32, shown: Option<TabId>, now: bool, w: &Window) {
        let strip = &mut self.strip;
        let most = (total - plan.room).max(0.);
        let offset = -f32::from(strip.scroll.offset().x);
        if let Some((n, x)) = plan.held {
            strip.aim = None;
            strip.reveal = false;
            let end = x + plan.tabs[n].width - offset;
            let step = if x - offset < NEAR && offset > 0. {
                -6.
            } else if end > plan.room - NEAR && offset < most {
                6.
            } else {
                return;
            };
            strip.scroll.set_offset(point(px(-(offset + step).clamp(0., most)), px(0.)));
            return w.request_animation_frame();
        }
        if std::mem::take(&mut strip.reveal)
            && let Some(tab) = plan.tabs.iter().find(|t| shown == Some(t.face.id))
        {
            let most = (plan.total - plan.room).max(0.);
            let least = (tab.x + tab.width - plan.room).max(0.);
            let to = offset.min(tab.x).max(least).min(most);
            let mut glide = Glide::at(offset);
            if now {
                glide.put(to)
            }
            strip.aim = Some((glide, to))
        }
        if let Some((glide, to)) = &mut strip.aim {
            let x = glide.to(*to, w);
            strip.scroll.set_offset(point(px(-x), px(0.)));
            if x == *to {
                strip.aim = None
            }
        }
    }
    pub fn tab_bar(&mut self, w: &mut Window, cx: &mut Cx) -> Stateful<Div> {
        let plan = self.plan(w, cx);
        self.glide(&plan, w, cx);
        let t = look();
        let style = t.tabs;
        let corner = px(t.theme.chrome.corner);
        let many = self.tabs.open.len() > 1;
        let held = plan.held.map(|(n, _)| n);
        // One from another window would be the open one here.
        let guest = held.is_some_and(|n| plan.tabs[n].index.is_none());
        let open = (!guest).then_some(self.tabs.index);
        let mut all: Vec<_> = self.strip.going.iter().map(|g| leaving(g).into_any_element()).collect();
        if let Some((x, width)) = &self.strip.mark {
            let place = div().absolute().top_0().left(px(x.now())).w(px(width.now())).h_full();
            all.push(accented(place, 0.18).into_any_element())
        }
        // The one in hand goes over all the others.
        let mut top = None;
        for (n, tab) in plan.tabs.iter().enumerate() {
            let slot = &self.strip.slots[&tab.face.id];
            let (x, width) = slot.at;
            let part = slot.part.now();
            let place = move |d: Stateful<Div>| {
                d.absolute()
                    .top_0()
                    .left(px(x))
                    .w(px(width))
                    .h_full()
                    .when(part < 1., |d| d.opacity(part).overflow_hidden())
            };
            if held == Some(n) {
                top = Some(self.tab(tab, true, true, many, place, cx))
            } else {
                let on = open.is_some() && tab.index == open;
                all.push(self.tab(tab, false, on, many, place, cx))
            }
        }
        all.extend(top);
        let total = self.strip.total.as_ref().map_or(plan.total, Glide::now);
        let list = row()
            .id("tab-list")
            .role(Role::TabList)
            .track_scroll(&self.strip.scroll)
            .overflow_x_scroll()
            .min_w_0()
            .h_full()
            .child(div().relative().flex_shrink_0().h_full().w(px(total)).children(all));
        let new = row()
            .id("new-tab")
            .role(Role::Button)
            .aria_label(tr("New Tab"))
            .flex_shrink_0()
            .justify_center()
            .child(symbol("plus", 12., t.ink))
            .tooltip(tip(tr("New Tab")))
            .on_click(cx.listener(|app, _, w, cx| app.run("New Tab", w, cx)));
        if style != TabStyle::Capsule {
            let line = div().absolute().left_0().right_0().bottom_0();
            return row()
                .id("tabs")
                .relative()
                .h(px(HEIGHT))
                .flex_shrink_0()
                .pr(px(8.))
                .gap(px(4.))
                .text_size(px(12.))
                .child(line.h(px(1.)).bg(t.divider))
                .when(style == TabStyle::Underline, |d| d.pl(px(8.)))
                // The strip is a shade off, so that the open tab stands out
                // where everything has one color.
                .when(style == TabStyle::Flat, |d| d.bg(t.button))
                .child(list)
                .child(
                    new.size(px(24.))
                        .rounded(corner)
                        .highlight(rgba(0), t.hover, false),
                );
        }
        row()
            .id("tabs")
            .h(px(HEIGHT))
            .flex_shrink_0()
            .px(px(8.))
            .pb(px(6.))
            .gap(px(5.))
            .text_size(px(12.))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .rounded_full()
                    .bg(t.button)
                    // What scrolls is cut off at its edge, and the open tab
                    // has a shadow around it.
                    .child(
                        list.absolute()
                            .inset(px(-6.))
                            // Less at the sides, or a name that is scrolled
                            // away would still end in a dot there.
                            .left(px(-2.))
                            .right(px(-2.))
                            .h_auto()
                            .p(px(7.))
                            .px(px(3.)),
                    ),
            )
            .child(
                new.size(px(28.))
                    .rounded_full()
                    .highlight(t.button, t.pressed, false),
            )
    }
    fn tab(
        &self,
        tab: &Shown,
        held: bool,
        on: bool,
        many: bool,
        place: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
        cx: &mut Cx,
    ) -> AnyElement {
        let t = look();
        let style = t.tabs;
        let corner = px(t.theme.chrome.corner);
        let (accent, pressed) = (t.accent, t.pressed);
        let id = tab.face.id;
        let key = id.key();
        let ink = if on { t.ink } else { t.soft };
        let line = if self.front { accent } else { t.faint };
        let title: SharedString = tab.title.clone().into();
        let cell = row().id(("tab", key));
        let cell = match tab.index {
            Some(i) => self.tab_acts(cell, i, tab, cx),
            None => cell,
        };
        let name = if on && tab.own < title.len() {
            // The folder around only tells it from another tab.
            let quiet = HighlightStyle::color(t.soft.into());
            let rest = tab.own..title.len();
            StyledText::new(title.clone())
                .with_highlights([(rest, quiet)])
                .into_any_element()
        } else {
            title.clone().into_any_element()
        };
        let fill = match style {
            TabStyle::Underline => rgba(0),
            _ if !on => t.hover,
            TabStyle::Flat => t.tab_ground(),
            TabStyle::Capsule if t.theme.modern => t.tool,
            TabStyle::Capsule => t.pressed,
        };
        let look_of = |d: Stateful<Div>| match style {
            TabStyle::Capsule => d.px(px(24.)).rounded_full(),
            TabStyle::Flat => d
                .pl(px(32.))
                .pr(px(12.))
                .border_r_1()
                .border_color(t.divider),
            TabStyle::Underline => d
                .px(px(24.))
                .when(!on, |d| d.hover(|s| s.text_color(t.ink))),
        };
        let lit = self.strip.slots.get(&id).map_or(0., |s| s.lit.now());
        let cell = look_of(place(cell))
            .group("tab")
            .role(Role::Tab)
            .aria_label(title)
            .aria_selected(on)
            .text_color(ink)
            .when(lit > 0., |d| {
                let edge = theme::part(t.accent, 0.55 * lit);
                let whole = div().absolute().inset_0().border_1().border_color(edge);
                d.child(accented(whole, 0.12 * lit))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(style != TabStyle::Flat, |d| d.text_center())
                    .truncate()
                    .child(name),
            )
            .when(style == TabStyle::Flat, |d| {
                let mark = symbol(tab.face.symbol(), 11., ink);
                d.child(
                    flat_mark(mark).when(many, |d| d.group_hover("tab", |s| s.invisible())),
                )
            })
            .when(style == TabStyle::Underline && on, |d| {
                let under = div().absolute().left(px(24.)).right(px(24.)).bottom_0();
                d.child(under.h(px(2.)).bg(line))
            })
            .when(many && !held, |d| {
                d.child(
                    row()
                        .id(("close", key))
                        .role(Role::Button)
                        .aria_label(tr("Close Tab"))
                        .absolute()
                        .map(|d| match style {
                            TabStyle::Capsule => d.left(px(5.)).top(px(5.)).rounded_full(),
                            TabStyle::Flat => {
                                d.left(px(11.)).top(px(9.)).rounded(corner.min(px(4.)))
                            }
                            TabStyle::Underline => {
                                d.left(px(4.)).top(px(9.)).rounded(corner.min(px(4.)))
                            }
                        })
                        .size(px(16.))
                        .justify_center()
                        .invisible()
                        .group_hover("tab", |s| s.visible())
                        .hover(move |s| s.bg(pressed))
                        .child(symbol("xmark", 8., ink))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                if let Some(i) = app.place_of(id) {
                                    app.close_tab(i, w, cx)
                                }
                            }),
                        ),
                )
            })
            .when(
                on && t.theme.modern && style == TabStyle::Capsule,
                theme::raised,
            );
        if !held {
            return cell.highlight(rgba(0), fill, on).into_any_element();
        }
        // Lifted off the others, whose names must not shine through.
        let under = theme::over(t.button, theme::over(t.toolbar_base(), t.window));
        let shadow = BoxShadow::new(px(0.), px(2.), rgba(0x000000_40).into()).blur_radius(px(7.));
        cell.bg(theme::over(fill, under))
            .shadow(vec![shadow])
            .into_any_element()
    }
    /// All that a tab of this window does.
    fn tab_acts(&self, cell: Stateful<Div>, i: usize, tab: &Shown, cx: &mut Cx) -> Stateful<Div> {
        let id = tab.face.id;
        let app = cx.weak_entity();
        drag::target(cell, tab.face.path.clone(), cx)
            .on_drag(TabDrag, move |_, at, w, cx| {
                app.update(cx, |app, cx| app.pick_up(id, at, w, cx)).ok();
                cx.new(|_| TabDrag)
            })
            // Files held over a tab for a moment open it, to go on inside.
            .on_drag_move(
                cx.listener(move |app, e: &DragMoveEvent<drag::Drag>, _, cx| {
                    app.wait_over_tab(i, e.bounds.contains(&e.event.position), cx)
                }),
            )
            .on_drag_move(
                cx.listener(move |app, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                    app.wait_over_tab(i, e.bounds.contains(&e.event.position), cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |app, _, w, cx| app.close_tab(i, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.tab_menu(i, w, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, _, cx| {
                    if app.tabs.index != i {
                        app.switch_tab(i, cx)
                    }
                }),
            )
            .tooltip(tip(if tab.face.projects {
                tr("Projects")
            } else {
                paths::short(&tab.face.path)
            }))
    }
}
/// The strip and the small window at the pointer show the tab themselves.
struct TabDrag;
impl Render for TabDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
/// A touch of the accent of the theme, in the shape of a tab.
fn accented(place: Div, part: f32) -> Div {
    let t = look();
    place
        .when(t.tabs == TabStyle::Capsule, |d| d.rounded_full())
        .bg(theme::part(t.accent, part))
}
fn flat_mark(mark: Div) -> Div {
    row()
        .absolute()
        .left(px(11.))
        .size(px(16.))
        .top(px(9.))
        .justify_center()
        .child(mark)
}
/// What is left to see of a closed tab.
fn leaving(going: &Going) -> Stateful<Div> {
    let t = look();
    let Slot { at: (x, width), title, symbol: mark, on, part, .. } = &going.slot;
    let ground = match t.tabs {
        TabStyle::Flat => t.tab_ground(),
        TabStyle::Capsule if t.theme.modern => t.tool,
        TabStyle::Capsule => t.pressed,
        TabStyle::Underline => rgba(0),
    };
    let ink = if *on { t.ink } else { t.soft };
    row()
        .id(("going", going.id.key()))
        .absolute()
        .top_0()
        .left(px(*x))
        .w(px(*width))
        .h_full()
        .overflow_hidden()
        // It is gone before the edges meet over the name.
        .opacity((part.now() * 1.6 - 0.6).max(0.))
        .text_color(ink)
        .when(*on, |d| d.bg(ground))
        .map(|d| match t.tabs {
            TabStyle::Capsule => d.rounded_full().px(px(24.)).justify_center(),
            TabStyle::Flat => d.pl(px(32.)).child(flat_mark(symbol(mark, 11., ink))),
            TabStyle::Underline => d.px(px(24.)).justify_center(),
        })
        .child(div().flex_shrink_0().whitespace_nowrap().child(title.clone()))
}
fn text_width(text: &str, w: &Window) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: font(look().theme.details),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = w.text_system().shape_line(text.replace('\n', " ").into(), px(12.), &[run], None);
    f32::from(line.width()).ceil()
}

#[::core::prelude::v1::test]
fn tabs_give_in_like_flexible_boxes() {
    assert_eq!(shares(&[70., 150., 300.], 900., 96., 220.), [96., 150., 220.]);
    assert_eq!(shares(&[180.; 4], 400., 96., 180.), [100.; 4]);
    assert_eq!(shares(&[180.; 5], 400., 96., 180.), [96.; 5]);
    // A long name gives more than a short one, and none too much.
    let some = shares(&[120., 220., 220.], 420., 96., 220.);
    assert!((some.iter().sum::<f32>() - 420.).abs() < 0.01, "{some:?}");
    assert!(some[0] >= 96. && some[0] < some[1] && some[1] == some[2], "{some:?}");
    assert!(shares(&[], 100., 96., 220.).is_empty());
}
#[::core::prelude::v1::test]
fn a_tab_goes_where_most_of_it_is() {
    let others = [100., 100., 200.];
    for (x, place) in [(0., 0), (49., 0), (51., 1), (149., 1), (151., 2), (299., 2), (301., 3), (900., 3)] {
        assert_eq!(nearest(x, &others, 0.), place, "at {x}");
    }
    assert_eq!(nearest(40., &[], 1.), 0);
}
