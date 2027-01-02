//! The window: sidebar, toolbar, tabs, panes and whatever floats over them.
use super::*;
use theme::{Heading, look};

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
/// A system symbol or a sign of ours, or an empty place if there is none by the name.
pub fn symbol(name: &str, size: f32, color: Rgba) -> Div {
    symbol_picture(platform::symbol(name, size, color))
}
pub fn symbol_picture(picture: Option<platform::Picture>) -> Div {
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
pub fn button(label: impl Into<SharedString>, cmd: &'static str, cx: &mut Cx) -> theme::Highlight {
    let t = look();
    let button = t.button;
    push(label.into(), cmd, cx)
        .active(move |s| s.bg(button))
        .highlight(t.button, t.pressed, false)
}
/// Keep the label readable and remove the action while it is unavailable.
pub fn disabled_button(label: impl Into<SharedString>, cmd: &'static str) -> theme::Highlight {
    let t = look();
    button_body(label.into(), cmd)
        .aria_description(tr("Unavailable"))
        .text_color(t.soft)
        .highlight(t.button, t.button, false)
}

fn push(label: SharedString, cmd: &'static str, cx: &mut Cx) -> Stateful<Div> {
    button_body(label, cmd).on_click(cx.listener(move |app, _, w, cx| app.run(cmd, w, cx)))
}
fn button_body(label: SharedString, cmd: &'static str) -> Stateful<Div> {
    let t = look();
    row()
        .id(SharedString::from(cmd))
        .role(Role::Button)
        .aria_label(label.clone())
        .justify_center()
        .flex_shrink_0()
        .h(px(24.))
        .px(px(12.))
        .rounded(theme::pill())
        .text_color(t.ink)
        .text_size(px(13.))
        .child(label)
}
/// A framed field, for the one that is being typed in.
pub fn field(input: &Entity<input::TextInput>) -> Div {
    let t = look();
    row()
        .px(px(5.))
        .rounded(theme::round(5.))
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
) -> theme::Highlight {
    let t = look();
    let accent = t.accent_fill;
    push(label.into(), cmd, cx)
        .active(move |s| s.bg(accent))
        .text_color(t.on_accent)
        .highlight(accent, t.accent_hover, false)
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
            .rounded(theme::round(5.))
            .px(px(7.))
            .py(px(3.))
            .child(self.0.clone())
    }
}
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

/// Which slider currently holds keyboard focus for arrow-key adjustments.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slider {
    IconSize(Option<usize>),
    Zoom,
    RowContrast,
    Gradient,
}

/// What the pointer holds on to between pressing and letting go.
#[derive(Clone)]
pub enum Grab {
    /// The strip at the top, which moves the window.
    Window,
    /// The lines between the parts of the window, and how far to the right of
    /// each it was grabbed: the line stays as far from the pointer.
    Sidebar(f32),
    /// The left edge of the inspector.
    Info(f32),
    /// The line between two panes.
    Split(f32),
    /// The left edge of a column: its pane, whether it was Projects, its place
    /// in the list, where it was grabbed, and how wide it was then.
    Column(usize, bool, usize, f32, f32),
    Marquee(Box<files::Marquee>),
    IconSize(Bounds<Pixels>),
    Zoom(Bounds<Pixels>),
    /// One of the sliders in steps.
    Level(Slider, Bounds<Pixels>),
    /// The map of a project: whose, where it was taken, and what was there.
    Map(usize, Point<Pixels>, (f32, f32)),
    /// Pane, divider, starting height and proportions of the three sections.
    History(usize, usize, Pixels, [f32; 3]),
    /// Pane, starting pointer y and starting split ratio for inspector Changes.
    Changes(usize, Pixels, f32),
    /// The thumb of a scroll bar and how far from its top it was grabbed.
    Scroll(UniformListScrollHandle, f32),
    /// The bar below the list of a pane, and where in it.
    Sideways(usize, f32),
}

