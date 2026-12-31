//! Found in the menu bar of macOS: an icon, and below it a panel with the
//! folders and projects someone put there and with the Shelf. The panel is a
//! window without any files of its own, like those of the settings, so all that
//! a window can do with icons, drags, questions and undo is there too. It works
//! while no other window is open.
use super::*;
use platform::status_item::{self as native, Event};
use std::time::Duration;

mod keys;
mod pins;
mod reading;
mod shelf;
mod tree;
mod ui;
pub use pins::MenuBar;

/// What the page is called that this window shows.
pub const PAGE: &str = "Menu Bar";
pub const WIDTH: f32 = 348.;
const LOWEST: f32 = 220.;
const HIGHEST: f32 = 560.;
/// A drag that rests on the icon this long opens the panel to be dropped there.
const REST: Duration = Duration::from_millis(450);
/// Clicking the icon of an open panel closes it, first by taking the keyboard
/// away from it. The click itself comes a moment later and must not open it.
const SAME_CLICK: Duration = Duration::from_millis(300);

/// The icons there can be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Icon {
    Found,
    Folder(PathBuf),
}
impl Icon {
    fn key(&self) -> String {
        match self {
            Icon::Found => "Found".into(),
            Icon::Folder(path) => path.to_string_lossy().into_owned(),
        }
    }
}
/// The part of the panel that is in front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    Folders,
    Shelf,
}
/// What the window of the panel knows.
#[derive(Default)]
pub struct State {
    pub(super) tree: tree::Tree,
    part: Part,
    scroll: UniformListScrollHandle,
    shelf_scroll: UniformListScrollHandle,
    /// The one of the shelf that the keyboard is on.
    shelf_cursor: Option<usize>,
    /// The letters typed so far, and when the last one came.
    typed: Option<(String, Instant)>,
    height: f32,
    /// A question is over it, or was when it was last measured.
    asked: bool,
    highest: f32,
    /// It had the keyboard, which it can lose now.
    pub was_front: bool,
    // See `reading`.
    reading: HashMap<PathBuf, (u64, archive::Leash)>,
    waiting: Vec<PathBuf>,
    watched: Vec<PathBuf>,
    watch: Option<platform::Cancellation>,
    round: u64,
    serial: u64,
}
/// The icons and the panel, for the whole app.
#[derive(Default)]
struct Bar {
    icons: Vec<Icon>,
    /// The window, and the icon it is below. It is kept without being on show
    /// for as long as something it was asked to do goes on.
    window: Option<(WindowHandle<Browser>, Icon)>,
    on_show: bool,
    opening: bool,
    closed: Option<(Icon, Instant)>,
    /// A drag is over the icon, and where it entered.
    over: bool,
    over_at: Option<[f64; 2]>,
    over_turn: u64,
    /// The part that was in front before, to begin with again.
    last: Part,
}
impl Global for Bar {}

