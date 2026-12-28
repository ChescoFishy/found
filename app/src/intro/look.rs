//! How Found looks: like Finder, like itself, or like whatever someone makes of
//! it. Choosing the last one is worth a show: the folder throws paint at the
//! window, and what is left of it are the colors to go on with.
use super::*;
use theme::{COLORS, Look, SWATCHES, Touches};

/// A theme and what was changed about it.
type Dress = (usize, Touches);
/// Where that theme is in the list.
const FINDER: usize = 12;
#[derive(Clone, Copy, PartialEq, Debug)]
enum Choice {
    Finder,
    Found,
    Custom,
}
const CHOICES: [(Choice, &str); 3] = [
    (Choice::Finder, "Everything where you expect it."),
    (Choice::Found, "Quiet, so the files stand out."),
    (Choice::Custom, "Do whatever you like with it."),
];
fn choice_of(dress: Dress) -> Choice {
    match dress {
        (0, touches) if touches == Touches::default() => Choice::Found,
        (FINDER, touches) if touches == Touches::default() => Choice::Finder,
        _ => Choice::Custom,
    }
}

/// Paint on its way to the window, or running down it.
struct Throw {
    start: Instant,
    color: Rgba,
    /// Where it hits, in parts of the window.
    hit: Point<f32>,
    /// What the window looks like until the paint covers it.
    until: Dress,
}
const FLIGHT: f32 = 0.38;
/// After a hit: when the window is covered, and when it is out again.
const COVERED: f32 = 0.24;
const CLEAR: f32 = 0.6;
const DONE: f32 = FLIGHT + 1.1;
/// The show: what each throw turns the window into. The last one gives back
/// what was there before.
const SHOW: [(&str, u32, Point<f32>); 4] = [
    ("Overprint", 0xFF4189, Point { x: 0.62, y: 0.4 }),
    ("Greenbar", 0xFFD52E, Point { x: 0.3, y: 0.62 }),
    ("Twilight", 0x8B5CF6, Point { x: 0.76, y: 0.7 }),
    ("Cyanotype", 0x1F9BFF, Point { x: 0.42, y: 0.34 }),
];
const FIRST: f32 = 0.5;
const EVERY: f32 = 0.76;
const LAST: Point<f32> = Point { x: 0.55, y: 0.5 };
/// When the last throw hits and the colors run out of the window.
const RUNS: f32 = FIRST + EVERY * SHOW.len() as f32 + FLIGHT;

#[derive(Default)]
pub struct Studio {
    /// Custom was chosen, even if nothing was changed yet.
    custom: bool,
    /// What Custom was the last time, to find it again.
    own: Option<Dress>,
    throws: Vec<Throw>,
    /// When the show began, and whether it was one.
    since: Option<Instant>,
    chance: u32,
    /// The group of themes on show, until then the one of the theme worn.
    group: Option<theme::Group>,
}
/// Seconds since a moment, less than zero before it.
fn since(moment: Instant) -> f32 {
    let now = Instant::now();
    if now >= moment {
        (now - moment).as_secs_f32()
    } else {
        -(moment - now).as_secs_f32()
    }
}
impl Studio {
    fn choice(&self, dress: Dress) -> Choice {
        if self.custom {
            Choice::Custom
        } else {
            choice_of(dress)
        }
    }
    pub fn moving(&self) -> bool {
        self.throws.iter().any(|t| since(t.start) < DONE)
            || self.since.is_some_and(|s| since(s) < RUNS + 1.4)
    }
    /// Seconds into the show; long over without one.
    fn show(&self) -> f32 {
        self.since.map_or(f32::MAX, since)
    }
    /// What the window wears right now, `live` being what was chosen.
    fn dress(&self, live: Dress) -> Dress {
        self.throws
            .iter()
            .find(|t| since(t.start) < FLIGHT + COVERED)
            .map_or(live, |t| t.until)
    }
    /// How far the file is down in the folder, about to throw.
    pub fn ducks(&self) -> f32 {
        let one = |t: &Throw| bump(span(since(t.start), -0.2, 0.08));
        self.throws.iter().map(one).fold(0., f32::max)
    }
    fn throw(&mut self, delay: f32, color: Rgba, hit: Point<f32>, until: Dress) {
        self.throws.retain(|t| since(t.start) < DONE);
        self.throws.push(Throw {
            start: Instant::now() + Duration::from_secs_f32(delay),
            color,
            hit,
            until,
        })
    }
    /// Different every time, and no more than that.
    fn chance(&mut self) -> f32 {
        if self.chance == 0 {
            self.chance = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |t| t.subsec_nanos())
                | 1;
        }
        self.chance ^= self.chance << 13;
        self.chance ^= self.chance >> 17;
        self.chance ^= self.chance << 5;
        self.chance as f32 / u32::MAX as f32
    }
    fn pick(&mut self, count: usize) -> usize {
        ((self.chance() * count as f32) as usize).min(count - 1)
    }
}

