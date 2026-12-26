//! The window: sidebar, toolbar, tabs, panes and whatever floats over them.
use super::*;
use theme::{Heading, look};

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
/// A system symbol, or an empty place of its size if macOS has none by the name.
pub fn symbol(name: &str, size: f32, color: Rgba) -> Div {
    let picture = platform::symbol(name, size, color);
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .children(picture.as_ref().map(platform::Picture::show))
}
/// The same in a column of its own, so that names next to it line up.
pub fn symbol_in(width: f32, name: &str, size: f32, color: Rgba) -> Div {
    symbol(name, size, color).w(px(width))
}
/// A push button as in dialogs. It runs a command by name.
pub fn button(label: impl Into<SharedString>, cmd: &'static str, cx: &mut Cx) -> Stateful<Div> {
    let t = look();
    push(label.into(), cmd, cx)
        .bg(t.button)
        .hover(move |s| s.bg(t.pressed))
}
/// Without its color, which gpui lets change only once under the pointer.
fn push(label: SharedString, cmd: &'static str, cx: &mut Cx) -> Stateful<Div> {
    let t = look();
    row()
        .id(SharedString::from(cmd))
        .role(Role::Button)
        .aria_label(label.clone())
        .justify_center()
        .flex_shrink_0()
        .h(px(24.))
        .px(px(12.))
        .rounded_full()
        .text_color(t.ink)
        .text_size(px(13.))
        .active(move |s| s.opacity(0.7))
        .child(label)
        .on_click(cx.listener(move |app, _, w, cx| app.run(cmd, w, cx)))
}
/// A framed field, for the one that is being typed in.
pub fn field(input: &Entity<input::TextInput>) -> Div {
    let t = look();
    row()
        .px(px(5.))
        .rounded(px(5.))
        .border_1()
        .border_color(t.accent)
        .bg(t.field)
        .text_color(t.ink)
        .child(input.clone())
}
/// The one Return presses.
pub fn main_button(
    label: impl Into<SharedString>,
    cmd: &'static str,
    cx: &mut Cx,
) -> Stateful<Div> {
    let t = look();
    push(label.into(), cmd, cx)
        .bg(t.accent)
        .text_color(on_accent(t))
        .hover(move |s| s.opacity(0.9))
}
/// White or black, whichever reads better on the accent.
pub fn on_accent(t: &theme::Look) -> Rgba {
    let c = t.accent;
    if 0.299 * c.r + 0.587 * c.g + 0.114 * c.b > 0.62 {
        rgb(0x000000)
    } else {
        rgb(0xFFFFFF)
    }
}
/// The words that show up while the pointer rests on something.
pub struct Tip(pub SharedString);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = look();
        div()
            .max_w(px(420.))
            .text_size(px(11.))
            .bg(t.panel)
            .text_color(t.ink)
            .border_1()
            .border_color(t.line)
            .shadow_md()
            .rounded(px(5.))
            .px(px(7.))
            .py(px(3.))
            .child(self.0.clone())
    }
}
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

/// What the pointer holds on to between pressing and letting go.
#[derive(Clone)]
pub enum Grab {
    Sidebar,
    /// The line between two panes.
    Split,
    /// The right edge of a column: its place in the list, where it was
    /// grabbed, and how wide it was then.
    Column(usize, f32, f32),
    Marquee(Box<files::Marquee>),
    IconSize(Bounds<Pixels>),
    /// The thumb of a scroll bar and how far from its top it was grabbed.
    Scroll(UniformListScrollHandle, f32),
}

const SIDEBAR: std::ops::RangeInclusive<f32> = 150.0..=340.;
pub const INSPECTOR: f32 = 245.;

