mod dialog;
mod drag;
mod files;
mod input;
mod load;
mod operations;
mod paths;
mod settings;
use settings::Settings;
mod browser;
mod platform;
mod view;
use browser::Pane;
use found_core::listing::{self, Entry, Order, SortBy};
use gpui::{prelude::*, *};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

type Cx<'a> = Context<'a, Browser>;
struct Browser {
    ops: operations::Ops,
    input: Entity<input::TextInput>,
    edit: dialog::Edit,
    clip: platform::Clipboard,
    cut: HashSet<PathBuf>,
    rename_after: Option<PathBuf>,
    tags: HashMap<PathBuf, (i64, Vec<usize>)>,
    settings: Settings,
    panel: &'static str,
    focus: FocusHandle,
    panes: Vec<Pane>,
    active: usize,
    serial: u64,
    icons: HashMap<String, Option<Arc<Image>>>,
    sidebar: bool,
    typing: (Instant, String),
    message: String,
}
impl Browser {
    fn new(path: PathBuf, w: &mut Window, cx: &mut Cx) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        cx.observe_global::<Settings>(|app, cx| app.sync(cx))
            .detach();
        let input = cx.new(input::TextInput::new);
        cx.observe(&input, |app, _, cx| app.changed(cx)).detach();
        cx.observe_window_activation(w, |app, w, cx| {
            if w.is_window_active() {
                app.check_clip(cx)
            }
        })
        .detach();
        let mut app = Self {
            ops: Default::default(),
            input,
            edit: Default::default(),
            clip: platform::clipboard(),
            cut: Default::default(),
            rename_after: None,
            tags: Default::default(),
            settings: cx.global::<Settings>().clone(),
            panel: "",
            focus,
            panes: vec![Pane::new(path)],
            active: 0,
            serial: 0,
            icons: HashMap::new(),
            sidebar: true,
            typing: (Instant::now(), String::new()),
            message: String::new(),
        };
        app.load(0, cx);
        app
    }
    fn pane(&self) -> &Pane {
        &self.panes[self.active]
    }
    fn current(&mut self) -> &mut Pane {
        &mut self.panes[self.active]
    }
}
fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/".into())
}
fn name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().replace(':', "/"))
        .unwrap_or_else(|| "Macintosh HD".into())
}
fn launch(path: PathBuf, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1080.), px(660.)), cx);
    cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("FoundGpui".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(18.), px(19.))),
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(640.), px(380.))),
            ..Default::default()
        },
        move |w, cx| cx.new(|cx| Browser::new(path, w, cx)),
    )
    .detach_and_log_err(cx);
    cx.activate(true);
}
fn main() {
    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(home);
    gpui_platform::application().run(move |cx| {
        input::bind(cx);
        let data = cx.background_executor().spawn(async { Settings::read() });
        cx.spawn(async move |cx| {
            let settings = data.await;
            cx.update(|cx| {
                cx.set_global(settings);
                launch(path, cx);
            });
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
    });
}