impl Browser {
    fn dress_now(&self) -> Dress {
        (self.settings.worn(), self.settings.touches)
    }
    /// Change the look, with a throw of paint in that color if things may move.
    fn try_on(&mut self, color: Option<Rgba>, dress: Dress, cx: &mut Cx) {
        let before = self.dress_now();
        if let Some(color) = color.filter(|_| theme::moves() && before != dress) {
            let studio = &mut self.intro.studio;
            let hit = point(
                lerp(0.25, 0.8, studio.chance()),
                lerp(0.3, 0.75, studio.chance()),
            );
            studio.throw(0.12, color, hit, before);
        }
        self.wear(dress, cx);
    }
    fn wear(&mut self, (id, touches): Dress, cx: &mut Cx) {
        let dark = theme::look().dark;
        self.set(cx, |s| {
            s.set_theme(id, dark);
            s.touches = touches
        })
    }
    fn choose(&mut self, choice: Choice, cx: &mut Cx) {
        let before = self.dress_now();
        let was = self.intro.studio.choice(before);
        if was == choice {
            return;
        }
        let studio = &mut self.intro.studio;
        if was == Choice::Custom {
            studio.own = Some(before);
        }
        studio.throws.clear();
        studio.custom = choice == Choice::Custom;
        let dress = match choice {
            Choice::Finder => (FINDER, Touches::default()),
            Choice::Found => (0, Touches::default()),
            Choice::Custom => studio.own.unwrap_or(before),
        };
        if choice != Choice::Custom || !theme::moves() {
            studio.since = None
        } else if studio.since.is_none() && studio.own.is_none() {
            let mut until = before;
            for (i, (name, color, hit)) in SHOW.into_iter().enumerate() {
                studio.throw(FIRST + EVERY * i as f32, rgb(color), hit, until);
                until = (theme::index(name).unwrap_or(0), Touches::default());
            }
            studio.throw(RUNS - FLIGHT, rgb(colors().bright), LAST, until);
            studio.since = Some(Instant::now());
        } else {
            studio.throw(0.12, rgb(colors().bright), LAST, before);
        }
        self.wear(dress, cx);
    }
    /// With the arrow keys up and down.
    pub(super) fn choose_next(&mut self, by: isize, cx: &mut Cx) {
        let now = self.intro.studio.choice(self.dress_now());
        let at = CHOICES.iter().position(|c| c.0 == now).unwrap_or(0) as isize;
        let next = (at + by).clamp(0, CHOICES.len() as isize - 1);
        self.choose(CHOICES[next as usize].0, cx)
    }
    fn surprise(&mut self, cx: &mut Cx) {
        let (now, _) = self.dress_now();
        let studio = &mut self.intro.studio;
        studio.group = None;
        let count = theme::all().count();
        let id = (now + 1 + studio.pick(count - 1)) % count;
        let mut touches = Touches::default();
        for (_, field) in COLORS {
            let color = SWATCHES[studio.pick(SWATCHES.len())];
            *field(&mut touches) = (studio.chance() < 0.7).then_some(color);
        }
        let color = touches.accent.or(touches.selection).unwrap_or(colors().bright);
        self.try_on(Some(rgb(color)), (id, touches), cx)
    }