impl Browser {
    pub fn side_width(&self) -> f32 {
        if self.sidebar {
            self.settings
                .side_width
                .clamp(*SIDEBAR.start(), *SIDEBAR.end())
        } else {
            0.
        }
    }
    fn inspects(&self, w: &Window) -> bool {
        self.inspector && f32::from(w.viewport_size().width) > 720.
    }
    /// How wide each pane is. Everything in a pane is laid out from this.
    fn pane_widths(&self, w: &Window) -> [f32; 2] {
        let room = f32::from(w.viewport_size().width)
            - self.side_width()
            - if self.inspects(w) { INSPECTOR } else { 0. };
        if self.panes.len() < 2 {
            return [room, 0.];
        }
        let first = (room * self.split).clamp(200f32.min(room / 2.), (room - 200.).max(room / 2.));
        [first.round(), room - first.round()]
    }
    fn dragged(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Cx) {
        let Some(grab) = self.grab.clone() else {
            return;
        };
        if e.pressed_button != Some(MouseButton::Left) {
            return self.let_go(cx);
        }
        let x = f32::from(e.position.x);
        match grab {
            Grab::Sidebar => self.settings.side_width = x.clamp(*SIDEBAR.start(), *SIDEBAR.end()),
            Grab::Split => {
                let [a, b] = self.pane_widths(w);
                self.split = ((x - self.side_width()) / (a + b)).clamp(0.2, 0.8);
                // Snaps to equal halves, which is hard to hit by hand.
                if (self.split - 0.5).abs() < 0.015 {
                    self.split = 0.5
                }
            }
            Grab::Column(n, from, width) => {
                let p = self.current();
                let c = &mut p.opts.columns[n];
                // The edge is on its left, and the names give or take the rest.
                c.width = (width + from - x).clamp(settings::narrowest(c.field), 600.)
            }
            Grab::Marquee(mut m) => {
                self.sweep(&mut m, e.position);
                self.grab = Some(Grab::Marquee(m))
            }
            Grab::IconSize(track) => {
                let part = (e.position.x - track.left()) / track.size.width;
                self.resize_icons(settings::size_at(part), cx)
            }
            Grab::Scroll(list, from) => files::scroll_to(&list, e.position.y, from),
        }
        cx.notify()
    }
    fn let_go(&mut self, cx: &mut Cx) {
        match self.grab.take() {
            Some(Grab::Sidebar) => self.save(cx),
            Some(Grab::Column(..)) => {
                let columns = self.pane().opts.columns;
                self.change_view(cx, |o| o.columns = columns)
            }
            Some(Grab::Marquee(_)) => self.follow(cx),
            _ => {}
        }
        cx.notify()
    }
    /// A thin place to take hold of, over the line between two parts.
    fn handle(&self, id: &'static str, left: f32, grab: Grab, cx: &mut Cx) -> Stateful<Div> {
        div()
            .id(id)
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(left - 3.))
            .w(px(6.))
            .cursor_ew_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.grab = Some(grab.clone())
                }),
            )
    }
}
impl Render for Browser {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let t = theme::apply(self.settings.theme, w);
        self.front = w.is_window_active();
        self.icons.draw();
        let full = Some(w.is_fullscreen());
        if std::mem::replace(&mut self.full, full) != full {
            platform::pacing::set()
        }
        let base = div()
            .id("browser")
            .role(Role::Application)
            .aria_label("Found")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .text_color(t.ink)
            .text_size(px(13.))
            .font_family(t.theme.details)
            .on_action(cx.listener(Self::dispatch))
            .on_key_down(
                cx.listener(|app, e, w, cx| platform::timing::part("Key", || app.key(e, w, cx))),
            )
            .on_mouse_move(cx.listener(Self::dragged))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    if app.grab.is_some() {
                        app.let_go(cx)
                    }
                }),
            );
        if self.panel.is_empty() && !self.focus.is_focused(w) {
            w.focus(&self.focus, cx)
        }
        for p in &mut self.panes {
            p.pick()
        }
        platform::timing::part("Menus", || self.sync_menus(w, cx));
        if let Some(page) = self.page {
            return base
                .child(self.settings_window(page, cx))
                .children(self.floating(w, cx));
        }
        self.dress(w);
        self.rename_made(w, cx);
        let widths = self.pane_widths(w);
        for (p, width) in self.panes.iter_mut().zip(widths) {
            p.fit(width)
        }
        if self.inspects(w) {
            self.inspect(cx)
        }
        if self.titled != *self.pane().base() {
            self.titled = self.pane().base().to_owned();
            w.set_window_title(&name(&self.titled));
            w.set_document_path(Some(&self.titled))
        }
        self.sync_preview();
        let side = self.side_width();
        let split = side + widths[0];
        let panes: Vec<_> = (0..self.panes.len())
            .map(|i| self.pane_view(i, w, cx))
            .collect();
        let sidebar = self.sidebar.then(|| self.side(w, cx).into_any_element());
        base.flex()
            .bg(theme::background())
            .on_pinch(cx.listener(|app, e: &PinchEvent, _, cx| {
                let size = app.pane().opts.size;
                app.resize_icons(size * (1. + e.delta), cx)
            }))
            .children(sidebar)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.toolbar(w, cx))
                    .when(self.needs_strip(w), |d| d.child(self.search_strip(cx)))
                    .when(self.shows_tabs(), |d| d.child(self.tab_bar(cx)))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .children(panes)
                            .when(self.panes.len() == 2, |d| {
                                d.child(self.handle("split", split - side, Grab::Split, cx))
                            })
                            .when(self.inspects(w), |d| d.child(self.inspector_panel(cx))),
                    ),
            )
            .when(self.sidebar, |d| {
                d.child(self.handle("side-edge", side, Grab::Sidebar, cx))
            })
            .children(self.progress(cx))
            .children(self.floating(w, cx))
    }
}
impl Browser {
    /// What of a theme belongs to the window itself. Each is told only once: a
    /// new blur every frame would restart the compositor.
    fn dress(&mut self, w: &mut Window) {
        let glass = look().theme.glass;
        if std::mem::replace(&mut self.glass, glass) != glass {
            w.set_background_appearance(if glass {
                WindowBackgroundAppearance::Blurred
            } else {
                WindowBackgroundAppearance::Opaque
            });
        }
        let top = self.top();
        if std::mem::replace(&mut self.lights, top) != top {
            w.set_traffic_light_position(point(px(18.), px(((top - 14.) / 2.).round())))
        }
    }
    fn shows_tabs(&self) -> bool {
        self.tabs.open.len() > 1 || !self.settings.hide_tabs
    }
    /// Something new gets its name as soon as it is in the list.
    fn rename_made(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(path) = &self.rename_after else {
            return;
        };
        let row = self.pane().rows.iter().find(|e| e.path == *path);
        let Some(made) = row.map(|e| (e.path.clone(), e.is_dir)) else {
            return;
        };
        self.rename_after = None;
        self.rename(vec![made], w, cx)
    }
    /// Dialogs, popovers and the palette. What is typed in place has none.
    fn floating(&self, w: &Window, cx: &mut Cx) -> Vec<AnyElement> {
        let still = self.settings.still;
        let quick = look().theme.quick;
        let layer = |id: &'static str| div().id(id).absolute().inset_0().occlude();
        let dim = rgba(0x000000_33);
        let mut all = vec![];
        match self.panel {
            "" | "Find" | "Rename" | "Go to Folder" => {}
            "Sidebar Name" if !self.custom.in_editor() => {}
            "Command Palette" => {
                let card = theme::arrive(
                    div().child(self.dialog(w, cx)),
                    self.panel,
                    point(0., -8.),
                    quick,
                    still,
                );
                // As high as macOS puts Spotlight.
                let layer = layer("palette").flex().justify_center().items_start();
                all.push(layer.pt(px(76.)).child(card).into_any_element())
            }
            "View Options" => {
                let card = theme::arrive(
                    div().child(self.dialog(w, cx)),
                    self.panel,
                    point(0., 6.),
                    quick,
                    still,
                );
                all.push(
                    layer("popover")
                        .on_any_mouse_down(cx.listener(|app, _, w, cx| app.dismiss(w, cx)))
                        .child(self.by_the_bar(card, w))
                        .into_any_element(),
                )
            }
            "Icon and Color" => {
                if self.custom.in_editor() {
                    all.push(
                        layer("shade")
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(dim)
                            .child(self.editor_sheet(cx))
                            .into_any_element(),
                    )
                }
                let card = theme::arrive(
                    div().child(self.dialog(w, cx)),
                    self.panel,
                    point(-6., 0.),
                    quick,
                    still,
                );
                let place = anchored()
                    .position(self.custom.at() + point(px(12.), px(-20.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                            .child(card),
                    );
                all.push(
                    layer("popover")
                        .on_any_mouse_down(cx.listener(|app, _, w, cx| app.close_look(w, cx)))
                        .child(place)
                        .into_any_element(),
                )
            }
            _ => {
                let bar = self.panel == "Customize Toolbar";
                // Naming something in the editor leaves the editor as it is.
                let key = match self.panel {
                    "Sidebar Name" => "Edit Sidebar",
                    panel => panel,
                };
                let card = theme::arrive(
                    div()
                        .size_full()
                        .flex()
                        .justify_center()
                        // The toolbar itself is what that sheet is about.
                        .when(!bar, |d| d.items_center())
                        .when(bar, |d| d.items_start())
                        .child(self.dialog(w, cx)),
                    key,
                    point(0., 6.),
                    quick,
                    still,
                );
                all.push(
                    layer("shade")
                        .flex()
                        .justify_center()
                        .bg(dim)
                        // The toolbar itself is what this sheet is about.
                        .when_else(
                            bar,
                            |d| d.top(px(self.top())).items_start(),
                            |d| d.items_center(),
                        )
                        .child(card)
                        .into_any_element(),
                )
            }
        }
        all
    }
    /// The view options stand over the button that opens them.
    fn by_the_bar(&self, card: AnyElement, w: &Window) -> Div {
        let bar = &look().theme.bar;
        let widths = self.pane_widths(w);
        let edge = self.side_width() + widths[..=self.active].iter().sum::<f32>();
        let slider = self.pane().opts.mode == 0 && self.pane().query.is_empty();
        let height = bar.height + 2. * bar.margin + 6.;
        let right = f32::from(w.viewport_size().width) - edge;
        div()
            .absolute()
            .right(px((right + if slider { 60. } else { 8. }).max(8.)))
            .map(|d| {
                if bar.top {
                    let tabs = if self.shows_tabs() { 36. } else { 0. };
                    d.top(px(self.top() + tabs + height))
                } else {
                    d.bottom(px(height))
                }
            })
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(card)
    }
    /// One pane: its files and, below or above them, its bar.
    fn pane_view(&mut self, i: usize, w: &Window, cx: &mut Cx) -> AnyElement {
        // Gathered files wait in the pane they would go to.
        let shelf = self.shelf > 0 && self.active == i;
        let shelf = shelf.then(|| self.shelf_bar(cx).into_any_element());
        let p = &self.panes[i];
        let t = look();
        let bar = self.pane_bar(i, w, cx);
        let files = self.body(i, cx);
        let from = match p.heading {
            _ if p.arrival == 0 => 0.,
            Heading::Inward => t.theme.travel,
            Heading::Outward => -t.theme.travel,
            Heading::Elsewhere => 0.,
        };
        // Only what is inside the sheet moves; its edges and the bar stay put.
        let files = div()
            .flex_1()
            .min_h_0()
            .m(px(t.theme.margin))
            .when(t.theme.bar.top, |d| d.mt_0())
            .when(!t.theme.bar.top && t.theme.bar.margin == 0., |d| {
                d.when(t.theme.margin > 0., |d| d.mb(px(t.theme.margin / 2.)))
            })
            .rounded(px(t.theme.corner))
            .overflow_hidden()
            .bg(t.list)
            .when(t.theme.outlined, |d| d.border_1().border_color(t.line))
            .when_some(t.fade, |d, [middle, end]| {
                d.bg(linear_gradient(
                    180.,
                    linear_color_stop(theme::over(t.list, middle), 0.),
                    linear_color_stop(theme::over(t.list, end), 1.),
                ))
            })
            .child(theme::arrive(
                files,
                ("arrival", (p.arrival << 1) + i as u64),
                point(from, 0.),
                t.theme.standard,
                self.settings.still,
            ));
        let files = files.into_any_element();
        let parts: Vec<_> = if t.theme.bar.top {
            [Some(bar), Some(files), shelf]
                .into_iter()
                .flatten()
                .collect()
        } else {
            [Some(files), shelf, Some(bar)]
                .into_iter()
                .flatten()
                .collect()
        };
        col()
            .id(("pane", i))
            .role(Role::Group)
            .aria_label(name(p.base()))
            .w(px(p.width))
            .flex_shrink_0()
            .min_w_0()
            .h_full()
            .when(i == 1, |d| d.border_l_1().border_color(t.line))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, _, cx| app.activate(i, cx)),
            )
            .children(parts)
            .into_any_element()
    }
    pub fn activate(&mut self, i: usize, cx: &mut Cx) {
        if self.active != i && i < self.panes.len() {
            if self.panel == "Find" {
                self.panel = ""
            }
            self.active = i;
            self.free_space(cx);
            cx.notify()
        }
    }
}
