//! What someone sees when they open Found for the first time: where it differs
//! from Finder, each thing shown and not only said, and then the few settings
//! worth choosing right away. It asks whether one is a developer, and for those
//! it turns into another one: its steps are commits down the side, with what
//! Found does for projects on a branch and a search for them at the end. Both
//! stand on a dark ground; only the small windows in them wear the theme.
use super::*;
use std::time::Duration;
use view::{col, row, symbol};

mod art;
mod look;
mod portrait;
mod rail;
mod replace;
mod scenes;
mod seek;
mod setup;
mod turn;
use art::*;
use portrait::portrait;
use rail::ROOT;
use setup::words;

pub const PAGE: &str = "Welcome";
const WIDTH: f32 = 1060.;
const HEIGHT: f32 = 620.;
/// How wide the side with the steps is.
const RAIL: f32 = 214.;
pub const SIZE: Size<f32> = Size {
    width: WIDTH,
    height: HEIGHT,
};
/// Of the window that only looks for projects.
pub const ALONE: Size<f32> = Size {
    width: WIDTH - RAIL,
    height: HEIGHT,
};
/// The room to the right of the words.
const STAGE: Size<f32> = Size {
    width: 450.,
    height: 410.,
};
const COLUMN: f32 = 282.;
/// Where things are in the window. For developers they make room for the side.
struct Layout {
    stage: Point<f32>,
    /// Where the words begin.
    margin: f32,
    top: f32,
    /// The middle of the small folder, and its size.
    root: Point<f32>,
    small: f32,
    footer: f32,
}
fn layout() -> &'static Layout {
    if dev() {
        &Layout {
            stage: Point { x: 566., y: 86. },
            margin: RAIL + 42.,
            top: 100.,
            root: ROOT,
            small: 0.066,
            footer: HEIGHT - 60.,
        }
    } else {
        &Layout {
            stage: Point { x: 478., y: 92. },
            margin: 148.,
            top: 188.,
            root: Point { x: 174., y: 136. },
            small: 0.092,
            footer: HEIGHT - 78.,
        }
    }
}

const HELLO: usize = 0;
/// From here to the theme it is about projects, before it about files.
const TREES: usize = 5;
const THEME: usize = 7;
const FOLDERS: usize = 8;
const REPLACE: usize = 9;
const ACCESS: usize = 10;
const PROJECTS: usize = 11;
const STEPS: usize = 12;
/// The steps there are, for everyone else and for developers.
const USUAL: &[usize] = &[HELLO, 1, 2, 3, 4, THEME, FOLDERS, REPLACE, ACCESS];
const ALL: &[usize] = &[
    HELLO, 1, 2, 3, 4, TREES, 6, THEME, FOLDERS, REPLACE, ACCESS, PROJECTS,
];
/// When the welcome is complete, in seconds.
const OPENED: f32 = 4.2;
/// How long the folder takes to close behind everything.
const CLOSING: f32 = 1.15;

