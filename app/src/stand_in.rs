//! Found in the place of Finder, as far as macOS lets an app go. No switch of
//! the system does that, so there are a few, and each is one that anybody can
//! turn off again: which app shows files for the others, which one opens
//! archives, what happens to the windows Finder opens, and Found being there
//! from the login on.
use super::*;
use platform::{
    extra::{self, Wish},
    finder::{self, Arrival, Consent, Place},
    role::{self, Login},
};
use std::{
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

/// One of the things Found can do instead of Finder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The windows Finder opens.
    Windows,
    /// "Show in Finder" of other apps.
    Files,
    Archives,
    Login,
    MenuBar,
}
pub const ALL: [Part; 5] = [
    Part::Windows,
    Part::Files,
    Part::Archives,
    Part::Login,
    Part::MenuBar,
];
impl Part {
    pub fn id(self) -> &'static str {
        match self {
            Self::Files => "stand-in-files",
            Self::Windows => "stand-in-windows",
            Self::Archives => "stand-in-archives",
            Self::Login => "stand-in-login",
            Self::MenuBar => "stand-in-menu-bar",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Windows => "Redirect Finder to Found",
            Self::Files => "“Show in Finder” opens Found",
            Self::Archives => "Open .zip, .tar and .rar files",
            Self::Login => "Open Found at login",
            Self::MenuBar => "Keep Found in the menu bar",
        }
    }
    /// How it works and what to expect.
    pub fn note(self) -> &'static str {
        match self {
            Self::Windows => {
                "Click Finder in the Dock or open a folder on the desktop: Finder opens its window for a moment, then Found closes it and shows the same folder. Hold ⌥ to stay in Finder. It works while Found is running, and macOS asks once whether Found may control Finder."
            }
            Self::Files => {
                "When another app offers to show a file in Finder, Found opens with that file selected. The menu of the other app still says Finder."
            }
            Self::Archives => {
                "Double-click one anywhere, and Found opens it like a folder. macOS may ask you to confirm each type."
            }
            Self::Login => {
                "Found starts with your Mac without opening a window, so it’s ready to take over from Finder."
            }
            Self::MenuBar => {
                "A white icon at the top of the screen. While Found has no windows open it’s only there, not in the Dock. Open a window and it’s back in the Dock."
            }
        }
    }
}
/// What macOS said the last time it was asked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    pub files: bool,
    pub archives: bool,
    pub login: Login,
    pub consent: Consent,
}
impl Facts {
    /// Asks macOS, which can take a moment.
    fn read() -> Self {
        let own = |kind: &&str| role::app_for(kind).is_some_and(|app| role::is_own(&app));
        Self {
            files: role::shows_files(),
            archives: role::ARCHIVES.iter().all(own),
            login: role::login(),
            consent: finder::consent(false),
        }
    }
}
pub struct StandIn {
    pub facts: Facts,
    /// What was asked for and is not settled: macOS may be asking about it.
    pending: Vec<(Part, bool)>,
    tell: async_channel::Sender<Arrival>,
    in_dock: bool,
}
impl Global for StandIn {}

/// Whether archives come to Found from everywhere, so that it has to know which
/// other app unpacks them.
static OWNS_ARCHIVES: AtomicBool = AtomicBool::new(false);
/// Under this the app that showed files for the others is remembered.
const VIEWER: &str = "viewer";
/// The apps that did before, by the kind of archive.
static UNPACKERS: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

pub fn is_on(part: Part, cx: &App) -> bool {
    let here = cx.global::<StandIn>();
    if let Some((_, on)) = here.pending.iter().rev().find(|(p, _)| *p == part) {
        return *on;
    }
    let settings = cx.global::<Settings>();
    match part {
        Part::Files => here.facts.files,
        Part::Windows => settings.redirect,
        Part::Archives => here.facts.archives,
        Part::Login => here.facts.login == Login::On,
        Part::MenuBar => settings.menu_bar,
    }
}
pub fn is_whole(cx: &App) -> bool {
    ALL.into_iter().all(|part| is_on(part, cx))
}
pub fn is_any(cx: &App) -> bool {
    ALL.into_iter().any(|part| is_on(part, cx))
}
/// Something that keeps a part from working although it is on, and where that
/// can be changed.
pub fn trouble(part: Part, cx: &App) -> Option<&'static str> {
    let here = cx.global::<StandIn>();
    if !here.pending.is_empty() {
        return None;
    }
    match part {
        Part::Windows if is_on(part, cx) && here.facts.consent == Consent::Refused => Some(
            "macOS doesn’t let Found control Finder. Turn on Finder under Found in Privacy & Security > Automation.",
        ),
        Part::Login if here.facts.login == Login::Refused => {
            Some("Found is turned off in System Settings > General > Login Items.")
        }
        _ => None,
    }
}
pub fn repair(part: Part) {
    match part {
        Part::Login => role::login_settings(),
        _ => platform::visit(
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation",
        ),
    }
}