/// The icons as the settings have them now.
fn icons(bar: &MenuBar) -> Vec<Icon> {
    if !bar.is_on() {
        return vec![];
    }
    let own = bar.owners().map(|p| Icon::Folder(p.to_owned()));
    std::iter::once(Icon::Found).chain(own).collect()
}
/// How an icon looks and what it says.
fn dressed(icon: &Icon, cx: &App) -> native::Item {
    let s = cx.global::<Settings>();
    let (symbol, title, label) = match icon {
        Icon::Found => {
            let n = cx.global::<session::Shelf>().0.len();
            let count = s.menu_bar.shelf && n > 0;
            let title = if count { n.to_string() } else { String::new() };
            let label = if count {
                format!("Found, {}", pins::count_label(n))
            } else {
                "Found".into()
            };
            ("folder", title, label)
        }
        Icon::Folder(path) => {
            let project = cx.global::<projects::Library>().index.named(path);
            let is_project = project.is_some();
            let title = project
                .map(|(title, _)| title)
                .or_else(|| s.layout.name_of(path))
                .unwrap_or_else(|| paths::shown(path));
            let symbol = if is_project {
                projects::BRANCH
            } else {
                customize::place_symbol(path)
            };
            // Those of macOS are known by their symbol, the others by name.
            let known = !matches!(symbol, "folder" | projects::BRANCH);
            let short = if known {
                String::new()
            } else {
                shortened(&title)
            };
            (symbol, short, title)
        }
    };
    native::Item {
        key: icon.key(),
        symbol,
        title,
        label,
        takes_files: s.menu_bar.shelf && *icon == Icon::Found,
    }
}
/// There is little room up there.
fn shortened(title: &str) -> String {
    const MOST: usize = 14;
    if title.chars().count() <= MOST {
        return title.to_owned();
    }
    let start: String = title.chars().take(MOST - 1).collect();
    format!("{}…", start.trim_end())
}
/// Show the icons, and keep them as the settings and the shelf are.
pub fn start(cx: &mut App) {
    cx.set_global(Bar::default());
    let events = native::events();
    cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            cx.update(|cx| happened(event, cx))
        }
    })
    .detach();
    cx.observe_global::<Settings>(sync).detach();
    cx.observe_global::<session::Shelf>(sync).detach();
    cx.observe_global::<projects::Library>(sync).detach();
    // What the panel was asked to do is over, or something went wrong with it.
    cx.observe_global::<jobs::Jobs>(|cx| {
        let bar = cx.global::<Bar>();
        if bar.window.is_some() && !bar.on_show {
            put_away_later(cx)
        }
    })
    .detach();
    sync(cx)
}
fn sync(cx: &mut App) {
    let now = icons(&cx.global::<Settings>().menu_bar);
    if now.is_empty() && cx.global::<Bar>().icons.is_empty() {
        return;
    }
    let items = now.iter().map(|icon| dressed(icon, cx)).collect();
    native::show(items);
    let bar = cx.global_mut::<Bar>();
    bar.icons = now;
    let gone = bar
        .window
        .as_ref()
        .is_some_and(|(_, icon)| !bar.icons.contains(icon));
    if gone && bar.on_show {
        close(cx)
    }
}
fn happened(event: Event, cx: &mut App) {
    let find = |key: &str, cx: &App| {
        let icons = &cx.global::<Bar>().icons;
        icons.iter().find(|i| i.key() == key).cloned()
    };
    match event {
        Event::Clicked { key, other, at } => {
            let Some(icon) = find(&key, cx) else { return };
            if other {
                return icon_menu(cx);
            }
            let bar = cx.global::<Bar>();
            let same = |i: &Icon| *i == icon;
            let shown = bar.on_show && bar.window.as_ref().is_some_and(|(_, i)| same(i));
            let just = bar
                .closed
                .as_ref()
                .is_some_and(|(i, at)| same(i) && at.elapsed() < SAME_CLICK);
            if shown {
                close(cx)
            } else if !just {
                open(icon, None, true, at, cx)
            }
        }
        Event::Over { inside, at } => {
            let turn = {
                let bar = cx.global_mut::<Bar>();
                bar.over = inside;
                bar.over_at = at;
                bar.over_turn += 1;
                bar.over_turn
            };
            if !inside {
                return;
            }
            cx.spawn(async move |cx| {
                cx.background_executor().timer(REST).await;
                cx.update(|cx| {
                    let bar = cx.global::<Bar>();
                    if bar.over && bar.over_turn == turn && !bar.on_show {
                        let at = bar.over_at;
                        open(Icon::Found, Some(Part::Shelf), false, at, cx)
                    }
                })
            })
            .detach()
        }
        Event::Dropped(files) => {
            let bar = cx.global_mut::<Bar>();
            bar.over = false;
            bar.over_at = None;
            bar.over_turn += 1;
            session::keep_dropped(files, cx)
        }
        Event::Outside => left(cx),
    }
}
/// The other mouse button on an icon.
fn icon_menu(cx: &mut App) {
    if cx.global::<Bar>().on_show {
        close(cx)
    }
    let titles = [tr("Open Found"), tr("Settings…"), tr("Quit Found")];
    let lines = titles.into_iter().enumerate().flat_map(|(id, title)| {
        let line = platform::Line::Pick {
            title,
            id,
            enabled: true,
            on: None,
            mark: None,
        };
        let rule = (id == 2).then_some(platform::Line::Rule);
        rule.into_iter().chain([line])
    });
    let answer = platform::popup(lines.collect());
    cx.spawn(async move |cx| {
        let Ok(id) = answer.recv().await else { return };
        cx.update(|cx| match id {
            0 => open_found(None, cx),
            1 => settings("General", cx),
            _ => menu::quit(cx),
        })
    })
    .detach()
}
fn settings(page: &'static str, cx: &mut App) {
    Browser::open_settings(page, cx);
    cx.activate(true)
}
/// The window that was used last comes to the front, or one that has this folder
/// on show. Without one, there is a new one.
pub(super) fn open_found(folder: Option<(PathBuf, Option<PathBuf>)>, cx: &mut App) {
    cx.activate(true);
    // At the end of the introduction there will be windows.
    if cx.global::<session::Windows>().waiting.is_some() {
        return intro::open(None, cx);
    }
    let windows = cx.window_stack().unwrap_or_else(|| cx.windows());
    for w in windows.into_iter().filter_map(|w| w.downcast::<Browser>()) {
        let folder = folder.clone();
        let done = w.update(cx, |app, w, cx| {
            let right = match &folder {
                Some((dir, _)) => app.pane().path() == dir && !app.pane().searching(),
                None => true,
            };
            if app.page.is_some() || !right {
                return false;
            }
            w.activate_window();
            if let Some((_, Some(file))) = folder {
                app.show_file(file, false, false, cx)
            }
            true
        });
        if done.unwrap_or(false) {
            return;
        }
    }
    match folder {
        Some((dir, Some(file))) => launch_selecting(Tabs::new(dir), file, cx),
        Some((dir, None)) => launch(Tabs::new(dir), cx),
        None => {
            let first = cx.global::<Settings>().first_folder();
            launch(Tabs::new(first), cx)
        }
    }
}

