//! Pictures of Found without a window: the real app, drawn offscreen, so that a
//! change can be looked at while someone works on the same Mac. Only in builds
//! with the `snapshots` feature; `scripts/snap.sh` sets it up and explains it.
use super::*;
use image::{Rgba as Pixel, RgbaImage};
use std::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    time::Duration,
};

mod random;

thread_local! {
    static DARK: Cell<bool> = const { Cell::new(false) };
}
static CONTRAST: AtomicBool = AtomicBool::new(false);
/// How often something was replaced or deleted for good, which undo can't undo.
static LOST: AtomicUsize = AtomicUsize::new(0);
pub fn lose() {
    LOST.fetch_add(1, Relaxed);
}
fn lost() -> usize {
    LOST.load(Relaxed)
}
/// Some thread did, whether or not anybody waits for it.
static PANICKED: AtomicBool = AtomicBool::new(false);
/// Room for the shadow of the panel of the menu bar.
const AROUND: f32 = 24.;
/// A desktop for whatever is glass to let through, already blurred.
struct Desktop {
    window: Entity<Browser>,
    dark: bool,
    /// Around the panel of the menu bar, which is not a whole window.
    around: f32,
}
impl Render for Desktop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // macOS draws the shadow of a window, and this one is not in one.
        let panel = (self.around > 0.).then(|| {
            div()
                .absolute()
                .top(px(self.around))
                .left(px(self.around))
                .right(px(self.around))
                .h(px(self.window.read(cx).bar_height()))
                .rounded(px(14.))
                .shadow_lg()
        });
        let [from, to] = if self.dark {
            [rgb(0x2A3A5C), rgb(0x4E3450)]
        } else {
            [rgb(0xA9CBEA), rgb(0xE6CCDC)]
        };
        div()
            .size_full()
            .p(px(self.around))
            .children(panel)
            .child(self.window.clone())
            .bg(linear_gradient(
                150.,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ))
    }
}
/// What a window would be told by macOS.
pub fn dark() -> bool {
    DARK.get()
}
pub fn contrast() -> bool {
    CONTRAST.load(std::sync::atomic::Ordering::Relaxed)
}

thread_local! {
    static PREVIEWED: RefCell<Vec<PathBuf>> = const { RefCell::new(vec![]) };
}
/// Said in place of what would leave the picture and reach the desktop.
pub fn instead(what: &str, files: &[&Path]) {
    let files: Vec<_> = files.iter().map(|p| named(p)).collect();
    println!("  ({what} {files:?})")
}
pub fn previewing() -> bool {
    PREVIEWED.with_borrow(|files| !files.is_empty())
}
pub fn preview(files: Vec<PathBuf>) {
    let all: Vec<_> = files.iter().map(PathBuf::as_path).collect();
    instead("preview", &all);
    PREVIEWED.set(files)
}
pub fn end_preview() {
    preview(vec![])
}
/// A command could do anything to this Mac, and someone who does a bit of
/// everything types names into every field. Only a script for a picture may.
pub fn may_run(command: &str) -> bool {
    let may = std::env::var_os("FOUND_SNAP_RUNS").is_some();
    if !may {
        instead("run", &[Path::new(command)])
    }
    may
}
/// Commands for the desktop, or for a server far away. There is neither here.
pub fn leaves(cmd: &str) -> bool {
    let away = [
        "Quit Found",
        "Hide Found",
        "Hide Others",
        "Show All",
        "Minimize",
        "Zoom",
        "Check for Updates",
        "Install and Relaunch",
        "Relaunch Now",
    ];
    let leaves = away.contains(&cmd);
    if leaves {
        instead(cmd, &[])
    }
    leaves
}
/// A context menu that is open, which only `pick` can see.
#[derive(Default)]
struct Menu {
    titles: Vec<String>,
    ids: Vec<usize>,
    answer: Option<async_channel::Sender<usize>>,
}
thread_local! {
    static MENU: RefCell<Menu> = RefCell::default();
}
pub fn popup(lines: Vec<platform::Line>) -> async_channel::Receiver<usize> {
    fn add(lines: Vec<platform::Line>, menu: &mut Menu) {
        for line in lines {
            match line {
                platform::Line::Pick {
                    title, id, enabled, ..
                } if enabled => {
                    menu.titles.push(title);
                    menu.ids.push(id)
                }
                platform::Line::Sub(_, lines) => add(lines, menu),
                _ => {}
            }
        }
    }
    let (answer, wait) = async_channel::bounded(1);
    let mut menu = Menu {
        answer: Some(answer),
        ..Default::default()
    };
    add(lines, &mut menu);
    MENU.set(menu);
    wait
}
/// Into the one of the made-up home; macOS only knows the real one.
pub fn trash(path: &Path) -> Result<Option<PathBuf>, String> {
    let bin = customize::trash();
    let mut to = bin.join(path.file_name().unwrap_or_default());
    while to.symlink_metadata().is_ok() {
        to.as_mut_os_string().push(" 2")
    }
    std::fs::create_dir_all(&bin)
        .and_then(|()| std::fs::rename(path, &to))
        .map_err(|e| {
            // Nobody can move a folder that is read-only. It stays.
            lose();
            e.to_string()
        })?;
    Ok(Some(to))
}
/// The first of these that is not in the made-up home. A picture can be of any
/// folder, but nothing outside of the home may be changed for one.
pub fn outside<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Option<&'a Path> {
    // The settings are made up too, right beside the home. Without them this
    // is a real home.
    let real = |p: &Path| p.canonicalize().ok();
    let stage = std::env::var_os("FOUND_DATA").map(PathBuf::from);
    let stage = stage.and_then(|p| real(p.parent()?));
    let home = real(&home()).filter(|h| h.parent() == stage.as_deref());
    let trash = customize::trash();
    paths.into_iter().find(|p| {
        // Nor does macOS let anyone move the Trash itself.
        if **p == *trash {
            return true;
        }
        // A folder that is still to be made is where the one around it is.
        let around = p.ancestors().skip(1).find_map(real);
        home.is_none() || !around.is_some_and(|a| a.starts_with(home.as_ref().unwrap()))
    })
}
fn named(path: &Path) -> &Path {
    path.strip_prefix(home()).unwrap_or(path)
}