/// Once, with the settings already there. `quiet` if macOS opened Found with the
/// session and no window comes by itself.
pub fn start(quiet: bool, cx: &mut App) {
    let (tell, arrivals) = async_channel::unbounded();
    let (wish, wishes) = async_channel::unbounded();
    let here = StandIn {
        facts: Facts::default(),
        pending: vec![],
        tell,
        in_dock: !quiet,
    };
    cx.set_global(here);
    if cfg!(feature = "snapshots") {
        return;
    }
    extra::serve(wish);
    settle(cx);
    if quiet {
        settle_dock(cx)
    }
    cx.spawn(async move |cx| {
        while let Ok(arrival) = arrivals.recv().await {
            cx.update(|cx| arrive(arrival, cx))
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(wish) = wishes.recv().await {
            cx.update(|cx| grant(wish, cx))
        }
    })
    .detach();
    // Anything with a window belongs in the Dock.
    cx.observe_new::<Browser>(|_, _, cx| cx.defer(|cx| show_in_dock(true, cx)))
        .detach();
    look(cx)
}
/// What the settings say holds from now on.
fn settle(cx: &mut App) {
    let settings = cx.global::<Settings>();
    let (redirect, menu_bar) = (settings.redirect, settings.menu_bar);
    *held(&UNPACKERS) = Some(settings.former_apps.clone());
    finder::follow(redirect, &cx.global::<StandIn>().tell);
    extra::show_item(menu_bar)
}
/// Without a window Found can be in the menu bar only.
pub fn settle_dock(cx: &mut App) {
    if cx.has_global::<StandIn>() {
        let menu_bar = cx.global::<Settings>().menu_bar;
        show_in_dock(!menu_bar || !cx.windows().is_empty(), cx)
    }
}
fn show_in_dock(on: bool, cx: &mut App) {
    let here = cx.global_mut::<StandIn>();
    if cfg!(feature = "snapshots") || std::mem::replace(&mut here.in_dock, on) == on {
        return;
    }
    cx.set_activation_policy(if on {
        ActivationPolicy::Regular
    } else {
        ActivationPolicy::Accessory
    });
    if on && !cx.windows().is_empty() {
        // Only an app that comes to the front gets its menus back.
        cx.activate(true)
    } else if !on {
        // Whatever was in front before is again.
        cx.hide()
    }
}
/// macOS opened Found with the session: nobody wants to see it yet.
pub fn begin_quietly(cx: &mut App) {
    cx.set_activation_policy(ActivationPolicy::Accessory)
}

/// Ask macOS how things are, and tell every window that shows it.
pub fn look(cx: &mut App) {
    let facts = cx.background_executor().spawn(async { Facts::read() });
    cx.spawn(async move |cx| {
        let facts = facts.await;
        cx.update(|cx| learn(facts, cx))
    })
    .detach()
}
fn learn(facts: Facts, cx: &mut App) {
    OWNS_ARCHIVES.store(facts.archives, Relaxed);
    if cx.global::<StandIn>().facts != facts {
        cx.global_mut::<StandIn>().facts = facts;
        cx.refresh_windows()
    }
}
/// Turn some of it on or off. Whatever macOS wants to ask about comes one after
/// the other.
pub fn set(parts: &[Part], on: bool, cx: &mut App) {
    let parts: Vec<_> = parts
        .iter()
        .copied()
        .filter(|part| is_on(*part, cx) != on)
        .collect();
    if parts.is_empty() {
        return;
    }
    let settings = cx.global_mut::<Settings>();
    for part in &parts {
        match part {
            Part::Windows => settings.redirect = on,
            Part::MenuBar => settings.menu_bar = on,
            _ => {}
        }
    }
    settings.store();
    settle(cx);
    settle_dock(cx);
    let here = cx.global_mut::<StandIn>();
    here.pending.extend(parts.iter().map(|part| (*part, on)));
    cx.refresh_windows();
    let former = cx.global::<Settings>().former_apps.clone();
    let run = cx.background_executor().spawn(async move {
        let mut apps = HashMap::new();
        if parts.contains(&Part::Files) {
            if on && let Some(other) = role::other_viewer() {
                apps.insert(VIEWER.to_owned(), other.into());
            }
            let other = former.get(VIEWER).and_then(|other| other.to_str());
            role::show_files(on, other)
        }
        if parts.contains(&Part::Login) {
            role::set_login(on)
        }
        if on && parts.contains(&Part::Windows) {
            finder::consent(true);
        }
        if parts.contains(&Part::Archives) {
            for kind in role::ARCHIVES {
                let now = role::app_for(kind);
                let own = now.as_deref().is_some_and(role::is_own);
                if on && !own {
                    if let Some(now) = now {
                        apps.insert(kind.to_owned(), now);
                    }
                    let _ = role::set_app_for(kind, None).recv().await;
                } else if !on && own {
                    let app = former.get(kind).filter(|app| app.exists());
                    let app = app.map_or(Path::new(role::UNPACKER), |app| app);
                    let _ = role::set_app_for(kind, Some(app)).recv().await;
                }
            }
        }
        (parts, apps, Facts::read())
    });
    cx.spawn(async move |cx| {
        let (parts, apps, facts) = run.await;
        cx.update(|cx| {
            let here = cx.global_mut::<StandIn>();
            here.pending.retain(|(part, _)| !parts.contains(part));
            if !apps.is_empty() {
                let settings = cx.global_mut::<Settings>();
                settings.former_apps.extend(apps);
                settings.store();
                *held(&UNPACKERS) = Some(settings.former_apps.clone())
            }
            learn(facts, cx);
            cx.refresh_windows()
        })
    })
    .detach()
}
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}
/// The app for an archive when Found has it from macOS but is not to go inside.
/// Without this it would come straight back.
pub fn unpacker(file: &Path) -> Option<PathBuf> {
    if !OWNS_ARCHIVES.load(Relaxed) || archive::enters_all() {
        return None;
    }
    let end = platform::extension(file.file_name()?.to_str()?).to_ascii_lowercase();
    let at = ["zip", "tar", "rar"].iter().position(|e| *e == end)?;
    let former = held(&UNPACKERS)
        .as_ref()
        .and_then(|apps| apps.get(role::ARCHIVES[at]).cloned())
        .filter(|app| app.exists());
    // Nothing on a Mac unpacks a .rar by itself, so that one opens in Found.
    former.or_else(|| (end != "rar").then(|| role::UNPACKER.into()))
}