impl Grab {
    /// What the pointer looks like all the while this is held, also where it is
    /// no longer over it: a line stops at its limit and the pointer goes on.
    fn cursor(&self) -> Option<CursorStyle> {
        match self {
            Grab::Sidebar(_) | Grab::Info(_) | Grab::Split(_) | Grab::Column(..) => {
                Some(CursorStyle::ResizeLeftRight)
            }
            Grab::History(..) | Grab::Changes(..) => Some(CursorStyle::ResizeUpDown),
            _ => None,
        }
    }
    /// Which line between two parts this is, if it is one.
    #[cfg(feature = "snapshots")]
    pub fn line(&self) -> Option<&'static str> {
        match self {
            Grab::Sidebar(_) => Some("sidebar"),
            Grab::Info(_) => Some("info"),
            Grab::Split(_) => Some("split"),
            Grab::Column(..) => Some("column"),
            Grab::History(..) | Grab::Changes(..) => Some("section"),
            _ => None,
        }
    }
}

const SIDEBAR: std::ops::RangeInclusive<f32> = 150.0..=340.;
pub const INSPECTOR: f32 = 264.;
const INFO: std::ops::RangeInclusive<f32> = 220.0..=900.;
/// How wide the details are to begin with where they are maps.
pub const MAP: f32 = 460.;
const INFO_ROOM: f32 = 290. + *INFO.start();