struct Shot {
    out: PathBuf,
    size: Size<Pixels>,
    scale: f32,
    folder: PathBuf,
    page: Option<&'static str>,
    themes: Vec<usize>,
    modes: Vec<bool>,
    view: usize,
    steps: Vec<String>,
    /// With the repositories scripts/snap-git.sh made.
    git: bool,
    check: bool,
    sheet: usize,
    settings: Option<String>,
    time: usize,
}
const HELP: &str = "\
Found (built with --features snapshots) --out FILE.png [options]
  --out -                    no picture, only what tell and expect say
  --theme NAME[,NAME…]|all   which themes (default Found)
  --dark | --light | --both  appearance (default light)
  --contrast                 as with Increase Contrast
  --size WxH                 in points (default 1080x660, settings 620x520)
  --scale N                  pixels per point (default 2)
  --folder PATH              what the window shows (default: home)
  --view icons|list|columns  how it shows it (default list)
  --page NAME                a Settings page: General, Themes, Sidebar, … or Welcome[:STEP|:find]
                             or \"Menu Bar\"[:shelf|:FOLDER], the panel below that icon (of a folder)
  --settings JSON            merged over the default settings, as in settings.json; \"~/… is the home
  --sheet N                  one picture with all shots, N next to each other
  --time N                   also say how long opening takes, and a frame out of N more
  --do STEP                  repeatable, in order; with a + before it (+key:tab)
                             before anything can answer the one before:
      run:COMMAND  key:cmd-shift-n  type:TEXT  click:X,Y  double:X,Y  right:X,Y
      move:X,Y  drag:X1,Y1,X2,Y2  hold:X1,Y1,X2,Y2 (a drag not let go)
      pull:X,Y  drop:X,Y (on with that, and the end of it; a second window counts
      as being at once to the right of the first)
      +now  at the end: a picture of what still moves, without waiting
      keep:PATH[,PATH…]  as if dropped on the icon in the menu bar
      select:NAME[,NAME…]  wait:MS  go:FOLDER (in the home)
      wheel:X,Y,BY[,ACROSS]  clip:TEXT (\\n is a new line) as if copied in another app
      tell:WORD  prints where each pane is, what is chosen, what is open and
      what has the keyboard;  expect:TEXT  stops if none of that has TEXT in it
      (expect:!TEXT if it has);  offered:CMD  stops if the menus don't
      let one do that now (offered:!CMD if they do);  files:FOLDER  prints what is on the disk;
      save:FILE  as another app would
      show:WHAT, for what cannot be reached with a click: progress, done,
      update, loading, ready, failed, card, trouble, many, routines, cleanup-asks,
      cleanup-cleaned, cleanup-worktrees, cleanup-agreed (to remove
      worktrees), cleanup-hour (it is time to see what is due), projects-found
      (all kept but lantern), github-NUMBER (one of the list),
      github-merge|comment|close|checkout|issue|pull (what its buttons open),
      github-publish|public|squash|point (what is chosen there),
      welcome-SECONDS (the introduction, at that moment
      of its step), welcome-turn-SECONDS (becoming the one for developers, or back)
      menu:COMMAND  as from the menu bar, if it is offered;  size:WxH
      pick:TITLE  from the context menu a right click opened
      window:N  goes on in another window, window:new in a new one;
      window:hand at the end, for a picture of the tab that is pulled out
      cmd-click:X,Y  shift-click:X,Y
      random:SEED,COUNT[,room]  so many things someone could do;  undoall  redoall
  --steps FILE               the steps in a file, on lines that begin with do
  --git                      with real repositories, whose GitHub is a folder
  --hub STATE                also with pull requests and issues; see scripts/snap.sh
  --check                    after each step, look whether all is as it has to
                             be; says BROKEN and ends with 4 if it is not
Found --compare BEFORE AFTER   two pictures, or two folders of them:
  how much of each is different; it ends with 1 if anything is";