/// Where the panel goes, and how high it can be there. All of it counts from
/// the lower left, as macOS does: left, bottom, width and height.
fn below(icon: [f64; 4], free: [f64; 4], width: f64) -> (f64, f64, f64) {
    const GAP: f64 = 8.;
    let least = free[0] + GAP;
    let most = (free[0] + free[2] - width - GAP).max(least);
    let x = (icon[0] + icon[2] / 2. - width / 2.).clamp(least, most);
    // On a full screen the menu bar comes down over what is there, and then
    // nothing is left free for it.
    let top = (icon[1] - 5.).min(free[1] + free[3]);
    let high = (top - free[1] - GAP).max(LOWEST.into());
    (x.round(), top.round(), high)
}

/// Open the panel below an icon. Without the keyboard it is there for a drag.
fn open(icon: Icon, part: Option<Part>, keyboard: bool, at: Option<[f64; 2]>, cx: &mut App) {
    let bar = cx.global::<Bar>();
    if bar.opening {
        return;
    }
    let place = bar
        .icons
        .contains(&icon)
        .then(|| native::place_of(&icon.key(), at))
        .flatten();
    let (x, top, high) = match place {
        Some(place) => below(place.icon, place.free, WIDTH.into()),
        None => return,
    };
    if bar.on_show {
        close(cx)
    }
    let highest = (high as f32).min(HIGHEST);
    let begin = icon.clone();
    let prepare = move |app: &mut Browser, cx: &mut Cx| {
        app.bar.highest = highest;
        app.bar_begin(&begin, part, cx)
    };
    // One that still had something to do is there already.
    let kept = cx.global_mut::<Bar>().window.take().map(|(w, _)| w);
    if let Some(kept) = kept
        && kept
            .update(cx, |app, _, cx| {
                prepare(app, cx);
                cx.notify()
            })
            .is_ok()
    {
        return present(kept, icon, x, top, highest, keyboard, cx);
    }
    cx.global_mut::<Bar>().opening = true;
    let bounds = Bounds::new(Point::default(), size(px(WIDTH), px(LOWEST)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        kind: WindowKind::PopUp,
        titlebar: None,
        focus: false,
        show: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let opened = cx.open_window(options, move |w, cx| {
        cx.new(|cx| {
            let mut app = Browser::with_page(Tabs::new(home()), Some(PAGE), w, cx);
            platform::file_drag::install_drop_host(w);
            prepare(&mut app, cx);
            app
        })
    });
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            cx.global_mut::<Bar>().opening = false;
            if let Ok(window) = opened {
                present(window, icon, x, top, highest, keyboard, cx)
            }
        })
    })
    .detach()
}
fn present(
    window: WindowHandle<Browser>,
    icon: Icon,
    x: f64,
    top: f64,
    highest: f32,
    keyboard: bool,
    cx: &mut App,
) {
    let key = icon.key();
    let bar = cx.global_mut::<Bar>();
    bar.window = Some((window, icon));
    bar.on_show = true;
    bar.closed = None;
    let Ok((panel, height)) = window.update(cx, |app, w, cx| {
        app.bar.was_front = false;
        app.bar.highest = highest;
        app.bar_fit(cx);
        (native::Panel::of(w), app.bar.height)
    }) else {
        return;
    };
    let Some(panel) = panel else { return };
    // gpui is told of the move at once, and would not hear of it in here.
    cx.spawn(async move |cx| {
        panel.show([x, top, WIDTH.into(), height.into()], keyboard);
        native::light(Some(&key));
        native::follow_clicks(true);
        // Letting go of the mouse button puts the icon out.
        cx.background_executor().timer(SAME_CLICK).await;
        cx.update(|cx| {
            let bar = cx.global::<Bar>();
            if bar.on_show && bar.window.as_ref().is_some_and(|(_, i)| i.key() == key) {
                native::light(Some(&key))
            }
        })
    })
    .detach()
}
/// Someone went elsewhere. A question stays until it is answered, Quick Look
/// and what it shows belong together, and a native drag needs its source view.
fn left(cx: &mut App) {
    let bar = cx.global::<Bar>();
    let Some((window, _)) = bar.window.as_ref().filter(|_| bar.on_show) else {
        return;
    };
    let window = *window;
    let asks = window.read(cx).is_ok_and(|app| !app.panel.is_empty());
    let dragging = platform::file_drag::current_generation() != 0;
    if !asks && !dragging && !platform::previewing() {
        close(cx)
    }
}
/// A native file drag finished: close or remove the panel if it was only kept
/// alive for the drag session.
pub fn drag_ended(cx: &mut App) {
    if !cx.has_global::<Bar>() {
        return;
    }
    let (on_show, window) = {
        let bar = cx.global::<Bar>();
        (bar.on_show, bar.window.as_ref().map(|(w, _)| *w))
    };
    if on_show {
        let active = window
            .and_then(|w| w.update(cx, |_, w, _| w.is_window_active()).ok())
            .unwrap_or(false);
        if !active {
            left(cx)
        }
    } else {
        put_away(cx)
    }
}
pub(super) fn close(cx: &mut App) {
    if !cx.has_global::<Bar>() {
        return;
    }
    let bar = cx.global_mut::<Bar>();
    let Some((window, icon)) = bar.window.clone().filter(|_| bar.on_show) else {
        return;
    };
    bar.on_show = false;
    bar.closed = Some((icon, Instant::now()));
    native::light(None);
    native::follow_clicks(false);
    // Drawing goes on until this is over, so it can't be asked right now.
    cx.defer(move |cx| {
        if cx.global::<Bar>().on_show {
            return;
        }
        if let Ok(Some(panel)) = window.update(cx, |_, w, _| native::Panel::of(w)) {
            cx.spawn(async move |cx| {
                if cx.update(|cx| !cx.global::<Bar>().on_show) {
                    panel.hide()
                }
            })
            .detach()
        }
        put_away(cx)
    })
}
/// The window goes once nothing depends on it any more.
fn put_away(cx: &mut App) {
    let bar = cx.global::<Bar>();
    let Some((window, icon)) = bar.window.clone().filter(|_| !bar.on_show) else {
        return;
    };
    let busy = cx
        .global::<jobs::Jobs>()
        .of_window(window.window_id())
        .is_some();
    let dragging = platform::file_drag::current_generation() != 0;
    let Ok(asks) = window.read(cx).map(|app| !app.panel.is_empty()) else {
        cx.global_mut::<Bar>().window = None;
        return;
    };
    if busy || dragging {
        return;
    }
    if !asks {
        cx.global_mut::<Bar>().window = None;
        window.update(cx, |_, w, _| w.remove_window()).ok();
    } else if cx
        .global::<Bar>()
        .closed
        .as_ref()
        .is_none_or(|(_, at)| at.elapsed() > SAME_CLICK)
    {
        // It could not be done without asking, or not at all.
        let target = native::place_of(&icon.key(), None)
            .map(|place| (icon, place))
            .or_else(|| native::place_of("Found", None).map(|place| (Icon::Found, place)));
        if let Some((icon, place)) = target {
            let (x, top, high) = below(place.icon, place.free, WIDTH.into());
            present(window, icon, x, top, (high as f32).min(HIGHEST), true, cx)
        } else {
            // The menu bar icons were turned off while the job ran.
            cx.global_mut::<Bar>().window = None;
            window
                .update(cx, |app, w, cx| {
                    app.dismiss(w, cx);
                    w.remove_window()
                })
                .ok();
        }
    }
}
/// The question comes a moment after the work is said to be over.
fn put_away_later(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SAME_CLICK * 2).await;
        cx.update(put_away)
    })
    .detach()
}