pub struct Intro {
    step: usize,
    /// Where the clock of this step started.
    since: Instant,
    /// The step before, and when it was left.
    from: usize,
    moved: Instant,
    /// It is over, and the last movement is on.
    closing: Option<Instant>,
    /// What of Finder's work is told about.
    part: stand_in::Part,
    /// Whether macOS lets Found read everything, once that is known.
    access: Option<bool>,
    studio: look::Studio,
    watch: Option<Task<()>>,
    /// The projects of the last step, and the one the keys are at.
    pub search: projects::find::Search,
    cursor: usize,
    scroll: ScrollHandle,
    /// The one for developers.
    dev: bool,
    /// When it became the other one, for as long as that can be seen.
    turned: Option<Instant>,
    /// Only the search, for someone who has long been welcomed.
    alone: bool,
    /// A moment of the step to stand still at, for a picture of it.
    #[cfg(feature = "snapshots")]
    pub held: Option<f32>,
}
impl Default for Intro {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            step: HELLO,
            since: now,
            from: HELLO,
            moved: now,
            closing: None,
            part: stand_in::Part::Windows,
            access: None,
            studio: Default::default(),
            watch: None,
            search: Default::default(),
            cursor: 0,
            scroll: Default::default(),
            dev: false,
            turned: None,
            alone: false,
            #[cfg(feature = "snapshots")]
            held: None,
        }
    }
}
impl Intro {
    fn steps(&self) -> &'static [usize] {
        if self.dev {
            ALL
        } else {
            USUAL
        }
    }
    /// The step that is so many further, if there is one.
    fn further(&self, by: isize) -> Option<usize> {
        let steps = self.steps();
        let at = steps.iter().position(|s| *s == self.step)?;
        steps.get(at.checked_add_signed(by)?).copied()
    }
    /// Seconds into becoming the other one.
    fn turning(&self) -> Option<f32> {
        let since = self.turned?;
        #[cfg(feature = "snapshots")]
        if let Some(t) = self.held {
            return Some(t);
        }
        let t = since.elapsed().as_secs_f32();
        (theme::moves() && t < turn::length(self.dev)).then_some(t)
    }
    /// Seconds into this step. Without motion everything has already happened.
    fn time(&self) -> f32 {
        #[cfg(feature = "snapshots")]
        if let Some(t) = self.held {
            return t;
        }
        if theme::moves() {
            self.since.elapsed().as_secs_f32()
        } else {
            f32::MAX
        }
    }
    fn since_moved(&self) -> f32 {
        if theme::moves() {
            self.moved.elapsed().as_secs_f32()
        } else {
            f32::MAX
        }
    }
    /// Skip to the end of the welcome. A click on one of its buttons gets here
    /// too, after the button has already gone on to a step of its own.
    fn hurry(&mut self) {
        let whole = Duration::from_secs_f32(OPENED);
        self.turned = None;
        if self.step == HELLO && self.since.elapsed() < whole {
            self.since = Instant::now()
                .checked_sub(whole)
                .unwrap_or_else(Instant::now)
        }
    }
    #[cfg(feature = "snapshots")]
    pub fn told(&self) -> String {
        let s = &self.search;
        let names = s.found.iter().map(|one| name(&one.root));
        format!(
            "welcome {} {} found {} chosen {} done {} {}",
            if self.dev { "dev" } else { "usual" },
            self.step,
            s.found.len(),
            s.chosen(),
            s.done,
            names.collect::<Vec<_>>().join(" ")
        )
    }
    /// When nothing moves anymore, so that no more frames are asked for.
    fn length(&self) -> f32 {
        match self.step {
            HELLO => OPENED,
            step if step < THEME => scenes::LENGTHS[step - 1],
            REPLACE => replace::LENGTH,
            _ => 1.2,
        }
    }
}

