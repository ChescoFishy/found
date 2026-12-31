mod access;
mod actions;
mod archive;
mod bar;
mod beside;
mod browser;
mod columns;
mod context;
mod customize;
mod dialog;
mod drag;
mod files;
mod history;
mod icons;
mod input;
mod inside;
mod inspector;
mod intro;
mod jobs;
mod load;
mod locale;
mod menu;
mod menubar_panel;
mod operations;
mod palette;
mod panes;
mod paths;
mod platform;
mod routines;
mod projects;
mod run;
mod search;
mod session;
mod settings;
#[cfg(feature = "snapshots")]
mod snap;
mod strip;
#[cfg(test)]
mod svg_art;
mod swipe;
mod theme;
mod update;
mod tear;
mod vanish;
mod view;
use browser::Pane;
use found_core::listing::{self, Entry, Order, SortBy};
use gpui::{prelude::*, *};
use locale::tr;
use session::Tabs;
use settings::Settings;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};
use theme::HighlightExt;

/// Up to three Finder tag color indices, stored inline with zero heap allocation.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct TagDots {
    len: u8,
    colors: [u8; 3],
}
impl TagDots {
    fn slice(&self) -> &[u8] {
        &self.colors[..self.len as usize]
    }
    fn contains(&self, color: usize) -> bool {
        self.slice().contains(&(color as u8))
    }
    fn from_iter(iter: impl IntoIterator<Item = usize>) -> Self {
        let mut out = Self::default();
        for c in iter.into_iter().take(3) {
            out.colors[out.len as usize] = c as u8;
            out.len += 1;
        }
        out
    }
}