impl Browser {
    /// The window lost the keyboard.
    pub fn bar_left(&mut self, cx: &mut Cx) {
        if self.page == Some(PAGE) && std::mem::take(&mut self.bar.was_front) {
            cx.defer(left)
        }
    }
    pub fn bar_shelf_changed(&mut self, cx: &mut Cx) {
        if self.page == Some(PAGE) {
            let last = self.shelf.checked_sub(1);
            self.bar.shelf_cursor = self.bar.shelf_cursor.filter(|_| last.is_some()).min(last);
            self.bar_fit(cx)
        }
    }
    /// What the panel shows as it opens.
    pub fn bar_begin(&mut self, icon: &Icon, part: Option<Part>, cx: &mut Cx) {
        let s = &self.settings.menu_bar;
        let last = || cx.try_global::<Bar>().map_or(Part::default(), |b| b.last);
        let part = match icon {
            Icon::Folder(_) => Part::Folders,
            _ if !s.folders => Part::Shelf,
            _ if !s.shelf => Part::Folders,
            _ => part.unwrap_or_else(last),
        };
        let home = match icon {
            Icon::Folder(path) => Some(path.clone()),
            Icon::Found => None,
        };
        let pins: Vec<_> = s.pins.iter().map(|p| p.path.clone()).collect();
        for pin in &pins {
            projects::visit_passive(pin, cx)
        }
        let old = std::mem::take(&mut self.bar);
        self.bar = State {
            tree: tree::Tree::new(pins, home),
            part,
            highest: if old.highest > 0. {
                old.highest
            } else {
                HIGHEST
            },
            // What was being read for before is not what is wanted now.
            serial: old.serial,
            round: old.round + 1,
            ..Default::default()
        };
        self.message = None;
        session::prune_shelf(cx);
        self.bar_reload(cx);
        self.bar_fit(cx)
    }
    /// As it opens below an icon, for a picture: the one of Found, or of a
    /// folder in the home.
    #[cfg(feature = "snapshots")]
    pub fn bar_pictured(&mut self, what: &str, room: f32, cx: &mut Cx) {
        self.bar.highest = room.min(HIGHEST);
        let (icon, part) = match what {
            "" => (Icon::Found, Part::Folders),
            "shelf" => (Icon::Found, Part::Shelf),
            folder => (Icon::Folder(crate::home().join(folder)), Part::Folders),
        };
        self.bar_begin(&icon, Some(part), cx)
    }
    #[cfg(feature = "snapshots")]
    pub fn bar_height(&self) -> f32 {
        self.bar.height
    }
    /// What it shows, in words.
    #[cfg(feature = "snapshots")]
    pub fn bar_told(&self, cx: &App) -> String {
        let bar = &self.bar;
        let title = |row: &tree::Row| match row {
            tree::Row::Pin(path) => self.pin_title(path),
            tree::Row::Note { what, .. } => format!("({what:?})"),
            row => "  ".repeat(row.depth()) + &row.path().map(name).unwrap_or_default(),
        };
        let rows: Vec<_> = bar.tree.rows.iter().take(24).map(title).collect();
        let at = bar.tree.at.as_deref().map(name);
        let cursor = bar
            .tree
            .cursor
            .and_then(|i| bar.tree.rows.get(i))
            .map(title);
        let shelf = &cx.global::<session::Shelf>().0;
        let shelf: Vec<_> = shelf.iter().map(|(path, _)| name(path)).collect();
        format!(
            "bar {:?} at {at:?} cursor {:?} high {} rows {rows:?} shelf {shelf:?} on {:?}",
            bar.part,
            cursor.unwrap_or_default().trim(),
            bar.height,
            bar.shelf_cursor,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn the_panel_stays_on_the_screen_of_its_icon() {
        // A laptop with its menu bar, and a large screen to the right of it.
        let small = [0., 80., 1440., 795.];
        let large = [1440., -300., 2560., 1415.];
        let icon = |x: f64, y: f64| [x, y, 30., 24.];
        let (x, top, high) = below(icon(900., 876.), small, 348.);
        assert_eq!((x, top), (741., 871.), "centered under the icon");
        assert!(high > 700.);
        // Near the edge it moves in, on whichever screen that is.
        assert_eq!(below(icon(1405., 876.), small, 348.).0, 1440. - 348. - 8.);
        assert_eq!(below(icon(1445., 1116.), large, 348.).0, 1448.);
        assert_eq!(below(icon(3970., 1116.), large, 348.).0, 4000. - 348. - 8.);
        assert_eq!(below(icon(3970., 1116.), large, 348.).1, 1111.);
        // Under a menu bar that is only there while the pointer is.
        let full = [0., 0., 1440., 900.];
        assert_eq!(below(icon(900., 876.), full, 348.).1, 871.);
        // A screen that is hardly high enough.
        assert_eq!(
            below(icon(100., 200.), [0., 100., 300., 100.], 348.),
            (8., 195., 220.)
        );
    }
    #[::core::prelude::v1::test]
    fn icons_follow_the_settings() {
        let mut bar = MenuBar::default();
        bar.add(["/a".into(), "/b".into()]);
        bar.toggle_own(Path::new("/b"));
        assert_eq!(icons(&bar), [Icon::Found, Icon::Folder("/b".into())]);
        bar.folders = false;
        assert!(icons(&bar).is_empty());
        bar.shelf = true;
        assert_eq!(icons(&bar), [Icon::Found]);
    }
    #[::core::prelude::v1::test]
    fn long_names_leave_room_for_other_icons() {
        assert_eq!(shortened("orbit"), "orbit");
        assert_eq!(shortened("exactly14chars"), "exactly14chars");
        assert_eq!(shortened("the quarterly report"), "the quarterly…");
        assert_eq!(shortened("añoañoañoañoaño"), "añoañoañoañoa…");
    }
}