impl Browser {
    pub fn side_width(&self) -> f32 {
        (self.full_side_width() * self.side_open).round()
    }
    pub fn full_side_width(&self) -> f32 {
        self.settings
            .sidebar_width()
            .clamp(*SIDEBAR.start(), *SIDEBAR.end())
    }
    /// The files keep enough room for their names and dates.
    fn full_info_width(&self, w: &Window) -> f32 {
        let room = f32::from(w.viewport_size().width) - self.side_width() - 320.;
        let most = room.clamp(*INFO.start(), *INFO.end());
        let wide = if self.pane().find.projects {
            self.settings.map_width
        } else {
            self.settings.info_width
        };
        wide.clamp(*INFO.start(), most).round()
    }
    fn info_width(&self, w: &Window) -> f32 {
        (self.full_info_width(w) * self.info_open).round()
    }
    /// Info can borrow the sidebar's space without changing the tab's preference.
    pub fn fits_info(&self, w: &Window) -> bool {
        f32::from(w.viewport_size().width) >= INFO_ROOM
    }
    fn room_for_both(&self, w: &Window) -> bool {
        f32::from(w.viewport_size().width) >= INFO_ROOM + self.full_side_width()
    }
    fn shows_sidebar(&self, w: &Window) -> bool {
        self.sidebar && (!self.inspector || !self.fits_info(w) || self.room_for_both(w))
    }
    pub fn toggle_sidebar(&mut self, w: &Window) {
        self.sidebar = !self.shows_sidebar(w);
        if self.sidebar && !self.room_for_both(w) {
            self.inspector = false
        }
    }
    /// How wide each pane is. Everything in a pane is laid out from this.
    fn pane_widths(&self, w: &Window) -> [f32; 2] {
        let room =
            (f32::from(w.viewport_size().width) - self.side_width() - self.info_width(w)).max(0.);
        if self.panes.len() < 2 {
            return [room, 0.];
        }
        let first = (room * self.split).clamp(200f32.min(room / 2.), (room - 200.).max(room / 2.));
        [first.round(), (room - first.round()).max(0.)]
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
            Grab::Window => {
                // macOS takes over from here, and may keep the release.
                self.grab = None;
                // Offscreen there is nothing to move.
                if !w.is_fullscreen() && !cfg!(feature = "snapshots") {
                    w.start_window_move()
                }
                return;
            }
            Grab::Sidebar(from) => {
                let x = x - from;
                self.settings.side_resized = true;
                let mut most = *SIDEBAR.end();
                if self.inspector && self.fits_info(w) {
                    most = most.min(f32::from(w.viewport_size().width) - INFO_ROOM)
                }
                self.settings.side_width = x.clamp(*SIDEBAR.start(), most.max(*SIDEBAR.start()))
            }
            Grab::Info(from) => {
                let x = x - from;
                let right = f32::from(w.viewport_size().width);
                let wide = (right - x).clamp(*INFO.start(), *INFO.end());
                if self.pane().find.projects {
                    self.settings.map_width = wide
                } else {
                    self.settings.info_width = wide
                }
            }
            Grab::Split(from) => {
                let x = x - from;
                let [a, b] = self.pane_widths(w);
                if a + b > 0. {
                    self.split = ((x - self.side_width()) / (a + b)).clamp(0.2, 0.8);
                    // Snaps to equal halves, which is hard to hit by hand.
                    if (self.split - 0.5).abs() < 0.015 {
                        self.split = 0.5
                    }
                }
            }
            Grab::Column(i, projects, field, from, width) => {
                if let Some(p) = self.panes.get_mut(i)
                    && p.find.projects == projects
                {
                    p.resize_column(field, width + x - from)
                }
            }
            Grab::Marquee(mut m) => {
                self.sweep(&mut m, e.position);
                self.grab = Some(Grab::Marquee(m))
            }
            Grab::IconSize(track) if track.size.width > px(0.) => {
                let part = bar::slider_part(e.position.x, track);
                self.resize_icons(settings::size_at(part), cx)
            }
            Grab::Zoom(track) if track.size.width > px(0.) => {
                let part = bar::slider_part(e.position.x, track);
                self.set_zoom(settings::zoom_at(part), false, cx)
            }
            Grab::Level(slider, track) if track.size.width > px(0.) => {
                let part = bar::slider_part(e.position.x, track);
                self.set_level(slider, theme::level_at(part), false, cx)
            }
            Grab::IconSize(_) | Grab::Zoom(_) | Grab::Level(..) => {}
            Grab::Map(i, from, at) => self.drag_map(i, from, at, e.position),
            Grab::History(i, split, y, weights) => {
                self.drag_history(i, split, weights, e.position.y - y)
            }
            Grab::Changes(i, y, start) => self.drag_changes(i, start, e.position.y - y),
            Grab::Scroll(list, from) => files::scroll_to(&list, e.position.y, from),
            Grab::Sideways(i, from) => {
                if let Some(p) = self.panes.get(i) {
                    p.scroll_sideways(e.position.x, from)
                }
            }
        }
        cx.notify()
    }
    fn let_go(&mut self, cx: &mut Cx) {
        match self.grab.take() {
            Some(Grab::Sidebar(_) | Grab::Info(_) | Grab::Zoom(_) | Grab::Level(..)) => self.save(cx),
            Some(Grab::Column(i, projects, ..)) => {
                if let Some(p) = self.panes.get_mut(i) {
                    let names = p.let_go_of_column();
                    if let Some(names) = names
                        && p.find.projects == projects
                        && i == self.active
                    {
                        let columns = p.list_columns().to_vec();
                        self.keep_columns(&columns, names, cx)
                    }
                }
            }
            Some(Grab::Split(_)) => {
                self.settings.split = self.split;
                self.save(cx)
            }
            Some(Grab::Marquee(_)) => self.follow(cx),
            _ => {}
        }
        cx.notify()
    }
    /// Window-wide drag and slider-focus listeners that still fire over
    /// `.occlude()` overlays (like View Options or dialogs) and outside window bounds.
    fn grab_events(&self, cx: &mut Cx) -> impl IntoElement {
        let on_move = cx.listener(|app, e: &MouseMoveEvent, w, cx| {
            app.carry_tab(e.position, w, cx);
            if app.grab.is_some() {
                app.dragged(e, w, cx);
            }
        });
        let on_up = cx.listener(|app, e: &MouseUpEvent, w, cx| {
            if e.button == MouseButton::Left {
                app.let_go_of_tab(e.position, w, cx)
            }
            if e.button == MouseButton::Left && app.grab.is_some() {
                app.let_go(cx);
            }
        });
        let on_down = cx.listener(|app, _: &MouseDownEvent, _, cx| {
            if app.active_slider.take().is_some() {
                cx.notify();
            }
        });
        let cursor = self.grab.as_ref().and_then(Grab::cursor);
        canvas(
            |_, _, _| {},
            move |_, _, w, _| {
                if let Some(cursor) = cursor {
                    w.set_window_cursor_style(cursor)
                }
                w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture {
                        on_move(e, w, cx);
                    }
                });
                w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture {
                        on_up(e, w, cx);
                    }
                });
                w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture {
                        on_down(e, w, cx);
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
    /// The place to take hold of the line between two parts. `x` is where that
    /// is in the window, and `left` how far that is from what this is put in.
    fn handle(
        &self,
        id: &'static str,
        x: f32,
        left: f32,
        grab: fn(f32) -> Grab,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        grip(left).id(id).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                app.grab = Some(grab(f32::from(e.position.x) - x));
                if matches!(app.grab, Some(Grab::Split(_))) && e.click_count == 2 {
                    app.split = 0.5;
                    app.let_go(cx)
                }
            }),
        )
    }
}
/// How far to each side of a line it can be taken hold of.
pub const REACH: f32 = 4.;
/// Where an upright line can be taken hold of, as far to its left as to its
/// right. The line is one point wide and begins at `line`.
pub fn grip(line: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(line - REACH))
        .w(px(2. * REACH + 1.))
        .cursor_ew_resize()
}
/// Holding this moves the window. macOS is told to leave it to the app, or it
/// would also move when something in the strip is dragged.
pub fn moves_window(cell: Stateful<Div>, cx: &mut Cx) -> Stateful<Div> {
    cell.window_control_area(WindowControlArea::Drag)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|app, _, _, _| app.grab = Some(Grab::Window)),
        )
        .on_click(|e, w, _| {
            if e.click_count() == 2 {
                w.titlebar_double_click()
            }
        })
}
impl Render for Browser {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let t = theme::apply(&self.settings, self.palette.preview_theme, w);
        theme::begin_frame(self.settings.still, cx);
        // Offscreen it is always the one in front.
        self.front = w.is_window_active() || cfg!(feature = "snapshots");
        self.icons.draw();
        self.vanish.begin();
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
            .child(self.grab_events(cx));
        let typing_filter = (self.page == Some("Shortcuts")
            && self.input.focus_handle(cx).is_focused(w))
            || self.editing_text(w, cx).is_some();
        self.keep_renaming();
        let modal_without_input = matches!(
            self.panel,
            "Confirm" | "Error" | settings::about::LICENSES | update::PANEL
        );
        if (modal_without_input || (self.panel.is_empty() && !typing_filter))
            && !self.focus.is_focused(w)
        {
            w.focus(&self.focus, cx)
        }
        // A click on the toolbar or the sidebar took the keyboard from it.
        if matches!(self.panel, "Find" | "Rename" | "Go to Folder")
            && self.page.is_none()
            && self.focus.is_focused(w)
        {
            self.leave_field(w, cx)
        }
        for p in &mut self.panes {
            p.pick()
        }
        platform::timing::part("Menus", || self.sync_menus(w, cx));
        self.prepare_editor();
        if self.page == Some(intro::PAGE) {
            return base.child(self.intro_window(w, cx));
        }
        if let Some(page) = self.page {
            return base
                .child(self.settings_window(page, w, cx))
                .children(self.floating(w, cx));
        }
        if !cx.has_active_drag() {
            self.shelf_preview = None;
            self.forget_carried(w, cx)
        }
        let show_sidebar = self.shows_sidebar(w);
        self.side_open = theme::opening("sidebar-slide", show_sidebar, w);
        let inspecting = self.inspector && self.fits_info(w);
        if (inspecting || !self.inspector) && self.info_hint.take() == Some(self.news) {
            self.message = None;
        }
        self.info_open = theme::opening("info-slide", inspecting, w);
        self.dress(w);
        self.rename_made(w, cx);
        let widths = self.pane_widths(w);
        for (p, width) in self.panes.iter_mut().zip(widths) {
            if p.find.projects && p.opts.mode == 1 {
                p.measure_changes(&self.projects.index, self.settings.zoom, w);
            }
            p.fit(width)
        }
        if inspecting {
            self.inspect(self.active, inspector::Place::Panel, cx);
            self.contents_motion(self.active, w, cx);
            self.chart(self.active, w, cx)
        }
        self.compare(cx);
        for i in 0..self.panes.len() {
            if self.shows_sheet(i) {
                self.inspect(i, inspector::Place::Column, cx);
                self.contents_motion(i, w, cx);
                self.chart(i, w, cx)
            } else if !(inspecting && i == self.active) {
                self.clear_inspector(i, cx)
            }
        }
        if self.pane().find.projects {
            if !self.titled.as_os_str().is_empty() {
                self.titled.clear();
                w.set_window_title(&tr("Projects"));
                w.set_document_path(None);
            }
        } else if self.titled != *self.pane().base() {
            self.titled = self.pane().base().to_owned();
            w.set_window_title(&name(&self.titled));
            w.set_document_path(Some(&self.titled))
        }
        self.sync_preview(cx);
        let side = self.side_width();
        let split = side + widths[0];
        let info = self.info_width(w);
        let info_panel = (info > 0.).then(|| {
            div()
                .flex()
                .flex_shrink_0()
                .w(px(info))
                .h_full()
                .opacity(self.info_open)
                .overflow_hidden()
                .child(self.inspector_panel(self.full_info_width(w), cx))
        });
        let panes: Vec<_> = (0..self.panes.len())
            .map(|i| self.pane_view(i, w, cx))
            .collect();
        // It comes out from under the toolbar, and pushes the files down.
        let open = theme::opening("tab-strip", self.wants_strip(cx), w);
        self.strip.open = open;
        if open == 0. {
            self.strip.forget()
        }
        let strip = (open > 0.).then(|| {
            let bar = self.tab_bar(w, cx);
            col()
                .flex_shrink_0()
                .h(px((strip::HEIGHT * open).round()))
                .justify_end()
                .when(open < 1., |d| d.overflow_hidden().opacity(open))
                .child(bar)
        });
        let sidebar = (side > 0.).then(|| {
            div()
                .flex()
                .flex_shrink_0()
                .w(px(side))
                .h_full()
                .overflow_hidden()
                .opacity(self.side_open)
                .child(self.side(w, cx))
        });
        base.flex()
            .bg(t.window)
            // The buttons at the side of a mouse, and a swipe with three fingers.
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|app, _, w, cx| {
                    if app.panel.is_empty() {
                        app.run("Back", w, cx)
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|app, _, w, cx| {
                    if app.panel.is_empty() {
                        app.run("Forward", w, cx)
                    }
                }),
            )
            .children(sidebar)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    // There only the sidebar lets the desktop through.
                    .when(t.theme.modern, |d| d.bg(t.toolbar_base()))
                    .child(self.toolbar(w, cx))
                    .when(self.needs_strip(w), |d| {
                        d.child(theme::arrive(
                            self.search_strip(cx),
                            "search-strip",
                            point(0., -5.),
                            t.theme.quick,
                        ))
                    })
                    .children(strip)
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .children(panes)
                            .when(self.panes.len() == 2, |d| {
                                d.child(self.handle("split", split, split - side, Grab::Split, cx))
                            })
                            .children(info_panel)
                            .when(self.info_open == 1., |d| {
                                let right = widths[0] + widths[1];
                                d.child(self.handle("info-edge", side + right, right, Grab::Info, cx))
                            }),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(if w.is_fullscreen() { 12. } else { 95. }))
                    .top(px((self.top() - t.tool_height()) / 2.))
                    .group("toggle-sidebar")
                    .child(
                        self.side_button(cx)
                            .when(t.theme.chrome.glass_tools && show_sidebar, |d| {
                                d.invisible().group_hover("toggle-sidebar", |s| s.visible())
                            }),
                    ),
            )
            .when(self.side_open == 1., |d| {
                // Its line is the last of its own width.
                d.child(self.handle("side-edge", side, side - 1., Grab::Sidebar, cx))
            })
            .children(self.progress(w, cx))
            .children(self.floating(w, cx))
            .children(self.shelf_drop_box(w, cx))
            .children(self.vanish.view(w))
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
        let left = if look().theme.chrome.glass_tools {
            19.
        } else {
            18.
        };
        let lights = point(px(left), px(((self.top() - 14.) / 2.).round()));
        if std::mem::replace(&mut self.lights, lights) != lights {
            w.set_traffic_light_position(lights)
        }
    }
    pub fn shows_tabs(&self) -> bool {
        self.tabs.open.len() > 1 || self.settings.always_show_tabs()
    }
    /// Something new gets its name as soon as it is in the list.
    fn rename_made(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(path) = &self.rename_after else {
            return;
        };
        // A question or anything else that was opened meanwhile comes first.
        if !self.panel.is_empty() {
            self.rename_after = None;
            return;
        }
        let row = self.pane().rows.iter().find(|e| e.path == *path);
        let Some(made) = row.map(|e| (e.path.clone(), e.is_dir)) else {
            return;
        };
        self.rename_after = None;
        self.rename(vec![made], w, cx)
    }
    /// Dialogs, popovers and the palette. What is typed in place has none.
    fn floating(&self, w: &mut Window, cx: &mut Cx) -> Vec<AnyElement> {
        let quick = look().theme.quick;
        // The window can still be moved by its top with something over it. The
        // sheet for the toolbar begins below that.
        let top = match self.page {
            Some(_) => 30.,
            None if self.panel == "Customize Toolbar" => 0.,
            None => self.top(),
        };
        let hold = |cx: &mut Cx| {
            let strip = div().id("window-top").absolute().top_0().left_0().right_0();
            moves_window(strip, cx).h(px(top))
        };
        let layer = |id: &'static str, cx: &mut Cx| {
            let all = div().id(id).absolute().inset_0().occlude();
            all.child(hold(cx))
        };
        let dim = rgba(0x000000_33);
        let mut all = vec![];
        // Keep the sheet mounted while editing its name or icon. Closing the
        // popover should neither reset its scrolling nor replay its entrance.
        if self.page.is_none()
            && (self.panel == "Edit Sidebar"
                || self.custom.in_editor()
                    && matches!(
                        self.panel,
                        "Sidebar Name" | "Icon and Color" | "Reset the sidebar?"
                    ))
        {
            let sheet = div()
                .size_full()
                .pt(px(34.))
                .pb(px(10.))
                .flex()
                .items_center()
                .justify_center()
                .child(self.editor_sheet(cx));
            all.push(
                layer("shade", cx)
                    .bg(dim)
                    .child(theme::arrive(sheet, "Edit Sidebar", point(0., 6.), quick))
                    .into_any_element(),
            );
        }
        match self.panel {
            "" | "Find" | "Rename" | "Go to Folder" | beside::PANEL => {}
            "Sidebar Name" | "Edit Sidebar" => {}
            "Command Palette" => {
                let card = theme::arrive(
                    div().child(self.dialog(w, cx)),
                    self.panel,
                    point(0., -8.),
                    quick,
                );
                // As high as macOS puts Spotlight.
                let layer = layer("palette", cx).flex().justify_center().items_start();
                all.push(layer.pt(px(76.)).child(card).into_any_element())
            }
            "View Options" => {
                let card = theme::arrive(
                    div().child(self.dialog(w, cx)),
                    self.panel,
                    point(0., 6.),
                    quick,
                );
                all.push(
                    layer("popover", cx)
                        .on_any_mouse_down(cx.listener(|app, _, w, cx| app.dismiss(w, cx)))
                        .child(self.by_the_bar(card, w))
                        .into_any_element(),
                )
            }
            "Icon and Color" => {
                let card = theme::arrive(
                    div().child(self.dialog(w, cx)),
                    self.panel,
                    point(-6., 0.),
                    quick,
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
                    layer("popover", cx)
                        .on_any_mouse_down(cx.listener(|app, _, w, cx| app.close_look(w, cx)))
                        .child(place)
                        .into_any_element(),
                )
            }
            _ => {
                let bar = self.panel == "Customize Toolbar";
                let card = theme::arrive(
                    div()
                        .size_full()
                        .flex()
                        .justify_center()
                        // The toolbar itself is what that sheet is about.
                        .when(!bar, |d| d.items_center())
                        .when(bar, |d| d.items_start())
                        .child(self.dialog(w, cx)),
                    self.panel,
                    point(0., 6.),
                    quick,
                );
                all.push(
                    layer("shade", cx)
                        .flex()
                        .justify_center()
                        // A low window has its buttons clear of the sheet.
                        .when(!bar, |d| d.pt(px(34.)).pb(px(10.)))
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
    /// Distance from the top or bottom of the window to View Options.
    /// The card also uses this to keep its scrolling area inside the window.
    pub fn view_options_offset(&self, w: &Window) -> f32 {
        let bar = look().path_bar();
        let height = if self.shows_bar(self.active) {
            bar.height + look().theme.chrome.status_height + 2. * bar.margin + 6.
        } else {
            8.
        };
        if bar.top {
            let tabs = (strip::HEIGHT * self.strip.open).round();
            let search = if self.needs_strip(w) { 38. } else { 0. };
            self.top() + tabs + search + height
        } else {
            height
        }
    }
    /// The view options stand over the button that opens them.
    fn by_the_bar(&self, card: AnyElement, w: &Window) -> Div {
        let widths = self.pane_widths(w);
        let edge = self.side_width() + widths[..=self.active].iter().sum::<f32>();
        let slider = self.shows_bar(self.active)
            && self.pane().opts.mode == 0
            && !self.pane().searching()
            && widths[self.active] >= 400.;
        let width = f32::from(w.viewport_size().width);
        let right = width - edge + if slider { 60. } else { 8. };
        let offset = px(self.view_options_offset(w));
        div()
            .absolute()
            // In a narrow left pane the 390-point card can extend into its neighbor.
            .right(px(right.clamp(8., (width - 398.).max(8.))))
            .when_else(
                look().theme.bar.top,
                |d| d.top(offset),
                |d| d.bottom(offset),
            )
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(card)
    }
    /// Whether a pane has its strip with the path. Turned off it still comes
    /// back for as long as it has something to ask or to say.
    fn shows_bar(&self, i: usize) -> bool {
        look().bar_shown
            || self.active == i
                && (matches!(self.panel, "Go to Folder" | beside::PANEL) || self.message.is_some())
    }
    /// One pane: its files and, below or above them, its bar.
    fn pane_view(&mut self, i: usize, w: &mut Window, cx: &mut Cx) -> AnyElement {
        // Gathered files wait in the pane they would go to.
        let shelf = (self.shelf > 0 && self.active == i).then(|| {
            self.shelf_bar(self.pane_widths(w)[i], cx)
                .into_any_element()
        });
        let t = look();
        let strip = t.path_bar();
        let shows_bar = self.shows_bar(i);
        let bar = shows_bar.then(|| self.pane_bar(i, w, cx));
        let files = self.body(i, w, cx);
        let p = &self.panes[i];
        let from = match p.heading {
            Heading::Inward => t.theme.travel,
            Heading::Outward => -t.theme.travel,
            Heading::Elsewhere => 0.,
        };
        // Only what is inside the sheet moves; its edges and the bar stay put.
        let files = div()
            .flex_1()
            .min_h_0()
            .m(px(t.theme.margin))
            .when(strip.top && shows_bar, |d| d.mt_0())
            .when(shows_bar && !strip.top && shelf.is_none(), |d| {
                if strip.margin > 0. {
                    d.mb_0()
                } else if t.theme.margin > 0. {
                    d.mb(px(t.theme.margin / 2.))
                } else {
                    d
                }
            })
            .rounded(px(t.theme.corner))
            .overflow_hidden()
            .bg(t.list)
            .when(t.theme.outlined, |d| d.border_1().border_color(t.line))
            .child(theme::arrive(
                files,
                (
                    "arrival",
                    (p.arrival << 3) | ((p.opts.mode as u64) << 1) | i as u64,
                ),
                point(from, 0.),
                t.theme.standard,
            ));
        let files = files.into_any_element();
        let parts: Vec<_> = if strip.top {
            [bar, Some(files), shelf].into_iter().flatten().collect()
        } else {
            [Some(files), shelf, bar].into_iter().flatten().collect()
        };
        col()
            .id(("pane", i))
            .role(Role::Group)
            .aria_label(name(p.base()))
            .w(px(p.width))
            .flex_shrink_0()
            .min_w_0()
            .h_full()
            .when(i == 1, |d| d.border_l_1().border_color(t.divider))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, _, cx| app.activate(i, cx)),
            )
            .on_any_mouse_down(cx.listener(move |app, e: &MouseDownEvent, w, cx| {
                if matches!(e.button, MouseButton::Navigate(_)) && app.panel.is_empty() {
                    app.leave_field(w, cx);
                    app.activate(i, cx)
                }
            }))
            .relative()
            .children(parts)
            // The bar says which of two panes has the keyboard. Without it:
            .when(
                !shows_bar && self.panes.len() == 2 && self.active == i,
                |d| {
                    let mark = div().absolute().top_0().left_0().right_0();
                    d.child(mark.h(px(2.)).bg(t.accent))
                },
            )
            .into_any_element()
    }
    pub fn activate(&mut self, i: usize, cx: &mut Cx) {
        if self.active != i && i < self.panes.len() {
            if self.panel == "Find" {
                self.panel = ""
            }
            if matches!(self.active_slider, Some(Slider::IconSize(Some(other))) if other != i) {
                self.active_slider = None;
            }
            self.active = i;
            self.free_space(cx);
            cx.notify()
        }
    }
}