/// What to do with paths that other apps, the Dock or `open` hand over. macOS
/// sends the same for "open this" and "show this", so the kind has to tell.
#[derive(Debug, Default, PartialEq)]
pub struct Sorted {
    /// Folders to open, and what to choose in each.
    pub places: Vec<(PathBuf, Vec<PathBuf>)>,
    /// Archives for another app that unpacks them.
    pub packed: Vec<(PathBuf, PathBuf)>,
}
pub fn sort_out(
    paths: Vec<PathBuf>,
    owns_archives: bool,
    unpacker: impl Fn(&Path) -> Option<PathBuf>,
) -> Sorted {
    let mut out = Sorted::default();
    for path in paths {
        let is_archive = owns_archives && archive::around(&path).as_deref() == Some(&*path);
        if is_archive && let Some(app) = unpacker(&path) {
            out.packed.push((app, path));
            continue;
        }
        let entry = Entry::read(path.clone());
        // One that is gone opens as a folder, which then says so.
        if is_archive || entry.is_none_or(|e| e.is_folder()) {
            out.places.push((path, vec![]));
            continue;
        }
        let Some(folder) = path.parent().map(Path::to_owned) else {
            continue;
        };
        let known = out
            .places
            .iter_mut()
            .find(|(p, c)| *p == folder && !c.is_empty());
        match known {
            Some((_, chosen)) => chosen.push(path),
            None => out.places.push((folder, vec![path])),
        }
    }
    out
}
/// Open what was handed over.
pub async fn receive(paths: Vec<PathBuf>, cx: &mut AsyncApp) {
    let sorted = cx.background_executor().spawn(async move {
        let paths = paths.into_iter().map(platform::stored).collect();
        let owns = OWNS_ARCHIVES.load(Relaxed) || {
            let app = role::app_for(role::ARCHIVES[0]);
            app.is_some_and(|app| role::is_own(&app))
        };
        OWNS_ARCHIVES.store(owns, Relaxed);
        sort_out(paths, owns, unpacker)
    });
    let sorted = sorted.await;
    for (app, file) in sorted.packed {
        platform::open_with(app, vec![file])
    }
    cx.update(|cx| {
        for (folder, chosen) in sorted.places {
            if let Some(waiting) = &mut cx.global_mut::<session::Windows>().waiting {
                waiting.push(Tabs::new(folder))
            } else {
                visit(folder, chosen, cx)
            }
        }
    })
}
/// The windows with files in them, the one in front first.
fn browsers(cx: &App) -> Vec<WindowHandle<Browser>> {
    let windows = cx.window_stack().unwrap_or_else(|| cx.windows());
    let windows = windows.into_iter().filter_map(|w| w.downcast::<Browser>());
    windows
        .filter(|w| w.read(cx).is_ok_and(|app| app.page.is_none()))
        .collect()
}
/// Show a folder: in the window that has it, as Finder does, or in a new one.
fn visit(folder: PathBuf, chosen: Vec<PathBuf>, cx: &mut App) {
    let has = |w: &WindowHandle<Browser>, cx: &App| {
        w.read(cx).is_ok_and(|app| app.pane().path() == folder)
    };
    if chosen.is_empty()
        && let Some(window) = browsers(cx).into_iter().find(|w| has(w, cx))
    {
        cx.activate(true);
        let _ = window.update(cx, |_, w, _| w.activate_window());
        return;
    }
    launch_selecting(Tabs::new(folder), chosen, cx)
}
/// Whatever was open the last time, or a window to begin with.
pub fn wake(cx: &mut App) {
    let asleep = std::mem::take(&mut cx.global_mut::<session::Windows>().asleep);
    if asleep.is_empty() {
        let first = cx.global::<Settings>().first_folder();
        return launch(Tabs::new(first), cx);
    }
    for tabs in asleep {
        launch(tabs, cx)
    }
}
fn arrive(arrival: Arrival, cx: &mut App) {
    match arrival.place {
        Place::Folder(folder) => visit(folder, arrival.chosen, cx),
        Place::Start => match browsers(cx).first() {
            Some(window) => {
                cx.activate(true);
                let _ = window.update(cx, |_, w, _| w.activate_window());
            }
            None => wake(cx),
        },
    }
}
fn grant(wish: Wish, cx: &mut App) {
    match wish {
        Wish::Run("New Window") => wake(cx),
        Wish::Run("Open Finder") => finder::visit(None),
        Wish::Run("Settings…") => {
            Browser::open_settings("General", cx);
            cx.activate(true)
        }
        Wish::Run("Quit Found") => menu::quit(cx),
        Wish::Run(_) => {}
        Wish::Show(files) => {
            for (folder, files) in beside(files) {
                visit(folder, files, cx)
            }
        }
        Wish::Compress(files) => {
            for (folder, files) in beside(files) {
                compress(folder, files, cx)
            }
        }
    }
}
/// Files by the folder they are in.
fn beside(files: Vec<PathBuf>) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let mut out: Vec<(PathBuf, Vec<PathBuf>)> = vec![];
    for file in files {
        let Some(folder) = file.parent().map(Path::to_owned) else {
            continue;
        };
        match out.iter_mut().find(|(known, _)| *known == folder) {
            Some((_, files)) => files.push(file),
            None => out.push((folder, vec![file])),
        }
    }
    out
}
/// The archive appears next to the files, as with Finder. Only if that fails
/// there is something to show.
fn compress(folder: PathBuf, files: Vec<PathBuf>, cx: &mut App) {
    let of = files.clone();
    let made = cx
        .background_executor()
        .spawn(async move { platform::compress(&files) });
    cx.spawn(async move |cx| {
        let made = made.await;
        cx.update(|cx| {
            let Err(why) = made else {
                // macOS brings whoever does a service to the front.
                if cx.windows().is_empty() {
                    cx.hide()
                }
                return;
            };
            visit(folder, of, cx);
            if let Some(window) = browsers(cx).first() {
                let text = format!("{} {why}", tr("The archive couldn’t be made."));
                let _ = window.update(cx, |app, _, cx| {
                    app.announce(text, "exclamationmark.triangle", cx)
                });
            }
        })
    })
    .detach()
}