fn parse() -> Result<Shot, String> {
    let mut shot = Shot {
        out: PathBuf::new(),
        size: Size::default(),
        scale: 2.,
        folder: home(),
        page: None,
        themes: vec![0],
        modes: vec![false],
        view: 1,
        steps: vec![],
        git: false,
        check: false,
        sheet: 0,
        settings: None,
        time: 0,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--out" => shot.out = value()?.into(),
            "--theme" => {
                let names = value()?;
                shot.themes = if names == "all" {
                    theme::listed().map(|t| t.0).collect()
                } else {
                    let find = |n: &str| theme::index(n).ok_or(format!("no theme {n}"));
                    names.split(',').map(find).collect::<Result<_, _>>()?
                }
            }
            "--dark" => shot.modes = vec![true],
            "--light" => shot.modes = vec![false],
            "--both" => shot.modes = vec![false, true],
            "--contrast" => CONTRAST.store(true, std::sync::atomic::Ordering::Relaxed),
            "--size" => {
                let text = value()?;
                let (x, y) = text.split_once('x').ok_or("--size WxH")?;
                let side = |s: &str| s.parse::<f32>().map_err(|e| e.to_string());
                shot.size = size(px(side(x)?), px(side(y)?))
            }
            "--scale" => shot.scale = value()?.parse().map_err(|_| "--scale N")?,
            "--folder" => shot.folder = value()?.into(),
            "--view" => {
                shot.view = match value()?.as_str() {
                    "icons" => 0,
                    "list" => 1,
                    "columns" => 2,
                    other => return Err(format!("no view {other}")),
                }
            }
            "--page" => shot.page = Some(value()?.leak()),
            "--settings" => shot.settings = Some(value()?),
            "--sheet" => shot.sheet = value()?.parse().map_err(|_| "--sheet N")?,
            "--time" => shot.time = value()?.parse().map_err(|_| "--time N")?,
            "--do" => shot.steps.push(value()?),
            "--steps" => {
                let text = std::fs::read_to_string(value()?).map_err(|e| e.to_string())?;
                let steps = text.lines().filter_map(|l| l.strip_prefix("do "));
                shot.steps.extend(steps.map(str::to_owned))
            }
            "--check" => shot.check = true,
            "--git" => shot.git = true,
            _ => return Err(format!("unknown {flag}\n{HELP}")),
        }
    }
    if shot.out.as_os_str().is_empty() {
        return Err(HELP.into());
    }
    if shot.size.width == px(0.) {
        shot.size = match shot.page {
            Some(page) if page.ends_with(":find") => intro::ALONE.map(px),
            Some(page) if page.starts_with(intro::PAGE) => intro::SIZE.map(px),
            Some(page) if page.starts_with(menubar_panel::PAGE) => {
                size(px(menubar_panel::WIDTH + 2. * AROUND), px(480.))
            }
            Some(_) => size(px(620.), px(520.)),
            None => size(px(1080.), px(660.)),
        }
    }
    Ok(shot)
}

/// The part of the picture that is not the same, by more than rounding.
fn difference(before: &Path, after: &Path) -> Result<f32, String> {
    let open = |p: &Path| {
        let picture = image::open(p).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok::<_, String>(picture.into_rgba8())
    };
    let (a, b) = (open(before)?, open(after)?);
    if a.dimensions() != b.dimensions() {
        return Ok(1.);
    }
    let differs = |(a, b): (&Pixel<u8>, &Pixel<u8>)| (0..3).any(|c| a[c].abs_diff(b[c]) > 3);
    let count = a.pixels().zip(b.pixels()).filter(|p| differs(*p)).count();
    Ok(count as f32 / (a.width() * a.height()) as f32)
}
fn compare(before: &Path, after: &Path) -> i32 {
    let mut pairs = vec![(before.to_owned(), after.to_owned())];
    if before.is_dir() {
        let files = std::fs::read_dir(before).into_iter().flatten().flatten();
        pairs = files
            .map(|f| (f.path(), after.join(f.file_name())))
            .filter(|(from, _)| from.extension().is_some_and(|e| e == "png"))
            .collect();
        pairs.sort()
    }
    let mut code = 0;
    for (from, to) in pairs {
        let file = name(&to);
        match difference(&from, &to) {
            Ok(0.) => println!("same      {file}"),
            Ok(part) => {
                code = 1;
                println!("{:7.3} %  {file}", part * 100.)
            }
            Err(e) => {
                code = 1;
                println!("missing   {file} ({e})")
            }
        }
    }
    code
}