    pub(super) fn theme_step(&mut self, t: f32, w: &mut Window, cx: &mut Cx) -> Div {
        let live = self.dress_now();
        let studio = &self.intro.studio;
        let choice = studio.choice(live);
        let custom = choice == Choice::Custom;
        let show = studio.show();
        let worn = studio.dress(live);
        // The window makes room for the colors once they run out of it.
        let small = theme::distance("studio", f32::from(custom && show >= RUNS), w);
        let come = land(span(t, 0.1, 0.5));
        let mut place = Bounds::new(
            point(0., lerp(18., 0., small) + 16. * (1. - come)),
            size(STAGE.width, lerp(330., 190., small)),
        );
        for t in &studio.throws {
            // It gives way to what hits it.
            let x = span(since(t.start), FLIGHT, FLIGHT + 0.35);
            let push = 9. * (1. - x) * (1. - x) * bump((x * 2.5).min(1.));
            place.origin.x += push;
            place.origin.y += push * 0.5;
        }
        let paint: Vec<_> = studio
            .throws
            .iter()
            .map(|t| Splash {
                t: since(t.start),
                color: t.color,
                hit: t.hit,
            })
            .collect();
        let folder = self.sample_folder(20., cx);
        let dark = theme::look().dark;
        let worn = theme::get(worn.0, dark, worn.1);
        let controls = custom.then(|| self.controls(show, small, cx));
        let title = if custom {
            wild(&tr("Make it yours"), show)
        } else {
            div().child(tr("Pick a look")).into_any_element()
        };
        let explain = if custom {
            "Mix any theme with any colors. Go wild: Found and Finder-like stay one click away."
        } else {
            "Each one has a light and a dark side and follows your Mac."
        };
        let choices = CHOICES
            .into_iter()
            .enumerate()
            .map(|(i, (each, about))| self.choice(i, each, about, each == choice, t, cx));
        let choices: Vec<_> = choices.collect();
        let stage = stage()
            .child(portrait(&worn, place, folder.as_ref()).opacity(come))
            .children(controls);
        div()
            .size_full()
            .child(
                column(title)
                    .child(div().h(px(60.)).child(theme::arrive(
                        words(tr(explain)),
                        ("explain", usize::from(custom)),
                        point(0., 4.),
                        200,
                    )))
                    .child(
                        col()
                            .id("looks")
                            .role(Role::RadioGroup)
                            .aria_label(tr("Themes"))
                            .mx(px(-12.))
                            .gap(px(6.))
                            .children(choices),
                    ),
            )
            .child(stage)
            .when(!paint.is_empty() || show < RUNS + 1.2, |d| {
                let place = Bounds::new(layout().stage + place.origin, place.size);
                d.child(
                    canvas(
                        |_, _, _| {},
                        move |room, _, w, _| {
                            for splash in &paint {
                                splash.paint(room.origin, place, w)
                            }
                            run_out(show - RUNS, room.origin, place, w)
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
    fn choice(
        &self,
        i: usize,
        choice: Choice,
        about: &'static str,
        on: bool,
        t: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let dark = theme::look().dark;
        let own = |id| theme::get(id, dark, Touches::default());
        let (name, picture) = match choice {
            Choice::Finder => ("Finder-like".into(), chip(&own(FINDER))),
            Choice::Found => ("Found".into(), chip(&own(0))),
            Choice::Custom => (
                tr("Custom…").trim_end_matches('…').to_owned(),
                div().relative().w(px(CHIP.0)).h(px(CHIP.1)).child(
                    canvas(|_, _, _| {}, |room, _, w, _| palette(room, w))
                        .absolute()
                        .size_full(),
                ),
            ),
        };
        let since = 0.1 + 0.07 * i as f32;
        let part = land(span(t, since, since + 0.4));
        row()
            .id(("choice", i))
            .role(Role::RadioButton)
            .aria_label(name.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .relative()
            .top(px(12. * (1. - part)))
            .opacity(part)
            .h(px(60.))
            .px(px(12.))
            .gap(px(12.))
            .rounded(corner(12., 8.))
            .border_1()
            .border_color(match on {
                true if dev() => rgb(EDGE),
                true => chalk(0.3),
                false => rgba(0),
            })
            .when_else(
                on,
                |d| d.bg(if dev() { rgb(DEEP) } else { chalk(0.12) }),
                |d| d.hover(|s| s.bg(chalk(0.07))),
            )
            .child(picture)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(chalk(0.72))
                            .child(tr(about)),
                    ),
            )
            .when(on, |d| {
                let mark = if dev() { "checkmark" } else { "checkmark.circle.fill" };
                d.child(symbol(mark, 14., rgb(colors().bright)))
            })
            .on_click(cx.listener(move |app, _, _, cx| app.choose(choice, cx)))
    }
    /// Under the window: every theme, and the colors to go with it.
    fn controls(&mut self, show: f32, small: f32, cx: &mut Cx) -> Div {
        let (now, touches) = self.dress_now();
        let dark = theme::look().dark;
        let arrives = |after: f32| {
            let part = span(show, RUNS + after, RUNS + after + 0.3).min(small);
            (land(part), 10. * (1. - land(part)))
        };
        let mark = |on: bool| if on { rgb(colors().paper) } else { rgba(0) };
        let place = |i: usize, extra: f32| {
            at(
                (i % 7) as f32 * CHIP_STEP,
                (i / 7) as f32 * 46. + extra,
                CHIP.0 + 6.,
                CHIP.1 + 6.,
            )
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(9.))
            .border_2()
        };
        let groups: Vec<_> = theme::groups().collect();
        let of_worn = |(_, all): &&(_, Vec<(usize, _)>)| all.iter().any(|t| t.0 == now);
        let open = self
            .intro
            .studio
            .group
            .or(groups.iter().find(of_worn).map(|g| g.0));
        let (part, down) = arrives(0.2);
        let names = groups.iter().map(|&(group, _)| {
            let on = Some(group) == open;
            row()
                .id(group.title())
                .role(Role::Tab)
                .aria_label(tr(group.title()))
                .aria_selected(on)
                .h(px(22.))
                .px(px(9.))
                .rounded(corner(11., 6.))
                .text_color(chalk(if on { 0.94 } else { 0.66 }))
                .when_else(
                    on,
                    |d| d.bg(chalk(0.14)),
                    |d| d.hover(|s| s.bg(chalk(0.07))),
                )
                .child(tr(group.title()))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.intro.studio.group = Some(group);
                    cx.notify()
                }))
        });
        let names = row().gap(px(4.)).children(names.collect::<Vec<_>>());
        let head = at(-4., 203. + down, STAGE.width + 4., 22.)
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(12.))
            .opacity(part)
            .child(names.id("groups").role(Role::TabList))
            .child(
                row()
                    .id("surprise")
                    .role(Role::Button)
                    .aria_label(tr("Surprise me"))
                    .h(px(22.))
                    .px(px(10.))
                    .gap(px(6.))
                    .rounded(corner(11., 6.))
                    .bg(chalk(0.14))
                    .hover(|s| s.bg(chalk(0.22)))
                    .child(symbol("dice.fill", 12., chalk(0.94)))
                    .child(tr("Surprise me"))
                    .on_click(cx.listener(|app, _, _, cx| app.surprise(cx))),
            );
        let shown = groups.into_iter().filter(|g| Some(g.0) == open);
        let themes: Vec<_> = shown
            .flat_map(|g| g.1)
            .enumerate()
            .map(|(i, (id, theme))| {
                let t = theme::get(id, dark, touches);
                let (part, down) = arrives(0.25 + 0.03 * i as f32);
                let accent = t.accent;
                place(i, down)
                    .id(("look", id))
                    .role(Role::RadioButton)
                    .aria_label(theme.name)
                    .aria_toggled(if id == now {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .tooltip(view::tip(theme.name))
                    .opacity(part)
                    .border_color(mark(id == now))
                    .when(id != now, |d| d.hover(|s| s.border_color(chalk(0.35))))
                    .child(chip(&t))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.try_on(Some(accent), (id, app.settings.touches), cx)
                    }))
            })
            .collect();
        let lines = COLORS
            .into_iter()
            .enumerate()
            .map(|(line, (title, field))| {
                let mut copy = touches;
                let chosen = *field(&mut copy);
                let y = swatch_at(0, line).y;
                // The first line is what runs out of the window, the others drip
                // from it.
                let after = 0.42 + 0.14 * line as f32;
                let (part, _) = arrives(after);
                let from = if line == 0 { 0. } else { SWATCH_LINE };
                let dot = |i: usize| {
                    let x = swatch_at(i, line).x;
                    at(x - 11., y - 11. - from * (1. - part), 22., 22.)
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_2()
                        .opacity(if part > 0. { 1. } else { 0. })
                };
                let label = at(0., y - 11., SWATCHES_LEFT - 34., 18.)
                    .text_size(px(13.))
                    .text_color(chalk(0.86))
                    .opacity(part)
                    .truncate()
                    .child(tr(title));
                let own = dot(0)
                    .id((title, 0usize))
                    .role(Role::RadioButton)
                    .aria_label(tr("The theme’s own"))
                    .aria_toggled(if chosen.is_none() {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .tooltip(view::tip(tr("The theme’s own")))
                    .opacity(part)
                    .border_color(mark(chosen.is_none()))
                    .hover(|s| s.bg(chalk(0.1)))
                    .child(symbol("circle.slash", 12., chalk(0.8)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let (id, mut touches) = app.dress_now();
                        *field(&mut touches) = None;
                        let own = theme::get(id, theme::look().dark, touches).accent;
                        app.try_on(Some(own), (id, touches), cx)
                    }));
                let dots = SWATCHES.into_iter().enumerate().map(|(i, color)| {
                    let on = chosen == Some(color);
                    let name = format!("#{color:06X}");
                    dot(i + 1)
                        .id((title, i + 1))
                        .role(Role::RadioButton)
                        .aria_label(name.clone())
                        .aria_toggled(if on { Toggled::True } else { Toggled::False })
                        .tooltip(view::tip(name))
                        .border_color(mark(on))
                        .when(!on, |d| d.hover(|s| s.border_color(chalk(0.35))))
                        .child(div().size(px(14.)).rounded_full().bg(rgb(color)))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let (id, mut touches) = app.dress_now();
                            *field(&mut touches) = Some(color);
                            app.try_on(Some(rgb(color)), (id, touches), cx)
                        }))
                });
                let dots: Vec<_> = dots.collect();
                div().child(label).child(own).children(dots)
            });
        let lines: Vec<_> = lines.collect();
        div()
            .absolute()
            .inset_0()
            .when(small < 0.5, |d| d.invisible())
            .child(head)
            // Two rows of them; should a group ever have more, they scroll.
            .child(
                at(0., 231., STAGE.width + 6., 88.)
                    .id("looks-shown")
                    .overflow_y_scroll()
                    .children(themes),
            )
            // Later lines first, so that they come from behind.
            .children(lines.into_iter().rev())
    }
}
const CHIP: (f32, f32) = (52., 34.);
const CHIP_STEP: f32 = 65.;
const SWATCHES_LEFT: f32 = 178.;
const SWATCH_LINE: f32 = 27.;
/// The middle of a color on the stage. The first one is the theme's own.
fn swatch_at(i: usize, line: usize) -> Point<f32> {
    point(
        SWATCHES_LEFT + 31. * i as f32,
        338. + SWATCH_LINE * line as f32,
    )
}