impl Browser {
    /// Ask macOS now and then for as long as somebody looks at it: most of it
    /// can be changed elsewhere.
    pub fn watch_stand_in(&mut self, cx: &mut Cx) {
        if self.standing.is_some() || cfg!(feature = "snapshots") {
            return;
        }
        self.standing = Some(cx.spawn(async move |this, cx| {
            let look_again = |app: &mut Self, cx: &mut Cx| {
                let on = app.page == Some(settings::finder::PAGE) || app.intro_replaces();
                if on {
                    look(cx)
                } else {
                    app.standing = None
                }
                on
            };
            while this.update(cx, look_again).unwrap_or(false) {
                cx.background_executor().timer(Duration::from_secs(2)).await
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("found-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn file(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, b"x").unwrap();
            path
        }
        fn dir(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir(&path).unwrap();
            path
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[::core::prelude::v1::test]
    fn files_and_apps_are_chosen_together_and_folders_open() {
        let f = Folder::new("sort-out");
        let (a, b, app) = (f.file("a.txt"), f.file("b.txt"), f.dir("Some.app"));
        let dir = f.dir("folder");
        let paths = vec![a.clone(), dir.clone(), app.clone(), b.clone()];
        let out = sort_out(paths, true, |_| None);
        assert_eq!(out.places, [(f.0.clone(), vec![a, app, b]), (dir, vec![])]);
        assert!(out.packed.is_empty());
    }
    #[::core::prelude::v1::test]
    fn an_archive_opens_only_if_that_is_what_found_is_for() {
        let f = Folder::new("sort-packed");
        let zip = f.file("a.zip");
        let shown = sort_out(vec![zip.clone()], false, |_| None);
        assert_eq!(shown.places, [(f.0.clone(), vec![zip.clone()])]);
        let opened = sort_out(vec![zip.clone()], true, |_| None);
        assert_eq!(opened.places, [(zip.clone(), vec![])]);
        // Back to Found it would go round in circles.
        let other = |_: &Path| Some("/Other.app".into());
        let left = sort_out(vec![zip.clone()], true, other);
        assert_eq!(left.places, []);
        assert_eq!(left.packed, [("/Other.app".into(), zip)]);
        // A folder can be called like one.
        let dir = f.dir("b.zip");
        assert_eq!(
            sort_out(vec![dir.clone()], true, other).places,
            [(dir, vec![])]
        );
    }
    #[::core::prelude::v1::test]
    fn what_is_gone_is_still_asked_for() {
        let gone = PathBuf::from("/nowhere/at/all");
        assert_eq!(
            sort_out(vec![gone.clone()], true, |_| None).places,
            [(gone, vec![])]
        );
    }
    #[::core::prelude::v1::test]
    fn services_take_files_folder_by_folder() {
        let all = ["/a/1", "/b/2", "/a/3"].map(PathBuf::from).to_vec();
        let out = beside(all);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], ("/a".into(), vec!["/a/1".into(), "/a/3".into()]));
    }
    #[::core::prelude::v1::test]
    fn every_part_is_explained_in_spanish() {
        let spanish = locale::spanish();
        for part in ALL {
            assert!(spanish.contains_key(part.title()), "{}", part.title());
            assert!(spanish.contains_key(part.note()), "{}", part.note());
        }
    }
}