pub fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [flag, before, after] = &args[..]
        && flag == "--compare"
    {
        std::process::exit(compare(before.as_ref(), after.as_ref()))
    }
    let shot = match parse() {
        Ok(shot) => shot,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2)
        }
    };
    // Everything is written below these, never in the real ones.
    assert!(
        std::env::var_os("FOUND_DATA").is_some(),
        "FOUND_DATA has to say where settings go; use scripts/snap.sh"
    );
    locale::init();
    let mut all = vec![];
    for &id in &shot.themes {
        for &dark in &shot.modes {
            DARK.set(dark);
            theme::reset_cache();
            let picture = take(&shot, id, dark);
            let name = theme::all().nth(id).map_or("", |t| t.name);
            if shot.sheet == 0 && shot.themes.len() * shot.modes.len() > 1 {
                let stem = shot.out.file_stem().unwrap_or_default().to_string_lossy();
                let mode = if dark { "dark" } else { "light" };
                let file = shot.out.with_file_name(format!("{stem}-{name}-{mode}.png"));
                save(&picture, &file)
            } else {
                all.push(picture)
            }
        }
    }
    if let [one] = &all[..] {
        save(one, &shot.out)
    } else if let Some(first) = all.first() {
        let (w, h) = first.dimensions();
        let gap = 24;
        let across = shot.sheet.max(1) as u32;
        let down = (all.len() as u32).div_ceil(across);
        let mut sheet = RgbaImage::from_pixel(
            across * (w + gap) + gap,
            down * (h + gap) + gap,
            Pixel([128, 128, 132, 255]),
        );
        for (i, picture) in all.iter().enumerate() {
            let (x, y) = (i as u32 % across, i as u32 / across);
            let place = (gap + x * (w + gap), gap + y * (h + gap));
            image::imageops::replace(&mut sheet, picture, place.0.into(), place.1.into());
        }
        save(&sheet, &shot.out)
    }
    // Threads of macOS may still be busy; nothing of theirs matters now.
    std::process::exit(0)
}
fn save(picture: &RgbaImage, file: &Path) {
    if file == Path::new("-") {
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match picture.save(file) {
        Ok(()) => println!("{}", file.display()),
        Err(e) => {
            eprintln!("{}: {e}", file.display());
            std::process::exit(1)
        }
    }
}

fn settings(shot: &Shot, theme: usize) -> Settings {
    let mut plain = Settings::default();
    plain.welcome = None;
    (plain.still, plain.no_updates, plain.no_restore) = (true, true, true);
    let mut json = serde_json::to_value(plain).unwrap();
    if let Some(more) = &shot.settings {
        // The home is another one each time.
        let more = more.replace("\"~/", &format!("\"{}/", home().display()));
        let more: serde_json::Value = serde_json::from_str(&more).expect("--settings is not JSON");
        merge(&mut json, more)
    }
    let mut settings: Settings = serde_json::from_value(json).expect("--settings does not fit");
    settings.theme = theme;
    settings.base.mode = shot.view;
    settings.normalize();
    settings
}
fn merge(into: &mut serde_json::Value, from: serde_json::Value) {
    match (into, from) {
        (serde_json::Value::Object(into), serde_json::Value::Object(from)) => {
            for (key, value) in from {
                merge(into.entry(key).or_insert(serde_json::Value::Null), value)
            }
        }
        (into, from) => *into = from,
    }
}

fn take(shot: &Shot, id: usize, dark: bool) -> RgbaImage {
    let text = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(
        text,
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    cx.allow_parking();
    let checks = shot.check.then(random::Checks::new);
    let settings = settings(shot, id);
    cx.update(|cx| {
        input::bind(cx);
        cx.set_global(session::Shelf::default());
        cx.set_global(session::Windows::default());
        cx.set_global(jobs::Jobs::default());
        cx.set_global(run::Runs::default());
        cx.set_global(update::Updates::default());
        cx.set_global(settings);
        if shot.git {
            projects::init_git(cx)
        } else {
            projects::init_empty(cx)
        }
        menu::install(cx);
        cx.on_window_closed(|cx, id| session::Windows::close(id, cx))
            .detach();
        routines::start(cx);
    });
    let alone = shot.page.is_some_and(|p| p.ends_with(":find"));
    let (page, step) = match shot.page.map(|p| p.split_once(':').unwrap_or((p, ""))) {
        Some((page, step)) => (Some(page), step.parse::<usize>().ok()),
        None => (None, None),
    };
    let bar = page == Some(menubar_panel::PAGE);
    let part = shot.page.and_then(|p| p.split_once(':')).map_or("", |p| p.1);
    let around = if bar { AROUND } else { 0. };
    let room = f32::from(shot.size.height) - 2. * around;
    let folder = shot.folder.clone();
    let mut inside = None;
    let start = Instant::now();
    let window = cx
        .open_window(shot.size, |w, cx| {
            let window = cx.new(|cx| {
                let tabs = Tabs::new(folder);
                if page.is_none() {
                    return Browser::new(tabs, w, cx);
                }
                let mut app = Browser::with_page(tabs, page, w, cx);
                app.intro_dress();
                if let Some(step) = step {
                    app.intro_to(step, cx)
                }
                if alone {
                    app.intro_alone(cx)
                }
                if bar {
                    app.bar_pictured(part, room, cx)
                }
                app
            });
            inside = Some(window.clone());
            cx.new(|_| Desktop { window, dark, around })
        })
        .expect("no window");
    let any = window.into();
    cx.simulate_window_scale_factor_change(any, shot.scale);
    let app = inside.unwrap();
    let mut stage = Stage {
        scale: shot.scale,
        held: Modifiers::default(),
        cx,
        any,
        app,
    };
    if shot.time > 0 {
        stage.draw();
        let ms = start.elapsed().as_secs_f32() * 1000.;
        println!("opened and drawn: {ms:.1} ms")
    }
    stage.settle(400);
    if let Some(checks) = checks {
        stage.keep_to(checks, &shot.steps);
        // The window of the picture can be closed by now.
        std::process::exit(0)
    }
    let steps: &[String] = if shot.check { &[] } else { &shot.steps };
    for (n, step) in steps.iter().enumerate() {
        stage.act(step.strip_prefix('+').unwrap_or(step));
        if step != "+now" && !steps.get(n + 1).is_some_and(|s| s.starts_with('+')) {
            stage.settle(120);
        }
    }
    // Icons and previews come from threads of macOS.
    let moving = steps.last().is_some_and(|s| s == "+now");
    for _ in 0..if moving { 0 } else { 6 } {
        std::thread::sleep(Duration::from_millis(25));
        stage.settle(60);
    }
    if shot.time > 0 {
        let mut all: Vec<_> = (0..shot.time)
            .map(|_| {
                let start = Instant::now();
                stage.draw();
                start.elapsed().as_secs_f32() * 1000.
            })
            .collect();
        all.sort_by(f32::total_cmp);
        let at = |part: f32| all[((all.len() - 1) as f32 * part) as usize];
        println!("frame: {:.2} ms, slowest tenth {:.2} ms", at(0.5), at(0.9))
    }
    let picture = stage.cx.capture_screenshot(stage.any).expect("no picture");
    let lights = match page {
        None => Some(stage.cx.read_entity(&stage.app, |app, _| app.lights)),
        Some(menubar_panel::PAGE) => None,
        Some(intro::PAGE) => Some(point(px(14.), px(14.))),
        Some(_) => Some(point(px(12.), px(10.))),
    };
    finish(picture, shot.scale, lights)
}
struct Stage {
    scale: f32,
    /// Keys that are down during a click.
    held: Modifiers,
    // Before the context, which wants every entity back when it goes.
    app: Entity<Browser>,
    any: AnyWindowHandle,
    cx: HeadlessAppContext,
}
impl Stage {
    fn with(&mut self, f: impl FnOnce(&mut Browser, &mut Window, &mut Cx)) {
        let app = self.app.clone();
        self.cx
            .update_window(self.any, |_, w, cx| app.update(cx, |app, cx| f(app, w, cx)))
            .expect("the window closed")
    }
    /// Draw, let everything that was asked for arrive, and draw again.
    fn settle(&mut self, ms: u64) {
        for _ in 0..3 {
            self.draw();
            self.cx.run_until_parked();
            self.cx.advance_clock(Duration::from_millis(ms / 3 + 1));
            self.cx.run_until_parked();
        }
        self.draw()
    }
    fn draw(&mut self) {
        self.keep_window();
        let any = self.any;
        self.cx
            .update_window(any, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            })
            .expect("the window closed");
    }
    fn event(&mut self, event: PlatformInput) {
        let any = self.any;
        let sent = self
            .cx
            .update_window(any, |_, w, cx| w.dispatch_event(event, cx));
        sent.expect("the window closed");
        self.cx.run_until_parked();
        self.draw()
    }
    fn point_to(&mut self, at: Point<Pixels>, pressed: Option<MouseButton>) {
        self.event(PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            pressed_button: pressed,
            ..Default::default()
        }))
    }
    fn press(&mut self, at: Point<Pixels>, button: MouseButton, count: usize) {
        self.event(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: at,
            click_count: count,
            modifiers: self.held,
            first_mouse: false,
        }))
    }
    fn release(&mut self, at: Point<Pixels>, button: MouseButton, count: usize) {
        self.event(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: at,
            click_count: count,
            modifiers: self.held,
        }))
    }
    fn keys(&mut self, key: &str) {
        let key: &'static str = key.to_owned().leak();
        let stroke = Keystroke::parse(key).unwrap_or_else(|e| panic!("{key}: {e}"));
        self.stroke(stroke)
    }
    fn stroke(&mut self, stroke: Keystroke) {
        if matches!(stroke.key.as_str(), "enter" | "tab") {
            // These are never text on macOS, but would be here.
            return self.event(PlatformInput::KeyDown(KeyDownEvent {
                keystroke: stroke,
                is_held: false,
                prefer_character_input: false,
            }));
        }
        let any = self.any;
        self.cx
            .update_window(any, |_, w, cx| w.dispatch_keystroke(stroke, cx))
            .expect("the window closed");
        self.cx.run_until_parked();
        self.draw()
    }
    fn act(&mut self, step: &str) {
        let (what, rest) = step.split_once(':').unwrap_or((step, ""));
        let numbers: Vec<f32> = rest
            .split(',')
            .filter_map(|n| n.trim().parse().ok())
            .collect();
        let at = |i: usize| match numbers.get(i..i + 2) {
            Some(&[x, y]) => point(px(x), px(y)),
            _ => panic!("{step}: needs places as X,Y"),
        };
        match what {
            "run" => {
                let cmd: &'static str = rest.to_owned().leak();
                self.with(|app, w, cx| app.run(cmd, w, cx))
            }
            // As from the menu bar: only if it is offered there now.
            "menu" => {
                let cmd = menu::entries().find(|e| e.cmd == rest);
                let cmd = cmd.unwrap_or_else(|| panic!("{step}: no menu has it")).cmd;
                self.with(|app, w, cx| app.dispatch(&menu::Run(cmd), w, cx))
            }
            "pick" => {
                let menu = MENU.take();
                let line = menu.titles.iter().position(|t| t == rest);
                match line.zip(menu.answer) {
                    Some((n, answer)) => drop(answer.try_send(menu.ids[n])),
                    None => println!("  (no menu with {rest:?})"),
                }
            }
            "size" => {
                let (x, y) = rest.split_once('x').unwrap_or_default();
                let side = |s: &str| px(s.parse().expect("size:WxH"));
                let to = size(side(x), side(y));
                let any = self.any;
                let done = self.cx.update_window(any, |_, w, cx| {
                    w.resize(to);
                    w.bounds_changed(cx)
                });
                done.expect("the window closed")
            }
            "window" if rest == "hand" => {
                let all = self.cx.update(|cx| cx.windows());
                let hand = all.into_iter().find(|w| w.downcast::<tear::Ghost>().is_some());
                self.any = hand.expect("no tab in hand")
            }
            "window" => self.turn_to(rest.parse().ok()),
            "key" => rest.split(' ').for_each(|k| self.keys(k)),
            "type" => {
                for c in rest.chars() {
                    let key = if c == ' ' {
                        "space".into()
                    } else {
                        c.to_string()
                    };
                    self.stroke(Keystroke {
                        modifiers: Modifiers::default(),
                        key,
                        key_char: Some(c.to_string()),
                    })
                }
            }
            "now" => {}
            "move" => self.point_to(at(0), None),
            // On with what `hold` has in hand, and the end of that.
            "pull" => self.point_to(at(0), Some(MouseButton::Left)),
            "drop" => self.release(at(0), MouseButton::Left, 1),
            "click" | "right" | "double" | "cmd-click" | "shift-click" => {
                self.held = match what {
                    "cmd-click" => Modifiers::command(),
                    "shift-click" => Modifiers::shift(),
                    _ => Modifiers::default(),
                };
                let button = if what == "right" {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
                self.point_to(at(0), None);
                for n in 1..=1 + usize::from(what == "double") {
                    self.press(at(0), button, n);
                    self.release(at(0), button, n)
                }
                self.held = Modifiers::default()
            }
            "drag" | "hold" => {
                let (from, to) = (at(0), at(2));
                self.point_to(from, None);
                self.press(from, MouseButton::Left, 1);
                for part in 1..=6 {
                    let way = (to - from) * (part as f32 / 6.);
                    self.point_to(from + way, Some(MouseButton::Left))
                }
                if what == "drag" {
                    self.release(to, MouseButton::Left, 1)
                }
            }
            "select" => {
                let names: Vec<_> = rest.split(',').collect();
                self.with(|app, _, cx| {
                    let p = app.current();
                    let found = p.rows.iter().enumerate();
                    let found: Vec<_> = found
                        .filter(|(_, e)| names.iter().any(|n| *n == &*e.name))
                        .map(|(i, e)| (i, e.path.clone()))
                        .collect();
                    assert!(!found.is_empty(), "{rest}: not in this folder");
                    p.cursor = Some(found[0].0);
                    p.anchor = p.cursor;
                    p.selected = found
                        .into_iter()
                        .map(|(_, path)| path)
                        .collect::<HashSet<_>>()
                        .into();
                    app.follow(cx);
                    cx.notify()
                })
            }
            "keep" => {
                let files = rest.split(',').map(|p| home().join(p)).collect();
                self.with(|_, _, cx| session::keep_dropped(files, cx))
            }
            // As if chosen in the panel of the system, which is not there.
            "add" => {
                let to = home().join(rest);
                self.with(|app, _, cx| app.add_projects(vec![to], cx))
            }
            "go" => {
                let to = home().join(rest);
                self.with(|app, _, cx| app.go(to, cx))
            }
            "wheel" => {
                self.point_to(at(0), None);
                let across = numbers.get(3).copied().unwrap_or_default();
                let delta = ScrollDelta::Pixels(point(px(across), px(numbers[2])));
                self.event(PlatformInput::Scroll(ScrollEvent {
                    position: at(0),
                    delta,
                    ..Default::default()
                }))
            }
            "tell" => println!("{rest}: {}", self.told()),
            "expect" => {
                let told = self.told();
                let (text, wanted) = rest.strip_prefix('!').map_or((rest, true), |t| (t, false));
                if told.contains(text) != wanted {
                    println!("NOT {rest}: {told}");
                    std::process::exit(3)
                }
            }
            // Whether the menus let one do this now.
            "offered" => {
                let (cmd, wanted) = rest.strip_prefix('!').map_or((rest, true), |t| (t, false));
                if self.app.read_with(&self.cx, |app, _| app.enabled(cmd)) != wanted {
                    println!("NOT offered:{rest}: {}", self.told());
                    std::process::exit(3)
                }
            }
            "files" => {
                let inside = std::fs::read_dir(home().join(rest)).into_iter().flatten();
                let mut all: Vec<_> = inside.flatten().map(|f| name(&f.path())).collect();
                all.sort();
                println!("  {rest}/ {all:?}")
            }
            // As another app would, with something in it.
            "save" => {
                let path = home().join(rest);
                assert!(
                    outside([path.as_path()]).is_none(),
                    "{step}: not in the home"
                );
                std::fs::write(path, rest).expect("save:FILE")
            }
            "clip" => {
                let text = rest.replace("\\n", "\n");
                self.with(|app, _, cx| app.copied_elsewhere(text, cx))
            }
            "show" => self.with(|app, w, cx| pretend(app, rest, w, cx)),
            "wait" => {
                let ms = numbers.first().copied().unwrap_or(100.) as u64;
                std::thread::sleep(Duration::from_millis(ms));
                self.settle(ms)
            }
            _ => panic!("unknown step {step}\n{HELP}"),
        }
    }
}