/// Letters that try everything on before they settle.
fn wild(text: &str, show: f32) -> AnyElement {
    let count = text.chars().count();
    let settles = |i: usize| RUNS - 0.1 + 0.035 * i as f32;
    if show > settles(count) + 0.3 {
        return div().child(text.to_owned()).into_any_element();
    }
    let faces: Vec<_> = theme::all().map(|t| t.family).collect();
    let letters = text.chars().enumerate().map(|(i, letter)| {
        // Each hit goes through the word as a wave.
        let beat = (show - FIRST - FLIGHT - 0.03 * i as f32) / EVERY;
        let done = show >= settles(i);
        let turn = beat.floor().max(0.) as usize;
        let hop = if beat > 0. {
            bump((beat.fract() * 1.8).min(1.))
        } else {
            0.
        };
        let calm = beat < 0. || done;
        div()
            .relative()
            .top(px(-9. * hop))
            .when(letter == ' ', |d| d.w(px(8.)))
            .when(!calm, |d| {
                let color = SHOW[turn % SHOW.len()].1;
                d.font_family(faces[(i * 5 + turn * 3) % faces.len()])
                    .text_color(over(chalk(0.25), rgb(color)))
            })
            .child(letter.to_string())
    });
    row().h(px(32.)).children(letters).into_any_element()
}
use theme::over;