type Cx<'a> = Context<'a, Browser>;
struct Browser {
    tabs: Tabs,
    window_id: WindowId,
    /// Set in the settings window, which shows this page and no files.
    page: Option<&'static str>,
    settings: Settings,
    panes: Vec<Pane>,
    active: usize,
    /// Goes up with every reading; see `load`.
    serial: u64,
    /// Which question, sheet or field is open, by name; empty for none.
    panel: &'static str,
    focus: FocusHandle,
    input: Entity<input::TextInput>,
    /// The second field of a sheet that has two.
    other: Entity<input::TextInput>,
    edit: dialog::Edit,
    palette: palette::Palette,
    projects: projects::State,
    questions: std::collections::VecDeque<(Box<operations::Question>, jobs::Then)>,
    trouble: (String, String),
    inspector: bool,
    /// Which announcement to retire when there is room for Info again.
    info_hint: Option<u64>,
    /// What is known about the selection of each pane.
    details: [inspector::Details; 2],
    custom: customize::Editor,
    hotkeys: settings::HotkeyEditor,
    runner: run::Sheet,
    /// What runs, as far as this window knows.
    runs: run::Known,
    intro: intro::Intro,
    shelf: usize,
    shelf_preview: Option<Bounds<Pixels>>,
    shelf_scroll: ScrollHandle,
    /// The panel in the menu bar of macOS, if this window is that.
    bar: menubar_panel::State,
    strip: strip::Strip,
    looks: theme::Picker,
    clip: platform::Clipboard,
    /// Goes up with each path to be copied that has to be looked for first.
    copying: u64,
    cut: HashSet<PathBuf>,
    rename_after: Option<PathBuf>,
    tags: HashMap<PathBuf, (i64, TagDots)>,
    counts: HashMap<PathBuf, files::Count>,
    icons: icons::Icons,
    vanish: vanish::Vanish,
    about: settings::about::About,
    /// What Quick Look shows for this window.
    previewed: Vec<PathBuf>,
    leaving: inside::Leaving,
    sidebar: bool,
    side_open: f32,
    info_open: f32,
    /// Where the line between two panes is, as a part of the whole.
    split: f32,
    grab: Option<view::Grab>,
    beside: beside::Beside,
    compare: panes::Compare,
    /// Back or Forward is kept down, until its list opens.
    held: Option<(bool, Task<()>)>,
    /// Slider currently receiving arrow-key adjustments.
    active_slider: Option<view::Slider>,
    /// Accumulator `(icons_mode, value)` while a trackpad pinch gesture is active.
    pinch: Option<(bool, f32)>,
    /// Pane showing the transient floating zoom bar.
    zoom_bar: Option<usize>,
    zoom_hide: Option<Task<()>>,
    zoom_hovered: bool,
    /// Two fingers on their way back or forward.
    swipe: Option<swipe::Swipe>,
    /// The file the mouse button went down on, until a force click used it.
    pressed: Option<PathBuf>,
    /// That click was a force click, so letting go does nothing more.
    forced: bool,
    /// Whether the desktop shines through, as last told to the window.
    glass: bool,
    /// Where the window's buttons were last told to stand.
    lights: Point<Pixels>,
    /// Whether it fills the screen, once that is known.
    full: Option<bool>,
    /// The folder the window was last named after.
    titled: PathBuf,
    /// Writes down where the window is once it stays there.
    placing: Option<Task<()>>,
    /// The window has the keyboard.
    front: bool,
    typed: files::Typed,
    /// What just happened and its symbol; `news` tells it from the next one.
    message: Option<(String, &'static str)>,
    news: u64,
    /// What undo has to be at for the message to have a button for it.
    offer: Option<u64>,
    /// The button of a question that Tab went to.
    answering: Option<usize>,
    /// What is left on the disk of the folder on show.
    free: Option<u64>,
    /// Whether undo and redo have something to work on.
    undoable: (bool, bool),
}
impl Browser {
    fn new(tabs: Tabs, w: &mut Window, cx: &mut Cx) -> Self {
        let mut app = Self::with_page(tabs, None, w, cx);
        app.load_tab(app.tabs.index, cx);
        app
    }
    /// All a window needs, without reading any files yet.
    fn with_page(tabs: Tabs, page: Option<&'static str>, w: &mut Window, cx: &mut Cx) -> Self {
        let path = tabs.initial();
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        cx.observe_global::<Settings>(|app, cx| app.sync(cx))
            .detach();
        let input = cx.new(input::TextInput::new);
        let other = cx.new(input::TextInput::new);
        for field in [&input, &other] {
            cx.observe(field, |app, _, cx| app.changed(cx)).detach();
        }
        cx.observe_window_activation(w, |app, w, cx| {
            let active = w.is_window_active();
            app.front = active || cfg!(feature = "snapshots");
            routines::window_activated(app.window_id, app.front);
            if active {
                app.bar.was_front = true;
                if app.page.is_none() || app.is_about_git() {
                    projects::on_activation(cx);
                    app.github_activated(cx);
                    for p in &app.panes {
                        projects::visit(p.path(), cx)
                    }
                    app.merge_activated(cx)
                }
                app.check_clip(cx);
                app.scan_places(cx);
            } else {
                app.bar_left(cx);
                app.pinch = None;
                if app.hotkeys.is_recording() {
                    app.hotkeys.cancel();
                }
            }
            cx.notify()
        })
        .detach();
        cx.observe_global::<session::Shelf>(|app, cx| {
            let count = cx.global::<session::Shelf>().0.len();
            if count > app.shelf {
                app.shelf_scroll.scroll_to_item(count - 1);
            }
            app.shelf = count;
            app.bar_shelf_changed(cx);
            cx.notify()
        })
        .detach();
        let this = cx.weak_entity();
        cx.global_mut::<jobs::Jobs>().tell(this);
        if page.is_none() {
            cx.defer(|cx| routines::window_opened(cx));
        }
        cx.observe_global::<jobs::Jobs>(|app, cx| {
            let now = undoable(cx);
            if std::mem::replace(&mut app.undoable, now) != now || app.editing_sidebar() {
                cx.notify()
            }
        })
        .detach();
        cx.observe_global::<update::Updates>(|_, cx| cx.notify())
            .detach();
        let mut seen_offer = routines::offer_number(&cx.weak_entity(), cx);
        cx.observe_global::<routines::Routines>(move |app, cx| {
            let now = if app.page.is_none() {
                routines::offer_number(&cx.weak_entity(), cx)
            } else {
                None
            };
            if app.page == Some("Routines") || std::mem::replace(&mut seen_offer, now) != now {
                cx.notify()
            }
        })
        .detach();
        cx.observe_global::<run::Runs>(|app, cx| app.runs_changed(cx))
            .detach();
        cx.observe_window_bounds(w, |app, w, cx| app.placed(w, cx))
            .detach();
        cx.observe_window_appearance(w, |_, _, cx| {
            theme::reset_cache();
            cx.notify()
        })
        .detach();
        let settings = cx.global::<Settings>().clone();
        archive::set_entering(!settings.unpack_archives);
        let mut app = Self {
            window_id: w.window_handle().window_id(),
            tabs,
            page,
            custom: customize::Editor::new(&settings.layout),
            hotkeys: Default::default(),
            runner: Default::default(),
            runs: cx.global::<run::Runs>().known(),
            intro: Default::default(),
            split: settings.split,
            settings,
            panes: vec![Pane::new(path)],
            active: 0,
            serial: 0,
            panel: "",
            focus,
            input,
            other,
            edit: Default::default(),
            palette: Default::default(),
            projects: Default::default(),
            questions: Default::default(),
            trouble: Default::default(),
            inspector: false,
            info_hint: None,
            details: Default::default(),
            shelf_preview: None,
            shelf_scroll: ScrollHandle::new(),
            bar: Default::default(),
            strip: Default::default(),
            looks: Default::default(),
            shelf: cx.global::<session::Shelf>().0.len(),
            clip: platform::clipboard(),
            copying: 0,
            cut: Default::default(),
            rename_after: None,
            tags: Default::default(),
            counts: Default::default(),
            icons: Default::default(),
            vanish: Default::default(),
            about: Default::default(),
            previewed: vec![],
            leaving: Default::default(),
            sidebar: true,
            side_open: 1.,
            info_open: 0.,
            grab: None,
            beside: Default::default(),
            compare: Default::default(),
            held: None,
            active_slider: None,
            pinch: None,
            zoom_bar: None,
            zoom_hide: None,
            zoom_hovered: false,
            swipe: None,
            pressed: None,
            forced: false,
            glass: false,
            lights: Point::default(),
            full: None,
            titled: PathBuf::new(),
            placing: None,
            front: true,
            typed: Default::default(),
            message: None,
            news: 0,
            offer: None,
            answering: None,
            free: None,
            undoable: undoable(cx),
        };
        if page.is_none() {
            platform::file_drag::install_drop_host(w);
        } else if page != Some(menubar_panel::PAGE) {
            let this = cx.weak_entity();
            let id = w.window_handle().window_id();
            let sub = cx.intercept_keystrokes(move |e, w, cx| {
                if w.window_handle().window_id() != id {
                    return;
                }
                let handled = this
                    .update(cx, |app, cx| app.record_shortcut(&e.keystroke, cx))
                    .unwrap_or(false);
                if handled {
                    cx.stop_propagation();
                }
            });
            app.hotkeys.keep_interceptor(sub);
            if page == Some("Shortcuts") {
                app.prepare_shortcuts_page(cx);
            }
        }
        app.observe_projects(cx);
        app.scan_places(cx);
        app
    }
    fn pane(&self) -> &Pane {
        &self.panes[self.active]
    }
    fn current(&mut self) -> &mut Pane {
        &mut self.panes[self.active]
    }
}
fn undoable(cx: &App) -> (bool, bool) {
    let jobs = cx.global::<jobs::Jobs>();
    (jobs.can(false), jobs.can(true))
}
fn home_dir() -> &'static Path {
    static HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| "/".into())
    })
}
fn home() -> PathBuf {
    home_dir().to_path_buf()
}
fn name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().replace(':', "/"))
        .unwrap_or_else(|| "Macintosh HD".into())
}
fn entry_name(e: &Entry) -> std::borrow::Cow<'_, str> {
    if e.name.contains(':') {
        std::borrow::Cow::Owned(e.name.replace(':', "/"))
    } else {
        std::borrow::Cow::Borrowed(&e.name)
    }
}
fn launch(tabs: Tabs, cx: &mut App) {
    launch_with(tabs, None, None, None, cx);
}
fn launch_and(tabs: Tabs, cmd: Option<&'static str>, cx: &mut App) {
    launch_with(tabs, cmd, None, None, cx);
}
fn launch_selecting(tabs: Tabs, file: PathBuf, cx: &mut App) {
    launch_with(tabs, None, Some(file), None, cx);
}
/// With a `grip` it opens where the pointer is, which has hold of it there.
fn launch_with(
    tabs: Tabs,
    cmd: Option<&'static str>,
    select: Option<PathBuf>,
    grip: Option<Point<Pixels>>,
    cx: &mut App,
) {
    let bounds = match tabs.place {
        Some([x, y, width, height]) => {
            Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
        }
        None => Bounds::centered(None, size(px(1080.), px(660.)), cx),
    };
    cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(name(&tabs.initial()).into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(18.), px(19.))),
            }),
            app_owns_titlebar_drag: true,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(640.), px(380.))),
            ..Default::default()
        },
        move |w, cx| {
            if let Some(grip) = grip {
                platform::windows::put_under_pointer(w, grip)
            }
            cx.new(|cx| {
                let mut app = Browser::new(tabs, w, cx);
                if let Some(file) = select {
                    let p = app.current();
                    p.selected = HashSet::from([file]).into();
                    p.reveal = true;
                }
                if let Some(cmd) = cmd {
                    app.run(cmd, w, cx);
                }
                app
            })
        },
    )
    .detach_and_log_err(cx);
    cx.activate(true);
}
fn main() {
    #[cfg(feature = "snapshots")]
    snap::main();
    platform::timing::start();
    platform::watch::allow_many();
    let explicit = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    let app = gpui_platform::application();
    // Folders dropped on the icon, or opened with Found from elsewhere.
    let (asked, asks) = async_channel::unbounded();
    app.on_open_urls(move |urls| {
        let paths = urls
            .iter()
            .filter_map(|u| url::Url::parse(u).ok()?.to_file_path().ok());
        paths.for_each(|path| drop(asked.try_send(path)))
    });
    app.on_reopen(|cx| {
        // The Dock can ask before the settings are read.
        if let Some(first) = cx.try_global::<Settings>().map(Settings::first_folder) {
            if cx.global::<session::Windows>().waiting.is_some()
                || cx.global::<session::Windows>().intro.is_some()
            {
                return intro::open(None, cx);
            }
            launch(Tabs::new(first), cx)
        }
    });
    app.run(move |cx| {
        input::bind(cx);
        cx.set_global(session::Shelf::default());
        cx.set_global(session::Windows::default());
        cx.set_global(jobs::Jobs::default());
        cx.set_global(run::Runs::default());
        cx.set_global(update::Updates::default());
        cx.background_executor()
            .spawn(async { archive::tidy_up() })
            .detach();
        let data = cx.background_executor().spawn(async move {
            locale::init();
            let mut settings = Settings::read();
            let prefs = projects::read_preferences();
            let migrated = settings
                .layout
                .include_projects(prefs.hidden, prefs.collapsed);
            settings.normalize();
            if migrated {
                settings.store();
            }
            settings::load_access(&settings.layout);
            let mut windows = if settings.no_restore || explicit.is_some() {
                vec![]
            } else {
                Tabs::read()
            };
            // The welcome comes first, and opens them when it is over.
            let greet = settings.welcome.is_some() && explicit.is_none();
            let mut open_file = None;
            if windows.is_empty() && !greet {
                let first = match explicit {
                    Some(path) if path.is_file() => {
                        let parent = path
                            .parent()
                            .map_or_else(|| settings.first_folder(), Path::to_owned);
                        open_file = Some(path);
                        parent
                    }
                    Some(path) => path,
                    None => settings.first_folder(),
                };
                windows.push(Tabs::new(first))
            }
            (settings, windows, greet, open_file, prefs)
        });
        cx.spawn(async move |cx| {
            let (settings, windows, greet, open_file, prefs) = data.await;
            cx.update(|cx| {
                settings.appearance.tell(cx);
                cx.set_global(settings);
                projects::start(prefs, cx);
                menu::install(cx);
                update::start(cx);
                routines::start(cx);
                menubar_panel::start(cx);
                if greet {
                    return intro::open(Some(windows), cx);
                }
                for (idx, tabs) in windows.into_iter().enumerate() {
                    if idx == 0
                        && let Some(file) = open_file.clone()
                    {
                        launch_selecting(tabs, file, cx)
                    } else {
                        launch(tabs, cx)
                    }
                }
            });
            while let Ok(path) = asks.recv().await {
                let (path, is_file) = cx
                    .background_executor()
                    .spawn(async move {
                        let path = platform::stored(path);
                        let is_file = path.is_file();
                        (path, is_file)
                    })
                    .await;
                cx.update(|cx| {
                    if is_file && let Some(parent) = path.parent() {
                        let tabs = Tabs::new(parent.to_owned());
                        if let Some(waiting) = &mut cx.global_mut::<session::Windows>().waiting {
                            waiting.push(tabs);
                        } else {
                            launch_selecting(tabs, path, cx)
                        }
                    } else {
                        let tabs = Tabs::new(path);
                        if let Some(waiting) = &mut cx.global_mut::<session::Windows>().waiting {
                            waiting.push(tabs);
                        } else {
                            launch(tabs, cx)
                        }
                    }
                })
            }
        })
        .detach();
        cx.on_app_quit(|cx| {
            cx.global_mut::<session::Windows>().quitting = true;
            archive::clean_up();
            cx.global_mut::<run::Runs>().end_all();
            async {}
        })
        .detach();
        // Without windows Found stays, so a long copy goes on to its end.
        cx.on_window_closed(|cx, id| session::Windows::close(id, cx))
            .detach();
    });
}