impl Stage {
    /// Do the steps, each followed by a look at what always has to be true.
    fn keep_to(&mut self, mut checks: random::Checks, steps: &[String]) {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            PANICKED.store(true, Relaxed);
            before(info)
        }));
        for (n, step) in steps.iter().enumerate() {
            let wait = !steps.get(n + 1).is_some_and(|s| s.starts_with('+'));
            let done = match step.strip_prefix("random:") {
                Some(what) => self.roam(what, &mut checks),
                None => self.checked(step, wait, &mut checks),
            };
            if let Err(why) = done {
                println!("BROKEN {why}\n  {}", self.told());
                std::process::exit(4)
            }
        }
    }
    /// All that matters of the state, a line for each pane.
    fn told(&mut self) -> String {
        let mut out = String::new();
        self.with(|app, w, cx| out = told(app, w, cx));
        out
    }
}
fn told(app: &Browser, w: &Window, cx: &App) -> String {
    let field = [&app.input, &app.other].into_iter();
    let field = field
        .chain(app.projects.github.fields())
        .enumerate()
        .find(|(_, f)| f.focus_handle(cx).is_focused(w));
    let keys = match field {
        Some((n, f)) => format!("field {n} {:?}", &*f.read(cx).content),
        None if app.focus.is_focused(w) => "files".into(),
        None => "nothing".into(),
    };
    let said = app.message.as_ref().map(|m| &*m.0).unwrap_or_default();
    let undo = if app.offers_undo(cx) {
        " with undo"
    } else {
        ""
    };
    let theme = theme::all().nth(app.settings.worn()).map_or("", |t| t.name);
    let trouble = if app.panel == "Error" {
        &*app.trouble.0
    } else {
        ""
    };
    let mut lines = vec![format!(
        "panel {:?} {trouble} keys {keys} says {said:?}{undo} tab {}/{} shelf {} typed {:?} theme {theme} info {} compare {} preview {} sidebar {} inspector {}",
        app.panel,
        app.tabs.index + 1,
        app.tabs.open.len(),
        app.shelf,
        app.typed_text(),
        app.inspector,
        app.compare.on,
        previewing(),
        app.side_open > 0.,
        app.info_open > 0.,
    )];
    lines.extend(routines::offered(cx));
    let marked = app.marked();
    if !marked.is_empty() {
        let names = marked.iter().map(|side| match side {
            customize::Side::Place(p) | customize::Side::Tree(p) => named(p).display().to_string(),
            customize::Side::Project(p) => format!("project {}", named(p).display()),
        });
        let names: Vec<_> = names.collect();
        lines.push(format!("  marked {}", names.join(", ")))
    }
    if app.page == Some(intro::PAGE) {
        lines.push(app.intro.told())
    }
    let git = cx.global::<session::Windows>().git.len();
    if git > 0 {
        let own = if app.is_about_git() { ", in one" } else { "" };
        lines.push(format!("git windows {git}{own}"))
    }
    if app.panel == projects::merge::PANEL {
        lines.push(format!("merge {}", app.projects.merge.told()))
    }
    if app.panel == projects::clean::PANEL {
        lines.push(projects::clean::trees::told(cx))
    }
    if app.page == Some(menubar_panel::PAGE) {
        lines.push(app.bar_told(cx))
    }
    let text = cx.read_from_clipboard().and_then(|c| c.text());
    if let Some(text) = text.filter(|_| app.clip.files == 0) {
        lines.push(format!("clipboard {text:?}"))
    } else if app.clip.files > 0 {
        lines.push(format!("clipboard {} files", app.clip.files))
    }
    for (i, p) in app.panes.iter().enumerate() {
        let top = |s: &UniformListScrollHandle| f32::from(s.0.borrow().base_handle.offset().y);
        let mut chosen: Vec<_> = p.selected.iter().map(|p| named(p)).collect();
        chosen.sort();
        chosen.truncate(12);
        let cursor = p.cursor.and_then(|j| p.rows.get(j)).map(|e| &*e.name);
        lines.push(format!(
            "{} {:?} of {} at {} chosen {} {chosen:?} cursor {:?} query {:?} columns {:?}",
            if app.active == i { "*" } else { " " },
            named(p.path()),
            p.rows.len(),
            top(&p.scroll),
            p.selected.len(),
            cursor.unwrap_or_default(),
            p.query,
            p.before.iter().map(|l| top(&l.scroll)).collect::<Vec<_>>(),
        ));
        if p.opts.mode == 1 {
            let fields = p.fields.iter().map(|(f, w)| format!("{} {w}", settings::title(*f)));
            let fields: Vec<_> = fields.collect();
            let sort = p.sorted_by().map(|(by, up)| (settings::title(by), up));
            let side = [p.sideways.offset().x, p.sideways.max_offset().x];
            let side = side.map(|x| f32::from(x).abs());
            let side = format!("side {:.0} of {:.0}", side[0], side[1]);
            let names = format!("name {:.0} spare {:.0}", p.named, p.spare);
            lines.push(format!("  shows {} by {sort:?} {side} {names}", fields.join(", ")))
        }
        if p.find.projects {
            let rows: Vec<_> = p.rows.iter().take(12).map(|e| &*e.name).collect();
            lines.push(format!("  projects {}", rows.join(" ")));
            lines.push(format!("  counts in words {}", app.counts_in_words(i, w)))
        }
        lines.extend(app.details[i].preview_told(cx));
        lines.extend(app.map_told(i));
        lines.extend(app.github_told(i))
    }
    lines.join("\n  ")
}