fn solid(color: Rgba) -> Rgba {
    Rgba { a: 1., ..color }
}
/// A window in very small, in the colors of a look.
fn chip(t: &Look) -> Div {
    let bar = |wide: f32, color: Rgba| div().h(px(3.)).w(px(wide)).rounded_full().bg(color);
    let ground = solid(t.window);
    row()
        .w(px(CHIP.0))
        .h(px(CHIP.1))
        .flex_shrink_0()
        .items_start()
        .rounded(px(6.))
        .overflow_hidden()
        .bg(over(t.list, ground))
        .child(
            col()
                .w(px(17.))
                .h_full()
                .rounded_l(px(6.))
                .bg(over(t.sidebar, ground))
                .pt(px(8.))
                .px(px(4.))
                .gap(px(4.))
                .child(bar(9., t.side_icon))
                .child(bar(7., t.side_icon))
                .child(bar(8., t.side_icon)),
        )
        .child(
            col()
                .flex_1()
                .h_full()
                .pt(px(8.))
                .px(px(4.))
                .gap(px(4.))
                .child(bar(20., t.ink))
                .child(
                    div()
                        .h(px(6.))
                        .mx(px(-1.))
                        .my(px(-1.5))
                        .rounded(px(2.))
                        .bg(t.selection),
                )
                .child(bar(16., t.ink)),
        )
}
/// The picture of Custom: a few drops that ran into each other.
fn palette(room: Bounds<Pixels>, w: &mut Window) {
    let drops = [
        (14., 12., 9., 0xFF4189),
        (36., 11., 10., 0x1F9BFF),
        (22., 25., 8., 0xFFD52E),
        (39., 26., 6., 0x8B5CF6),
        (26., 15., 6., colors().bright),
    ];
    for (x, y, r, color) in drops {
        drop_at(room.origin + point(px(x), px(y)), r, rgb(color), w)
    }
}

