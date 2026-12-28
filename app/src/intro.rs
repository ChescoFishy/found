//! What someone sees when they open Found for the first time: where it differs
//! from Finder, each thing shown and not only said, then the few settings worth
//! choosing right away, and the projects there are. The steps are commits down
//! the side, what Found does for projects on a branch of its own. It stands on
//! a dark ground; only the small windows in it wear the theme.
use super::*;
use std::time::Duration;
use view::{col, row, symbol};

mod art;
mod look;
mod portrait;
mod rail;
mod scenes;
mod seek;
mod setup;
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
const STAGE: Bounds<f32> = Bounds {
    origin: Point { x: 566., y: 86. },
    size: Size {
        width: 450.,
        height: 410.,
    },
};
/// Where the words begin and how wide they may run.
const MARGIN: f32 = RAIL + 42.;
const COLUMN: f32 = 280.;

const HELLO: usize = 0;
/// From here to the theme it is about projects, before it about files.
const TREES: usize = 5;
const THEME: usize = 7;
const FOLDERS: usize = 8;
const ACCESS: usize = 9;
const PROJECTS: usize = 10;
const STEPS: usize = 11;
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
    /// Whether macOS lets Found read everything, once that is known.
    access: Option<bool>,
    studio: look::Studio,
    watch: Option<Task<()>>,
    /// The projects of the last step, and the one the keys are at.
    pub search: projects::find::Search,
    cursor: usize,
    scroll: ScrollHandle,
    /// Only that step, for someone who has long been welcomed.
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
            access: None,
            studio: Default::default(),
            watch: None,
            search: Default::default(),
            cursor: 0,
            scroll: Default::default(),
            alone: false,
            #[cfg(feature = "snapshots")]
            held: None,
        }
    }
}
impl Intro {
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
            "welcome {} found {} chosen {} done {} {}",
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
    if waiting.is_none() && cx.global::<session::Windows>().waiting.is_some() {
        return;
    }
    let first = waiting.is_some();
    if first {
        cx.global_mut::<session::Windows>().waiting = waiting;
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
        cx.new(|cx| {
            let mut app = Browser::with_page(Tabs::new(home()), Some(PAGE), w, cx);
            // macOS restarts Found once it was let in. Go on from there.
            if let Some(step) = app.settings.welcome.filter(|s| first && *s > 0) {
                app.intro_to(step.min(STEPS - 1), cx)
            }
            if alone {
                app.intro_alone(cx)
            }
            app
        })
    });
    cx.spawn(async move |cx| match opened.await {
        Ok(handle) => {
            cx.update(|cx| cx.global_mut::<session::Windows>().intro = Some(handle.into()))
        }
        Err(_) if first => cx.update(closed),
        Err(_) => {}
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
    /// Straight to the projects, and at it.
    pub(crate) fn intro_alone(&mut self, cx: &mut Cx) {
        self.intro.alone = true;
        self.intro_to(PROJECTS, cx);
        self.look_for_projects(cx)
    }
    fn intro_next(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.intro.step + 1 < STEPS {
            return self.intro_to(self.intro.step + 1, cx);
        }
        let search = &self.intro.search;
        if self.intro.closing.is_some() || search.on {
            return;
        }
        if !search.done {
            return self.look_for_projects(cx);
        }
        self.intro_over(w, cx)
    }
    /// What was found and chosen is kept, and the window goes.
    fn intro_over(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.intro.closing.is_some() {
            return;
        }
        projects::find::keep(std::mem::take(&mut self.intro.search), cx);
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
        self.intro_to(self.intro.step.saturating_sub(1), cx)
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
        let (step, t) = (i.step, i.time());
        let closing = i.closing.map(|since| since.elapsed().as_secs_f32());
        if t < i.length() || i.since_moved() < 1. || closing.is_some() || i.studio.moving() {
            w.request_animation_frame()
        }
        let emblem = self.emblem(t, closing);
        // The words leave before the folder closes.
        let there = 1. - land(span(closing.unwrap_or(0.), 0., 0.25));
        let content = match step {
            HELLO => self.hello(t, cx).into_any_element(),
            THEME => self.theme_step(t, w, cx).into_any_element(),
            FOLDERS => self.folders_step(t, cx).into_any_element(),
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
        let alone = i.alone;
        // It comes in from the side as the folder gets there.
        let part = glide(span(i.since_moved(), 0., 0.6));
        let rail = match (i.from == HELLO, step == HELLO) {
            _ if alone => 0.,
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
            .bg(rgb(SLATE))
            .text_color(rgb(PAPER))
            .font_family(".SystemUIFont")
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
                    .child(self.footer(t, cx)),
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
            center: ROOT,
            scale: 0.066 * (1. + 0.1 * ducks),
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
    fn hello(&self, t: f32, cx: &mut Cx) -> Div {
        let rise = |from: f32| land(span(t, from, from + 0.6));
        let line = |y: f32, from: f32| {
            let part = rise(from);
            at(0., y + 12. * (1. - part), WIDTH, 40.)
                .flex()
                .justify_center()
                .opacity(part)
                .when(part <= 0., |d| d.invisible())
        };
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
            .child(
                line(352., 3.1)
                    .text_size(px(32.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Welcome to Found")),
            )
            .child(
                line(400., 3.25)
                    .text_size(px(15.))
                    .text_color(chalk(0.72))
                    .child(tr(
                        "Everything Finder does, for people whose folders are Git repositories.",
                    )),
            )
            .child(
                line(460., 3.45).child(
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
        let scene = self.scene(step, t, cx);
        div()
            .size_full()
            .child(column(tr(words.title)).child(diff))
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
    fn footer(&self, t: f32, cx: &mut Cx) -> Div {
        let (step, alone) = (self.intro.step, self.intro.alone);
        let place = at(0., HEIGHT - 60., WIDTH, 32.);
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
            PROJECTS => "Open Found",
            _ => "Continue",
        };
        let other = match step {
            PROJECTS if search.on => Some("Stop"),
            PROJECTS if search.done => Some("Scan Again"),
            PROJECTS => Some("Not Now"),
            _ if step < THEME => Some("Skip to Setup"),
            _ => None,
        };
        place
            .opacity(part)
            .when(!alone, |d| {
                d.child(
                    row().absolute().left(px(MARGIN - 14.)).top_0().child(
                        pill("back", tr("Back"), false)
                            .on_click(cx.listener(|app, _, _, cx| app.intro_back(cx))),
                    ),
                )
            })
            .child(
                row()
                    .absolute()
                    .right(px(WIDTH - STAGE.right()))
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
/// The words at the left.
fn column(title: impl IntoElement) -> Div {
    col()
        .absolute()
        .left(px(MARGIN))
        .top(px(STAGE.origin.y + 14.))
        .w(px(COLUMN))
        .gap(px(14.))
        .child(
            div()
                .text_size(px(24.))
                .line_height(px(29.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
}
fn stage() -> Div {
    at(
        STAGE.origin.x,
        STAGE.origin.y,
        STAGE.size.width,
        STAGE.size.height,
    )
}
fn pill(id: &'static str, label: String, main: bool) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .h(px(32.))
        .px(px(if main { 18. } else { 14. }))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(7.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .when_else(
            main,
            |d| {
                d.bg(rgb(PAPER))
                    .text_color(rgb(DEEP))
                    .hover(|s| s.bg(rgb(0xFFFFFF)))
                    .active(|s| s.bg(rgb(SHADE)))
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