/// Open it, or bring it to the front. `waiting` are the windows to open once it
/// is over, none of them meaning the folder that is chosen in it.
pub fn open(waiting: Option<Vec<Tabs>>, cx: &mut App) {
    open_as(waiting, false, cx)
}
/// Only the search for projects.
pub fn find(cx: &mut App) {
    open_as(None, true, cx)
}
fn open_as(waiting: Option<Vec<Tabs>>, alone: bool, cx: &mut App) {
    let known = cx.global::<session::Windows>().intro;
    if known.is_some_and(|known| known.update(cx, |_, w, _| w.activate_window()).is_ok()) {
        return;
    }
    let win = cx.global::<session::Windows>();
    if win.opening_intro || (waiting.is_none() && win.waiting.is_some()) {
        return;
    }
    let first = waiting.is_some();
    {
        let win = cx.global_mut::<session::Windows>();
        win.opening_intro = true;
        if first {
            win.waiting = waiting;
        }
    }
    let (title, room) = if alone {
        ("Find Projects", ALONE)
    } else {
        ("Welcome to Found", SIZE)
    };
    let bounds = Bounds::centered(None, room.map(px), cx);
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(tr(title).into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(14.))),
        }),
        app_owns_titlebar_drag: true,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        is_resizable: false,
        ..Default::default()
    };
    let opened = cx.open_window(options, move |w, cx| {
        let win = cx.global_mut::<session::Windows>();
        win.intro = Some(w.window_handle());
        win.opening_intro = false;
        cx.new(|cx| {
            let mut app = Browser::with_page(Tabs::new(home()), Some(PAGE), w, cx);
            // macOS restarts Found once it was let in. Go on from there.
            app.intro_dress();
            if let Some(step) = app.settings.welcome.filter(|s| first && *s > 0) {
                let steps = app.intro.steps();
                let valid = steps
                    .iter()
                    .copied()
                    .rev()
                    .find(|&s| s <= step)
                    .unwrap_or(HELLO);
                app.intro_to(valid, cx)
            }
            if alone {
                app.intro_alone(cx)
            }
            app
        })
    });
    cx.spawn(async move |cx| match opened.await {
        Ok(handle) => cx.update(|cx| {
            let win = cx.global_mut::<session::Windows>();
            win.opening_intro = false;
            win.intro = Some(handle.into());
        }),
        Err(_) => cx.update(|cx| {
            cx.global_mut::<session::Windows>().opening_intro = false;
            if first {
                closed(cx)
            }
        }),
    })
    .detach();
    cx.activate(true)
}
/// Finished or put away, which is the same: it does not come back by itself.
pub fn closed(cx: &mut App) {
    if cx.global::<Settings>().welcome.is_some() {
        let settings = cx.global_mut::<Settings>();
        settings.welcome = None;
        settings.store()
    }
    let Some(mut windows) = cx.global_mut::<session::Windows>().waiting.take() else {
        return;
    };
    if windows.is_empty() {
        windows.push(Tabs::new(cx.global::<Settings>().first_folder()))
    }
    for tabs in windows {
        launch(tabs, cx)
    }
}