/// Uneven like a splash, around 1.
fn wobble(angle: f32, seed: f32) -> f32 {
    1. + 0.12 * (5. * angle + seed).sin()
        + 0.07 * (9. * angle + seed * 2.3).sin()
        + 0.04 * (14. * angle - seed).sin()
}
/// The least a wobble leaves.
const THIN: f32 = 0.77;
/// How far it is from a point in a window to its edge, round corners included.
fn to_edge(from: Point<f32>, room: Size<f32>, corner: f32, angle: f32) -> f32 {
    let (dy, dx) = angle.sin_cos();
    let reach = |at: f32, by: f32, end: f32| {
        if by > 1e-5 {
            (end - at) / by
        } else if by < -1e-5 {
            -at / by
        } else {
            f32::MAX
        }
    };
    let far = reach(from.x, dx, room.width).min(reach(from.y, dy, room.height));
    let end = point(from.x + dx * far, from.y + dy * far);
    let middle = point(
        end.x.clamp(corner, room.width - corner),
        end.y.clamp(corner, room.height - corner),
    );
    if end.x == middle.x || end.y == middle.y {
        return far;
    }
    let off = point(from.x - middle.x, from.y - middle.y);
    let along = off.x * dx + off.y * dy;
    let rest = along * along - (off.x * off.x + off.y * off.y - corner * corner);
    (-along + rest.max(0.).sqrt()).min(far)
}
/// The directions to trace a splash in: all around, and closer together where
/// the window is round.
fn angles(from: Point<f32>, room: Size<f32>, corner: f32) -> Vec<f32> {
    use std::f32::consts::TAU;
    let mut all: Vec<_> = (0..160).map(|i| i as f32 / 160. * TAU).collect();
    for x in [corner, room.width - corner] {
        for y in [corner, room.height - corner] {
            let out = |at: f32| if at == corner { -corner } else { corner };
            all.extend((0..=12).map(|i| {
                let (sin, cos) = (i as f32 / 12. * TAU / 4.).sin_cos();
                let at = point(x + out(x) * cos, y + out(y) * sin);
                (at.y - from.y).atan2(at.x - from.x).rem_euclid(TAU)
            }))
        }
    }
    all.sort_by(f32::total_cmp);
    all
}
/// A shape around a point, with or without a hole in it.
fn blob(
    middle: Point<Pixels>,
    outer: impl Fn(f32) -> f32,
    inner: Option<&dyn Fn(f32) -> f32>,
    angles: &[f32],
    color: Rgba,
    w: &mut Window,
) {
    let mut p = PathBuilder::fill();
    let mut trace = |far: &dyn Fn(f32) -> f32| {
        for (i, &angle) in angles.iter().enumerate() {
            let (sin, cos) = angle.sin_cos();
            let r = far(angle);
            let at = middle + point(px(cos * r), px(sin * r));
            if i == 0 { p.move_to(at) } else { p.line_to(at) }
        }
        p.close();
    };
    trace(&outer);
    if let Some(inner) = inner {
        trace(inner)
    }
    if let Ok(path) = p.build() {
        w.paint_path(path, color)
    }
}
fn drop_at(at: Point<Pixels>, r: f32, color: Rgba, w: &mut Window) {
    let r = px(r.max(0.));
    let room = Bounds::new(at - point(r, r), size(r * 2., r * 2.));
    w.paint_quad(fill(room, color).corner_radii(r))
}
/// The mouth of the small folder the steps come out of.
fn mouth() -> Point<f32> {
    let l = layout();
    point(l.root.x, l.root.y - 190. * l.small)
}
const CORNER: f32 = 12.;