/// States that take a slow disk, a broken one or a new release to see.
fn pretend(app: &mut Browser, what: &str, w: &mut Window, cx: &mut Cx) {
    let inside = |name: &str| home().join("Projects/orbit").join(name);
    match what {
        "routines" => routines::pretend(cx),
        "progress" | "done" => {
            let id = app.window_id;
            cx.global_mut::<jobs::Jobs>().pretend(id, what == "done")
        }
        "trouble" => {
            let file = inside("orbit-0.4.1.dmg");
            let work = operations::Work::Compress(vec![file.clone()]);
            app.report(&work, vec![(file, platform::error(28))], true)
        }
        "many" => {
            let names = ["assets", "docs", "scripts", "src", "tests"];
            let more = (1..=12).map(|n| format!("render-{n:03}.png"));
            let all = names.map(str::to_owned).into_iter().chain(more);
            let errors: Vec<_> = all.map(|n| (inside(&n), platform::error(13))).collect();
            let more = (0..20).map(|n| inside(&n.to_string())).collect();
            app.report(&operations::Work::Trash(more), errors, true)
        }
        "projects-found" => {
            let mut search = projects::find::Search::default();
            projects::find::look_through(&home(), &[], |news| {
                if let projects::find::News::Found(one) = news {
                    search.found.push(one)
                }
                true
            });
            search.toggle(&inside("../lantern/.git").canonicalize().expect("--git"));
            projects::find::keep(search, cx)
        }
        _ if let Some(at) = what.strip_prefix("welcome-turn-") => {
            app.intro.held = at.parse().ok();
            app.intro_turn(!app.settings.developer, cx)
        }
        _ if let Some(at) = what.strip_prefix("welcome-") => app.intro.held = at.parse().ok(),
        _ if let Some(what) = what.strip_prefix("github-") => app.pretend_github(what, w, cx),
        _ if let Some(what) = what.strip_prefix("cleanup-") => projects::clean::pretend(what, cx),
        _ => {
            update::pretend(what, cx);
            if what != "card" {
                app.panel = update::PANEL
            }
        }
    }
    cx.notify()
}
/// Add the buttons that macOS draws itself.
fn finish(mut picture: RgbaImage, scale: f32, lights: Option<Point<Pixels>>) -> RgbaImage {
    let buttons = [
        (0., [255., 95., 87.]),
        (20., [254., 188., 46.]),
        (40., [40., 200., 64.]),
    ];
    let buttons = lights.into_iter().flat_map(|at| buttons.map(|b| (at, b)));
    for (lights, (offset, color)) in buttons {
        let x = (f32::from(lights.x) + 7. + offset) * scale;
        let y = (f32::from(lights.y) + 7.) * scale;
        let reach = (7. * scale).ceil();
        for py in (y - reach).max(0.) as u32..(y + reach) as u32 {
            for px in (x - reach).max(0.) as u32..(x + reach) as u32 {
                let Some(pixel) = picture.get_pixel_mut_checked(px, py) else {
                    continue;
                };
                let away = (px as f32 + 0.5 - x).hypot(py as f32 + 0.5 - y);
                let cover = (6. * scale - away + 0.5).clamp(0., 1.);
                for c in 0..3 {
                    pixel[c] = (pixel[c] as f32 * (1. - cover) + color[c] * cover) as u8
                }
            }
        }
    }
    for pixel in picture.pixels_mut() {
        pixel[3] = 255
    }
    picture
}