impl Browser {
    pub(crate) fn intro_to(&mut self, step: usize, cx: &mut Cx) {
        let now = Instant::now();
        let i = &mut self.intro;
        if i.closing.is_some() || step == i.step {
            return;
        }
        (i.from, i.moved) = (i.step, now);
        i.step = step;
        i.turned = None;
        // Nobody needs to see the files come together twice.
        i.since = match step {
            HELLO => now
                .checked_sub(Duration::from_secs_f32(OPENED))
                .unwrap_or(now),
            _ => now,
        };
        i.watch = None;
        if step >= ACCESS {
            self.watch_access(cx);
            if self.settings.welcome.is_some() {
                self.settings.welcome = Some(step);
                self.save(cx)
            }
        }
        cx.notify()
    }
    /// The one for whoever this is, as far as that is known.
    pub(crate) fn intro_dress(&mut self) {
        self.intro.dev = self.settings.developer
    }
    /// The same welcome, for the others. It is what is remembered, too.
    pub(crate) fn intro_turn(&mut self, dev: bool, cx: &mut Cx) {
        self.set(cx, |s| s.developer = dev);
        let now = Instant::now();
        let i = &mut self.intro;
        i.dev = dev;
        i.turned = Some(now);
        // Everything but that has happened already.
        i.since = now
            .checked_sub(Duration::from_secs_f32(OPENED))
            .unwrap_or(now);
        cx.notify()
    }
    /// Straight to the projects, and at it.
    pub(crate) fn intro_alone(&mut self, cx: &mut Cx) {
        (self.intro.alone, self.intro.dev) = (true, true);
        self.intro_to(PROJECTS, cx);
        self.look_for_projects(cx)
    }
    /// Whether what macOS lets Found be is on show in here.
    pub(crate) fn intro_replaces(&self) -> bool {
        self.page == Some(PAGE) && self.intro.step == REPLACE
    }
    fn intro_next(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(next) = self.intro.further(1) {
            return self.intro_to(next, cx);
        }
        let search = &self.intro.search;
        if self.intro.closing.is_some() || search.on {
            return;
        }
        if self.intro.step == PROJECTS && !search.done {
            return self.look_for_projects(cx);
        }
        self.intro_over(w, cx)
    }
    /// What was found and chosen is kept, and the window goes.
    fn intro_over(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.intro.closing.is_some() {
            return;
        }
        projects::find::keep_found(&self.intro.search, cx);
        self.intro.search.stop();
        if !theme::moves() || self.intro.alone {
            return w.remove_window();
        }
        self.intro.closing = Some(Instant::now());
        let end = cx
            .background_executor()
            .timer(Duration::from_secs_f32(CLOSING));
        cx.spawn_in(w, async move |_, cx| {
            end.await;
            cx.update(|w, _| w.remove_window()).ok();
        })
        .detach();
        cx.notify()
    }
    fn intro_back(&mut self, cx: &mut Cx) {
        if self.intro.alone {
            return;
        }
        if let Some(back) = self.intro.further(-1) {
            self.intro_to(back, cx)
        }
    }
    pub(super) fn intro_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        if k.modifiers.modified() {
            return;
        }
        match k.key.as_str() {
            "escape" if self.intro.alone => w.remove_window(),
            key @ ("up" | "down" | "space")
                if self.intro.step == PROJECTS && !self.intro.search.found.is_empty() =>
            {
                self.project_key(key, cx)
            }
            "right" if self.intro.step == PROJECTS => {}
            "enter" | "right" | "space" => self.intro_next(w, cx),
            "left" => self.intro_back(cx),
            "up" if self.intro.step == THEME => self.choose_next(-1, cx),
            "down" if self.intro.step == THEME => self.choose_next(1, cx),
            _ => {}
        }
    }

    pub(super) fn intro_window(&mut self, w: &mut Window, cx: &mut Cx) -> AnyElement {
        let i = &self.intro;
        wear(i.dev);
        let (step, t, turning) = (i.step, i.time(), i.turning());
        let closing = i.closing.map(|since| since.elapsed().as_secs_f32());
        if turning.is_some()
            || t < i.length()
            || i.since_moved() < 1.
            || closing.is_some()
            || i.studio.moving()
        {
            w.request_animation_frame()
        }
        let emblem = match turning {
            Some(u) => turn::emblem(self.intro.dev, u),
            None => self.emblem(t, closing),
        };
        // The words leave before the folder closes.
        let there = 1. - land(span(closing.unwrap_or(0.), 0., 0.25));
        let content = match step {
            HELLO => self.hello(t, turning, cx).into_any_element(),
            THEME => self.theme_step(t, w, cx).into_any_element(),
            FOLDERS => self.folders_step(t, cx).into_any_element(),
            REPLACE => self.replace_step(t, cx).into_any_element(),
            ACCESS => self.access_step(t, cx).into_any_element(),
            PROJECTS => self.projects_step(cx).into_any_element(),
            _ => self.difference(step, t, cx).into_any_element(),
        };
        let from = if self.intro.from > step { -18. } else { 18. };
        let content = if step == HELLO {
            content
        } else {
            theme::arrive(
                div().size_full().child(content),
                ("intro-step", step),
                point(from, 0.),
                280,
            )
        };
        let i = &self.intro;
        let (alone, dev) = (i.alone, i.dev);
        // It comes in from the side as the folder gets there.
        let part = glide(span(i.since_moved(), 0., 0.6));
        let rail = match (i.from == HELLO, step == HELLO) {
            _ if alone || !dev => 0.,
            (true, true) => 0.,
            (true, false) => part,
            (false, true) => 1. - part,
            (false, false) => 1. - glide(span(closing.unwrap_or(0.), 0.05, 0.5)),
        };
        let steps = (rail > 0.).then(|| self.rail(rail, w, cx));
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(ground())
            .text_color(if dev { rgb(PAPER) } else { chalk(0.94) })
            .font_family(".SystemUIFont")
            .children(turning.map(|u| turn::behind(dev, u)))
            .children(steps)
            .when(!alone, |d| d.child(emblem.show()))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(if alone { -RAIL } else { 0. }))
                    .w(px(WIDTH))
                    .h_full()
                    .opacity(there)
                    .child(content)
                    .child(self.footer(t, w, cx)),
            )
            .child(
                view::moves_window(div().id("intro-top"), cx)
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(38.)),
            )
            .into_any_element()
    }
    /// Large in the middle to say hello and goodbye, small over the words
    /// in between.
    fn emblem(&self, t: f32, closing: Option<f32>) -> Emblem {
        let i = &self.intro;
        let large = Emblem::opening(
            if i.step == HELLO { t } else { OPENED },
            // It makes room for the words once it is done.
            point(
                WIDTH / 2.,
                lerp(306., 226., glide(span(t, FILE_RISES + 0.1, 3.5))),
            ),
            0.33,
        );
        // The file goes down into the folder and throws paint coming up.
        let ducks = i.studio.ducks();
        let small = Emblem {
            center: layout().root,
            scale: layout().small * (1. + 0.1 * ducks),
            out: 1. - 0.8 * ducks,
            ..Emblem::opening(OPENED, point(0., 0.), 1.)
        };
        let between = |a: Emblem, b: Emblem, part: f32| Emblem {
            center: point(
                lerp(a.center.x, b.center.x, part),
                lerp(a.center.y, b.center.y, part),
            ),
            scale: lerp(a.scale, b.scale, part),
            ..b
        };
        if let Some(t) = closing {
            let middle = Emblem {
                center: point(WIDTH / 2., HEIGHT / 2. - 10.),
                scale: 0.33,
                ..small
            };
            let away = glide(span(t, 0.85, CLOSING));
            let mut e = between(small, middle, glide(span(t, 0.05, 0.6)));
            e.out = 1. - glide(span(t, 0.5, 0.82));
            e.scale *= 1. + 0.04 * bump(span(t, 0.78, 0.95)) + 0.5 * away;
            e.alpha = 1. - away;
            return e;
        }
        let part = glide(span(i.since_moved(), 0., 0.6));
        match (i.from == HELLO, i.step == HELLO) {
            (true, true) => large,
            (true, false) => between(large, small, part),
            (false, true) => between(small, large, part),
            (false, false) => small,
        }
    }
    /// `turning` is how long ago it was the other one's.
    fn hello(&self, t: f32, turning: Option<f32>, cx: &mut Cx) -> Div {
        let dev = self.intro.dev;
        // What stands here comes back from the folder in the same order.
        let t = turning.map_or(t, |u| turn::clock(dev, u));
        let rise = |from: f32| land(span(t, from, from + 0.6));
        let line = |y: f32, from: f32| {
            let part = rise(from);
            at(0., y + 12. * (1. - part), WIDTH, 40.)
                .flex()
                .justify_center()
                .opacity(part)
                .when(part <= 0., |d| d.invisible())
        };
        let (title, about, ..) = hello_words(dev);
        let title = tr(title);
        let title = line(352., 3.1).child(if dev {
            div()
                .font_family(theme::MONO)
                .text_size(px(30.))
                .child(turn::decoded(&title, span(t, 3.1, 3.9)))
        } else {
            div()
                .text_size(px(34.))
                .font_weight(FontWeight::BOLD)
                .child(title)
        });
        let question = line(536., 3.6).child(
            question("developer", dev)
                .on_click(cx.listener(move |app, _, _, cx| app.intro_turn(!dev, cx))),
        );
        div()
            .size_full()
            // A click hurries it along.
            .child(
                div()
                    .id("hurry")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.intro.hurry();
                        cx.notify()
                    })),
            )
            // What was there before goes first.
            .children(turning.map(|u| turn::before(dev, u)))
            .child(title)
            .child(
                line(400., 3.25)
                    .text_size(px(15.))
                    .text_color(chalk(0.72))
                    .child(tr(about)),
            )
            .child(
                line(456., 3.45).child(
                    row()
                        .gap(px(12.))
                        .child(
                            pill("skip", tr("Skip to Setup"), false)
                                .on_click(cx.listener(|app, _, _, cx| app.intro_to(THEME, cx))),
                        )
                        .child(
                            pill("start", tr("See What’s Different"), true)
                                .on_click(cx.listener(|app, _, w, cx| app.intro_next(w, cx))),
                        ),
                ),
            )
            .child(question)
    }
    /// One thing Finder does its way and Found another, and both of them acted
    /// out next to the words.
    fn difference(&mut self, step: usize, t: f32, cx: &mut Cx) -> Div {
        let words = &scenes::WORDS[step - 1];
        let turn = glide(span(t, words.turn - 0.2, words.turn + 0.2));
        let ended = land(span(
            t,
            scenes::LENGTHS[step - 1] - 0.3,
            scenes::LENGTHS[step - 1],
        ));
        // What Finder does is taken out and what Found does put in.
        let line = |sign: &'static str, color: u32, text: &str, lit: f32| {
            row()
                .items_start()
                .px(px(12.))
                .py(px(8.))
                .gap(px(10.))
                .bg(Rgba {
                    a: 0.11,
                    ..rgb(color)
                })
                .opacity(lerp(0.45, 1., lit.max(ended)))
                .child(div().flex_shrink_0().text_color(rgb(color)).child(sign))
                .child(div().flex_1().min_w_0().child(tr(text)))
        };
        let file = |sign: &'static str, name: &'static str| {
            row()
                .gap(px(10.))
                .text_color(chalk(0.6))
                .child(sign)
                .child(name)
        };
        let diff = col()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(EDGE))
            .bg(rgb(DEEP))
            .overflow_hidden()
            .pb(px(8.))
            .font_family(theme::MONO)
            .text_size(px(12.))
            .line_height(px(19.))
            .child(
                col()
                    .px(px(12.))
                    .py(px(8.))
                    .child(file("---", "Finder"))
                    .child(file("+++", "Found")),
            )
            .child(line("-", ROSE, words.finder, 1. - turn))
            .child(line("+", MINT, words.found, turn));
        let side = |mark: AnyElement, who: &'static str, text: &str, lit: f32| {
            row()
                .items_start()
                .gap(px(12.))
                .opacity(lerp(0.5, 1., lit.max(ended)))
                .child(
                    div()
                        .w(px(16.))
                        .h(px(20.))
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .child(mark),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(chalk(0.72))
                                .child(who),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .child(tr(text)),
                        ),
                )
        };
        let compared = if dev() {
            diff
        } else {
            let dot = div().size(px(8.)).rounded_full().bg(rgb(0x9A9BAA));
            let file = page(12., true);
            col()
                .pt(px(8.))
                .gap(px(20.))
                .child(side(
                    dot.into_any_element(),
                    "Finder",
                    words.finder,
                    1. - turn,
                ))
                .child(side(file.into_any_element(), "Found", words.found, turn))
        };
        let scene = self.scene(step, t, cx);
        div()
            .size_full()
            .child(column(tr(words.title)).child(compared))
            .child(
                stage()
                    .id("scene")
                    .role(Role::Image)
                    .aria_label(tr(words.title))
                    // Once more from the beginning.
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.intro.since = Instant::now();
                        cx.notify()
                    }))
                    .child(scene),
            )
    }
    fn footer(&self, t: f32, w: &mut Window, cx: &mut Cx) -> Div {
        let (step, alone) = (self.intro.step, self.intro.alone);
        let place = at(0., layout().footer, WIDTH, 32.);
        if step == HELLO {
            return place.invisible();
        }
        let part = if self.intro.from == HELLO && !alone {
            land(span(t, 0.2, 0.5))
        } else {
            1.
        };
        let search = &self.intro.search;
        let idle = step == PROJECTS && search.on;
        let next = match step {
            PROJECTS if !search.on && !search.done => "Scan for Projects",
            PROJECTS if alone => "Done",
            _ if self.intro.further(1).is_none() => "Open Found",
            _ => "Continue",
        };
        let other = match step {
            PROJECTS if search.on => Some("Stop"),
            PROJECTS if search.done => Some("Scan Again"),
            PROJECTS => Some("Not Now"),
            _ if step < THEME => Some("Skip to Setup"),
            _ => None,
        };
        // Developers see at the side how far they are.
        let steps = &self.intro.steps()[1..];
        let dots = steps.iter().filter(|_| !dev()).map(|n| {
            let on = theme::distance(("dot", *n), f32::from(*n == step), w);
            div()
                .h(px(6.))
                .w(px(lerp(6., 20., on)))
                .rounded_full()
                .bg(chalk(lerp(0.28, 0.9, on)))
        });
        let dots: Vec<_> = dots.collect();
        place
            .opacity(part)
            .child(
                row()
                    .absolute()
                    .inset_0()
                    .justify_center()
                    .gap(px(7.))
                    .children(dots),
            )
            .when(!alone, |d| {
                d.child(
                    row()
                        .absolute()
                        .left(px(layout().margin - 14.))
                        .top_0()
                        .child(
                            pill("back", tr("Back"), false)
                                .on_click(cx.listener(|app, _, _, cx| app.intro_back(cx))),
                        ),
                )
            })
            .child(
                row()
                    .absolute()
                    .right(px(WIDTH - layout().stage.x - STAGE.width))
                    .top_0()
                    .gap(px(10.))
                    .children(other.map(|title| {
                        pill("other", tr(title), false).on_click(cx.listener(
                            move |app, _, w, cx| match title {
                                "Stop" => {
                                    app.intro.search.stop();
                                    cx.notify()
                                }
                                "Scan Again" => app.look_for_projects(cx),
                                "Not Now" => app.intro_over(w, cx),
                                _ => app.intro_to(THEME, cx),
                            },
                        ))
                    }))
                    .child(
                        pill("next", tr(next), true)
                            .when(idle, |d| d.opacity(0.45))
                            .on_click(cx.listener(|app, _, w, cx| app.intro_next(w, cx))),
                    ),
            )
    }
}
/// The title, what it says under it, and what leads to the other one.
fn hello_words(dev: bool) -> (&'static str, &'static str, &'static str, &'static str) {
    if dev {
        (
            "Hello, dev",
            "Everything Finder does, plus your repositories, branches and worktrees.",
            "Not a developer?",
            "Go back",
        )
    } else {
        (
            "Welcome to Found",
            "It does what Finder does, plus the things you kept wishing it did.",
            "Are you a developer?",
            "Click here",
        )
    }
}
/// What leads to the other one, for the one it is in.
fn question(id: &'static str, dev: bool) -> Stateful<Div> {
    let (.., ask, answer) = hello_words(dev);
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(format!("{} {}", tr(ask), tr(answer)))
        .h(px(34.))
        .pl(px(12.))
        .pr(px(14.))
        .gap(px(9.))
        .rounded(corner(17., 7.))
        .border_1()
        .border_color(chalk(0.16))
        .text_size(px(13.))
        .hover(|s| s.bg(chalk(0.08)).border_color(chalk(0.3)))
        .active(|s| s.bg(chalk(0.13)))
        .when(!dev, |d| {
            d.child(
                div()
                    .font_family(theme::MONO)
                    .text_size(px(12.))
                    .text_color(rgb(MINT))
                    .child("</>"),
            )
        })
        .child(div().text_color(chalk(0.72)).child(tr(ask)))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(tr(answer)))
}
/// The words at the left.
fn column(title: impl IntoElement) -> Div {
    col()
        .absolute()
        .left(px(layout().margin))
        .top(px(layout().top))
        .w(px(COLUMN))
        .gap(px(if dev() { 14. } else { 12. }))
        .child(
            div()
                .map(|d| match dev() {
                    true => d
                        .text_size(px(24.))
                        .line_height(px(29.))
                        .font_weight(FontWeight::SEMIBOLD),
                    false => d
                        .text_size(px(27.))
                        .line_height(px(32.))
                        .font_weight(FontWeight::BOLD),
                })
                .child(title),
        )
}
fn stage() -> Div {
    let Point { x, y } = layout().stage;
    at(x, y, STAGE.width, STAGE.height)
}
fn pill(id: &'static str, label: String, main: bool) -> Stateful<Div> {
    let Colors {
        paper, shade, ink, ..
    } = *colors();
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .h(px(32.))
        .px(px(if main { 18. } else { 14. }))
        .flex_shrink_0()
        .justify_center()
        .rounded(corner(16., 7.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .when_else(
            main,
            |d| {
                d.bg(rgb(paper))
                    .text_color(rgb(ink))
                    .hover(|s| s.bg(rgb(0xFFFFFF)))
                    .active(|s| s.bg(rgb(shade)))
            },
            |d| {
                d.text_color(chalk(0.8))
                    .hover(|s| s.bg(chalk(0.1)))
                    .active(|s| s.bg(chalk(0.16)))
            },
        )
        .child(label)
}
#[::core::prelude::v1::test]
fn each_step_ends_and_says_something_in_spanish() {
    assert_eq!(scenes::WORDS.len(), THEME - 1);
    let spanish = include_str!("es.strings");
    for dev in [false, true] {
        let (a, b, c, d) = hello_words(dev);
        for text in [a, b, c, d] {
            assert!(spanish.contains(&format!("\"{text}\" = ")), "{text}");
        }
    }
    for name in rail::NAMES {
        assert!(spanish.contains(&format!("\"{name}\" = ")), "{name}");
    }
    for (words, length) in scenes::WORDS.iter().zip(scenes::LENGTHS) {
        assert!(words.turn < length);
        for text in [words.title, words.finder, words.found] {
            assert!(spanish.contains(&format!("\"{text}\" = ")), "{text}");
        }
    }
}
#[::core::prelude::v1::test]
fn a_click_hurries_the_welcome_and_nothing_after_it() {
    let mut intro = Intro::default();
    intro.hurry();
    assert!(intro.since.elapsed().as_secs_f32() >= OPENED);
    for step in 1..STEPS {
        let mut intro = Intro {
            step,
            ..Default::default()
        };
        intro.hurry();
        assert!(intro.since.elapsed().as_secs_f32() < 1., "{step}");
    }
}
#[::core::prelude::v1::test]
fn only_developers_get_the_steps_about_projects() {
    let walk = |dev: bool| {
        let mut intro = Intro {
            dev,
            ..Default::default()
        };
        let mut all = vec![HELLO];
        while let Some(next) = intro.further(1) {
            intro.step = next;
            all.push(next)
        }
        for back in all.iter().rev().skip(1) {
            assert_eq!(intro.further(-1), Some(*back));
            intro.step = *back
        }
        assert_eq!(intro.further(-1), None);
        all
    };
    assert_eq!(walk(true), (0..STEPS).collect::<Vec<_>>());
    let usual = walk(false);
    for step in [TREES, 6, PROJECTS] {
        assert!(!usual.contains(&step))
    }
    assert_eq!(usual.last(), Some(&ACCESS));
}