/// One throw as it is at one moment.
struct Splash {
    t: f32,
    color: Rgba,
    hit: Point<f32>,
}
impl Splash {
    fn paint(&self, zero: Point<Pixels>, window: Bounds<f32>, w: &mut Window) {
        let on = |p: Point<f32>| zero + point(px(p.x), px(p.y));
        let inside = point(
            window.size.width * self.hit.x,
            window.size.height * self.hit.y,
        );
        let hit = window.origin + inside;
        if self.t <= 0. {
            return;
        }
        if self.t < FLIGHT {
            // The drops behind it follow the same way.
            for i in (0..7).rev() {
                let part = span(self.t - 0.022 * i as f32, 0., FLIGHT - 0.022 * i as f32);
                if part <= 0. {
                    continue;
                }
                let at = point(
                    lerp(mouth().x, hit.x, part),
                    lerp(mouth().y, hit.y, part * part) - 70. * bump(part),
                );
                let r = lerp(6., 15., part) * (1. - 0.13 * i as f32);
                drop_at(on(at), r, self.color, w)
            }
            return;
        }
        let t = self.t - FLIGHT;
        let seed = self.hit.x * 40.;
        let room = window.size;
        let across = |x: f32, y: f32| (x - inside.x).hypot(y - inside.y);
        let far = across(0., 0.)
            .max(across(room.width, 0.))
            .max(across(0., room.height))
            .max(across(room.width, room.height))
            / THIN;
        let edge = |angle: f32| to_edge(inside, room, CORNER, angle);
        let out = lerp(16., far, glide(span(t, -0.1, COVERED)));
        let outer = |angle: f32| (out * wobble(angle, seed)).min(edge(angle));
        let gone = far * glide(span(t, COVERED - 0.06, CLEAR));
        let inner = |angle: f32| (gone * wobble(angle, seed + 2.)).min(edge(angle));
        if t < CLEAR {
            let hole = (gone > 1.).then_some(&inner as &dyn Fn(f32) -> f32);
            let angles = angles(inside, room, CORNER);
            blob(on(hit), outer, hole, &angles, self.color, w);
        }
        // What does not stay on the window.
        for i in 0..14 {
            let angle = i as f32 * 2.4 + seed;
            let far = lerp(70., 210., (i as f32 * 0.37).fract());
            let x = span(t, 0., lerp(0.45, 0.7, (i as f32 * 0.61).fract()));
            let (sin, cos) = angle.sin_cos();
            let at = hit + point(cos * far * land(x), sin * far * 0.8 * land(x) + 46. * x * x);
            let r = lerp(3., 8., (i as f32 * 0.53).fract()) * (1. - x * x);
            if x < 1. {
                drop_at(on(at), r, self.color, w)
            }
        }
    }
}
/// The colors of the swatches, on their way from the window to their places.
fn run_out(t: f32, zero: Point<Pixels>, window: Bounds<f32>, w: &mut Window) {
    let from = window.origin + point(window.size.width * LAST.x, window.size.height * LAST.y);
    for (i, color) in SWATCHES.into_iter().enumerate() {
        let start = 0.03 * i as f32;
        let x = span(t, start, start + 0.45);
        if x <= 0. || t > 0.75 {
            continue;
        }
        let to = layout().stage + swatch_at(i + 1, 0);
        let at = point(
            lerp(from.x, to.x, land(x)),
            lerp(from.y, to.y, x * x) - 60. * bump(x),
        );
        let r = lerp(13., 7., x) + 2.5 * bump(span(t, start + 0.45, start + 0.65));
        drop_at(zero + point(px(at.x), px(at.y)), r, rgb(color), w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn only_untouched_themes_count_as_found_or_finder() {
        let plain = Touches::default();
        let red = Touches {
            accent: Some(0xff0000),
            ..plain
        };
        assert_eq!(choice_of((0, plain)), Choice::Found);
        assert_eq!(choice_of((0, red)), Choice::Custom);
        assert_eq!(choice_of((3, plain)), Choice::Custom);
        assert_eq!(theme::index("Finder-like"), Some(FINDER));
        assert_eq!(choice_of((FINDER, plain)), Choice::Finder);
        assert_eq!(choice_of((FINDER, red)), Choice::Custom);
        let studio = Studio {
            custom: true,
            ..Default::default()
        };
        assert_eq!(studio.choice((0, plain)), Choice::Custom);
    }
    #[::core::prelude::v1::test]
    fn paint_reaches_the_edge_and_not_further() {
        let room = size(450., 330.);
        for from in SHOW.map(|s| s.2).into_iter().chain([LAST]) {
            let from = point(from.x * room.width, from.y * room.height);
            for i in 0..720 {
                let angle = (i as f32 / 2.).to_radians();
                let far = to_edge(from, room, CORNER, angle);
                let (x, y) = (from.x + far * angle.cos(), from.y + far * angle.sin());
                assert!((-0.1..=450.1).contains(&x) && (-0.1..=330.1).contains(&y));
                // In a corner it stops at the round, a point or so off at most.
                let (a, b) = (x.clamp(12., 438.), y.clamp(12., 318.));
                assert!((x - a).hypot(y - b) < 12.1);
                assert!((x - a).hypot(y - b) > 11.9);
                assert!(wobble(angle, from.x) >= THIN);
            }
        }
    }
    #[::core::prelude::v1::test]
    fn the_show_knows_its_themes_and_ends_with_what_was_chosen() {
        for (name, ..) in SHOW {
            assert!(theme::index(name).is_some(), "{name}");
        }
        let live = (0, Touches::default());
        let mut studio = Studio::default();
        studio.throw(0.5, rgb(0xFF8F5C), LAST, (4, live.1));
        assert_eq!(studio.dress(live).0, 4);
        studio.throws[0].start = Instant::now()
            .checked_sub(Duration::from_secs_f32(FLIGHT + COVERED + 0.01))
            .unwrap();
        assert_eq!(studio.dress(live).0, 0);
        assert!(!Studio::default().moving());
    }
}
