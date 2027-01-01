//! Someone who does a bit of everything in the made-up home, and what must be
//! true whatever they do. The same seed does the same things, and each of them
//! is said as a step for `--do`, so that a failure can be cut down to a few.
use super::*;
use crate::projects::changed::Changed;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::Relaxed;

/// Beside the made-up home, for what must never happen there.
const OUTSIDE: &str = "outside";
/// Folders to go to, in the home. The last one leads out of it.
const PLACES: &[&str] = &[
    "",
    "Projects",
    "Projects/orbit",
    "Projects/orbit",
    "Projects/orbit/src",
    "Downloads",
    "Downloads",
    "Downloads/orbit-main",
    "Documents",
    "Documents/Empty",
    "Documents/Kept",
    "Desktop",
    "Pictures/Lisbon",
    ".Trash",
    "Public",
    "Public",
    "Public/orbit-0.4.0.zip",
    "Public/orbit-0.4.0.zip/orbit-0.4.0",
    "Public/docs.tar.xz",
    "Public/secret.zip",
    "Public/half a download.tar.gz",
    "Public/away",
];
const NAMES: &[&str] = &[
    "a",
    "notes.txt",
    "README.md",
    "readme.md",
    "SRC",
    "docs",
    "x/y",
    ".",
    "..",
    ".hidden",
    "Résumé.pdf",
    " spaced  out ",
    "🪐 orbit",
    "-rf",
    "untitled.txt",
    "a very long name that goes on and on, further than anyone would want to type it, let alone read.txt",
];
const QUERIES: &[&str] = &[
    "main",
    "o",
    "e",
    "config",
    "zzz",
    "ext:rs",
    "text:",
    "text:body",
    "text:\"moves a",
    "ext:md",
    "kind:folder",
    ">1mb",
    "<1kb",
    "src li",
    "today",
    "txt",
    "folder:src rs",
    "pdf",
];
/// What needs something chosen, by the names of the menus.
const ON_FILES: &[&str] = &[
    "Open",
    "Open Selection",
    "Open in New Tab",
    "Open in Other Pane",
    "Rename",
    "Duplicate",
    "Compress",
    "Add to Shelf",
    "Copy to Other Pane",
    "Move to Other Pane",
    "Move to Trash",
    "Delete Immediately…",
    "Cut",
    "Copy",
    "Red",
    "Remove All Tags",
    "Add to Sidebar",
    "Show in Its Folder",
];
/// Sheets and lists that take the keyboard for themselves. In the others,
/// which are fields in the list, keys are about the files.
fn is_apart(panel: &str) -> bool {
    !matches!(panel, "" | "Find" | "Rename")
}

/// Every file with what tells it from another: size, contents and tags.
type World = BTreeMap<PathBuf, String>;
fn world(root: &Path) -> World {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::io::{Read, Seek};
    fn walk(dir: &Path, root: &Path, out: &mut World) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            // What Git writes down when it looks at a server isn't undone.
            let noted =
                matches!(path.file_name(), Some(n) if n == "FETCH_HEAD" || n == "ORIG_HEAD");
            if noted || path == customize::trash() {
                continue;
            }
            let Ok(meta) = path.symlink_metadata() else {
                continue;
            };
            let tags = platform::tags::read(&path).unwrap_or_default();
            let about = if meta.is_dir() {
                walk(&path, root, out);
                "folder".into()
            } else if meta.is_symlink() {
                format!("to {:?}", std::fs::read_link(&path).ok())
            } else {
                let mut hash = DefaultHasher::new();
                let mut part = vec![];
                if let Ok(mut file) = std::fs::File::open(&path) {
                    // Large ones are holes, except perhaps at the ends.
                    let _ = file.by_ref().take(1 << 16).read_to_end(&mut part);
                    let _ = file.seek(std::io::SeekFrom::End(-meta.len().min(512).cast_signed()));
                    let _ = file.read_to_end(&mut part);
                }
                part.hash(&mut hash);
                format!("{} bytes {:x}", meta.len(), hash.finish())
            };
            let name = path.strip_prefix(root).unwrap_or(&path).to_owned();
            out.insert(name, format!("{about} {tags:?}"));
        }
    }
    let mut out = World::new();
    walk(root, root, &mut out);
    out
}
fn differences(old: &World, new: &World) -> Vec<String> {
    let gone = old.iter().filter(|(p, _)| !new.contains_key(*p));
    let come = new.iter().filter(|(p, _)| !old.contains_key(*p));
    let other = old
        .iter()
        .filter_map(|(p, was)| Some((p, was, new.get(p).filter(|now| *now != was)?)));
    gone.map(|(p, _)| format!("gone {p:?}"))
        .chain(come.map(|(p, _)| format!("new {p:?}")))
        .chain(other.map(|(p, was, now)| format!("other {p:?}: {was} -> {now}")))
        .take(12)
        .collect()
}

/// What the home and its surroundings were like, to look for changes.
pub struct Checks {
    home: World,
    outside: World,
    /// How much was replaced or deleted for good when `home` was read.
    lost: usize,
    /// The step before was waited for, so nothing else changes anything now.
    calm: bool,
}
fn stage() -> PathBuf {
    home().parent().unwrap_or(Path::new("/")).to_owned()
}
impl Checks {
    /// Before the first window: adds what a developer's home doesn't have, but
    /// someone's has.
    pub fn new() -> Self {
        let out = stage().join(OUTSIDE);
        let write = |path: PathBuf, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap()
        };
        write(out.join("kept.txt"), "kept");
        write(out.join("inside/also.txt"), "also kept");
        write(home().join(".Trash/old.txt"), "old");
        write(home().join(".Trash/old folder/inside.txt"), "inside");
        write(
            home().join("Applications/Orbit.app/Contents/Info.plist"),
            "",
        );
        write(home().join("Documents/Kept/locked.txt"), "locked");
        std::fs::create_dir_all(home().join("Documents/Empty/inside")).unwrap();
        let link = |to: &str, at: &str| {
            let _ = std::os::unix::fs::symlink(to, home().join(at));
        };
        link("../../outside", "Public/away");
        link("../nowhere", "Desktop/broken");
        link("../Projects/orbit", "Desktop/orbit");
        // Nothing can be made, moved or renamed in here.
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o555);
        std::fs::set_permissions(home().join("Documents/Kept"), mode).unwrap();
        Self {
            home: world(&home()),
            outside: world(&out),
            lost: 0,
            calm: true,
        }
    }
}

/// Another app changed something. Then undo can rightly refuse, and what was
/// found further down can be gone: only the folder itself is watched.
static MEDDLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How things were before a step, for keys that must not reach the files.
struct Before {
    apart: bool,
    panel: &'static str,
    begun: u64,
    chosen: Vec<HashSet<PathBuf>>,
    places: Vec<PathBuf>,
}

impl Stage {
    fn all_windows(&mut self) -> Vec<(AnyWindowHandle, Entity<Browser>)> {
        self.cx.update(|cx| {
            let all = cx.windows().into_iter().filter_map(|any| {
                let app = if let Some(w) = any.downcast::<Desktop>() {
                    w.root(cx).ok()?.read(cx).window.clone()
                } else {
                    any.downcast::<Browser>()?.root(cx).ok()?
                };
                Some((any, app))
            });
            all.collect()
        })
    }
    /// The keyboard and the pointer go to another window. With `n` of none it
    /// is a new one, as from the Dock.
    pub fn turn_to(&mut self, n: Option<usize>) {
        let mut all = self.all_windows();
        if n.is_none() || all.is_empty() {
            self.cx.update(|cx| launch(Tabs::new(home()), cx));
            self.cx.run_until_parked();
            all = self.all_windows()
        }
        let n = n.unwrap_or(all.len() - 1) % all.len();
        (self.any, self.app) = all.swap_remove(n);
        // The first one has it already, but another opens with that of a screen.
        self.cx.simulate_window_scale_factor_change(self.any, self.scale)
    }
    /// The window can have closed with the last step.
    pub fn keep_window(&mut self) {
        let all = self.all_windows();
        if !all.iter().any(|(any, _)| *any == self.any) {
            self.turn_to(Some(0))
        }
    }
    /// Until nothing is read, written or waited for.
    fn rest(&mut self) -> Result<(), String> {
        let since = Instant::now();
        let mut calm = 0;
        while calm < 3 {
            self.keep_window();
            for _ in 0..3 {
                self.cx.run_until_parked();
                self.cx.advance_clock(Duration::from_millis(30));
            }
            self.cx.run_until_parked();
            self.draw();
            let mut why = String::new();
            if !self.cx.update(|cx| cx.global::<jobs::Jobs>().is_idle()) {
                why = "work goes on".into()
            }
            for (_, app) in self.all_windows() {
                self.cx.read_entity(&app, |app, _| {
                    if app.page.is_none()
                        && let Some(p) = app.panes.iter().find(|p| p.loading)
                    {
                        why = format!("{:?} is still being read", named(p.path()))
                    }
                })
            }
            calm = if why.is_empty() { calm + 1 } else { 0 };
            if since.elapsed() > Duration::from_secs(20) {
                return Err(format!("never comes to rest: {why}"));
            }
            std::thread::sleep(Duration::from_millis(2))
        }
        Ok(())
    }
    fn look(&mut self) -> Before {
        self.cx.read_entity(&self.app, |app, cx| Before {
            apart: is_apart(app.panel) && app.page.is_none(),
            panel: app.panel,
            begun: cx.global::<jobs::Jobs>().begun(),
            chosen: app.panes.iter().map(|p| (*p.selected).clone()).collect(),
            places: app.panes.iter().map(|p| p.path().to_owned()).collect(),
        })
    }
    /// What the disk says about a change can take a moment.
    fn check_soon(&mut self, checks: &Checks) -> Result<(), String> {
        let since = Instant::now();
        while let Err(why) = self.check(checks) {
            if since.elapsed() > Duration::from_millis(1500) {
                return Err(why);
            }
            std::thread::sleep(Duration::from_millis(30));
            self.rest()?
        }
        Ok(())
    }
    /// Do one step, wait until all of it is done, and look at everything.
    pub fn checked(&mut self, step: &str, wait: bool, checks: &mut Checks) -> Result<(), String> {
        self.keep_window();
        let before = self.look();
        let step = step.strip_prefix('+').unwrap_or(step);
        match step {
            "undoall" => return self.undo_all(checks),
            "redoall" => return self.redo_all(checks),
            _ if step.starts_with("disk:") => Self::meddled(&step[5..]),
            _ => self.act(step),
        }
        let calm = std::mem::replace(&mut checks.calm, wait);
        if !wait {
            return Ok(());
        }
        self.rest()?;
        self.check_soon(checks)?;
        let after = self.look();
        let plain = match step.split_once(':') {
            Some(("type", _)) => true,
            Some(("key", keys)) => keys
                .split(' ')
                .all(|k| !k.contains("cmd-") && !k.contains("ctrl-") && !k.contains("enter")),
            _ => false,
        };
        if before.apart && plain && calm {
            let (panel, now) = (before.panel, (&after.chosen, &after.places));
            if after.begun != before.begun {
                return Err(format!("a key for {panel:?} began work on files"));
            }
            if panel != "View Options" && now != (&before.chosen, &before.places) {
                return Err(format!("a key for {panel:?} reached the files"));
            }
        }
        Ok(())
    }
    fn check(&mut self, checks: &Checks) -> Result<(), String> {
        if PANICKED.load(Relaxed) {
            return Err("a thread panicked".into());
        }
        for (any, app) in self.all_windows() {
            let looked = self.cx.update_window(any, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
                app.update(cx, |app, cx| truths(app, w, cx))
            });
            looked.map_err(|e| e.to_string())??
        }
        let outside = differences(&checks.outside, &world(&stage().join(OUTSIDE)));
        if !outside.is_empty() {
            return Err(format!("changed outside of the home: {outside:?}"));
        }
        let beside = std::fs::read_dir(stage()).into_iter().flatten().flatten();
        // The last is what scripts/snap-git.sh has for GitHub.
        let known = ["home", "data", OUTSIDE, "github.com"].map(std::ffi::OsString::from);
        for e in beside {
            if !known.contains(&e.file_name()) {
                return Err(format!("made outside of the home: {:?}", e.file_name()));
            }
        }
        Ok(())
    }
    /// To a window with files and nothing open over them.
    fn clear(&mut self) -> Result<(), String> {
        self.keep_window();
        if self.cx.read_entity(&self.app, |app, _| app.page.is_some()) {
            let all = self.all_windows();
            let files =
                |app: &Entity<Browser>| app.read_with(&self.cx, |app, _| app.page.is_none());
            let n = all.iter().position(|(_, app)| files(app));
            self.turn_to(n)
        }
        for _ in 0..40 {
            let panel = self.cx.read_entity(&self.app, |app, _| app.panel);
            if panel.is_empty() {
                return Ok(());
            }
            self.act("run:Dismiss");
            self.rest()?
        }
        Err("something stays open over the files".into())
    }
    fn again(&mut self, cmd: &'static str, checks: &Checks) -> Result<usize, String> {
        self.rest()?;
        for n in 0..1000 {
            self.clear()?;
            let redo = cmd == "Redo";
            if !self.cx.update(|cx| cx.global::<jobs::Jobs>().can(redo)) {
                return Ok(n);
            }
            self.with(|app, w, cx| app.run(cmd, w, cx));
            self.rest()?;
            self.check_soon(checks)?;
            let trouble = self.cx.read_entity(&self.app, |app, _| {
                let said = app.message.as_ref().map(|m| m.0.clone());
                (app.panel == "Error").then(|| format!("{:?}, {said:?}", app.trouble))
            });
            if let Some(trouble) = trouble
                && lost() == checks.lost
                && !MEDDLED.load(Relaxed)
            {
                return Err(format!("{cmd} did not work: {trouble}"));
            }
        }
        Err(format!("{cmd} never ends"))
    }
    /// Take back all there is. Then everything is where it was.
    fn undo_all(&mut self, checks: &mut Checks) -> Result<(), String> {
        self.again("Undo", checks)?;
        let mut now = world(&home());
        // A repository that was begun is one that stays.
        let begun = |p: &Path| p.components().any(|c| c.as_os_str() == ".git");
        now.retain(|p, _| checks.home.contains_key(p) || !begun(p));
        let other = differences(&checks.home, &now);
        if !other.is_empty() && lost() == checks.lost {
            return Err(format!("not as it was after undoing: {other:#?}"));
        }
        checks.home = now;
        checks.lost = lost();
        Ok(())
    }
    /// And there and back again.
    fn redo_all(&mut self, checks: &mut Checks) -> Result<(), String> {
        self.undo_all(checks)?;
        self.again("Redo", checks)?;
        self.undo_all(checks)
    }
}

/// What has to be true of a window whenever nothing is going on.
fn truths(app: &Browser, w: &Window, cx: &mut Cx) -> Result<(), String> {
    let ensure = |yes: bool, what: &str| if yes { Ok(()) } else { Err(what.to_owned()) };
    ensure(app.tabs.index < app.tabs.open.len(), "no tab is open")?;
    ensure(app.active < app.panes.len(), "no pane is active")?;
    ensure(matches!(app.panes.len(), 1 | 2), "one or two panes")?;
    if app.page.is_some() {
        return Ok(());
    }
    ensure(
        app.questions.is_empty() == (app.panel != "Confirm"),
        "a question waits that nobody sees, or none is asked",
    )?;
    let jobs = cx.global::<jobs::Jobs>();
    ensure(
        app.undoable == (jobs.can(false), jobs.can(true)),
        "the menus don't know what can be undone",
    )?;
    let typing = [&app.input, &app.other]
        .into_iter()
        .any(|f| f.focus_handle(cx).is_focused(w));
    match app.panel {
        "" => ensure(app.focus.is_focused(w), "the files don't have the keyboard")?,
        "Find" | "Rename" | "Go to Folder" | "Command Palette" => {
            ensure(typing, "a field is open without the keyboard")?
        }
        _ => {}
    }
    // macOS keeps the window at least this big.
    let room = w.viewport_size();
    if room.width >= px(640.) && room.height >= px(380.) {
        let panes = app.panes.iter().map(|p| p.width);
        let tight = panes.clone().find(|w| *w < 120.);
        if let Some(width) = tight {
            return Err(format!("a pane is only {width} wide in {room:?}"));
        }
        let all: f32 = panes.sum();
        ensure(all <= f32::from(room.width) + 1., "the panes do not fit")?
    }
    if app.panel == "Rename" {
        let mut rows = app.panes.iter().flat_map(|p| p.rows.iter());
        ensure(
            rows.any(|e| app.edit.is_about(&e.path)),
            "what is being renamed is not there",
        )?
    }
    if app.panel == "Find" {
        let text = app.input.read(cx).content.trim().to_owned();
        ensure(app.pane().query == text, "the results are of another text")?
    }
    let p = app.pane();
    if p.selected.is_empty() {
        let on = ON_FILES.iter().find(|cmd| app.enabled(cmd));
        if let Some(cmd) = on {
            return Err(format!("{cmd} is offered with nothing chosen"));
        }
    } else if app.enabled("Compress") {
        ensure(p.is_together(), "Compress is offered and does nothing")?
    }
    for p in &app.panes {
        let only = p.only_changes().then(|| app.projects.index.changed());
        pane_truths(p, only).map_err(|why| format!("{:?}: {why}", named(p.path())))?
    }
    Ok(())
}
fn pane_truths(p: &Pane, only: Option<Changed>) -> Result<(), String> {
    let rows: HashSet<_> = p.rows.iter().map(|e| &e.path).collect();
    if rows.len() != p.rows.len() {
        return Err("something is there twice".into());
    }
    for (what, at) in [("cursor", p.cursor), ("anchor", p.anchor)] {
        if at.is_some_and(|at| at >= p.rows.len()) {
            return Err(format!("the {what} is at {at:?} of {}", p.rows.len()));
        }
    }
    if let Some(gone) = p.selected.iter().find(|path| !rows.contains(path)) {
        return Err(format!("{:?} is chosen but not there", named(gone)));
    }
    if p.picked.drag.files.len() != p.selected.len() {
        return Err("what would be dragged is not what is chosen".into());
    }
    for level in &p.before {
        if !level.rows.iter().any(|e| e.path == level.chosen) {
            return Err(format!("the column {:?} leads nowhere", named(&level.path)));
        }
        shows(&level.path, &level.rows, p, &only, false)?
    }
    if let Some(level) = &p.after {
        shows(&level.path, &level.rows, p, &only, false)?
    }
    if !p.searching() {
        shows(p.path(), &p.rows, p, &only, true)?
    } else if !MEDDLED.load(Relaxed)
        && let Some(e) = p.rows.iter().find(|e| archive::entry(&e.path).is_none())
    {
        return Err(format!("{:?} was found but is gone", named(&e.path)));
    }
    Ok(())
}
/// A list has in it what is on the disk, or what Git says changed of it.
fn shows(
    dir: &Path,
    rows: &[Entry],
    p: &Pane,
    only: &Option<Changed>,
    tree: bool,
) -> Result<(), String> {
    let mut there = HashSet::new();
    let mut ahead = vec![dir.to_owned()];
    while let Some(dir) = ahead.pop() {
        let mut all = archive::list(&dir, p.hidden, p.opts.order(), &Default::default()).unwrap_or_default();
        if let Some(only) = only {
            only.keep(&mut all)
        }
        let open = all.iter().filter(|e| tree && archive::leads_in(e));
        ahead.extend(
            open.map(|e| &e.path)
                .filter(|at| p.expanded.contains(*at))
                .cloned(),
        );
        there.extend(all.into_iter().map(|e| e.path));
    }
    let shown: HashSet<_> = rows.iter().map(|e| e.path.clone()).collect();
    if there == shown {
        return Ok(());
    }
    let some = |a: &HashSet<PathBuf>, b: &HashSet<PathBuf>| -> Vec<PathBuf> {
        let all = a.difference(b).map(|p| named(p).to_owned());
        all.take(5).collect()
    };
    Err(format!(
        "{:?} is not what is shown: missing {:?}, gone {:?}",
        named(dir),
        some(&there, &shown),
        some(&shown, &there),
    ))
}

/// The same numbers for the same seed, whatever else changes.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn one<'a, T: ?Sized>(&mut self, all: &[&'a T]) -> &'a T {
        all[self.below(all.len())]
    }
    /// So many times out of a hundred.
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}
impl Stage {
    /// Steps someone could do now, which can be a few that belong together.
    fn idea(&mut self, dice: &mut Dice) -> Vec<String> {
        let one = |s: &str| vec![s.to_owned()];
        let size = self.cx.update_window(self.any, |_, w, _| w.viewport_size());
        let size = size.unwrap_or_default();
        let place = |dice: &mut Dice| {
            let x = dice.below(f32::from(size.width) as usize);
            let y = dice.below(f32::from(size.height) as usize);
            format!("{x},{y}")
        };
        let away = |p: &Pane| {
            let packed = archive::outermost(p.path());
            let real = packed.as_deref().unwrap_or(p.path()).canonicalize();
            let real = real.unwrap_or_default();
            !real.starts_with(stage().canonicalize().unwrap_or_default())
        };
        let (panel, page, lost) = self.cx.read_entity(&self.app, |app, _| {
            let lost = app.page.is_none() && app.panes.iter().any(away);
            (app.panel, app.page, lost)
        });
        if panel == "Confirm" && dice.chance(70) {
            return one(match dice.below(100) {
                0..12 => "run:Replace",
                12..18 => "run:Delete Permanently",
                18..38 => "run:Merge",
                38..55 => "run:Skip",
                55..75 => "run:Keep Both",
                75..88 => "key:enter",
                _ => "key:escape",
            });
        }
        if !matches!(panel, "" | "Find") && dice.chance(25) {
            return one(dice.one(&["key:escape", "key:enter", "key:escape", "key:tab"]));
        }
        if lost && panel.is_empty() {
            // Nothing is changed out there, but there is a lot of it.
            return vec![format!("go:{}", dice.one(PLACES))];
        }
        if page.is_some() && dice.chance(30) {
            return one(dice.one(&["window:0", "run:Close", "key:tab", "menu:Close"]));
        }
        let choices = MENU.with_borrow(|m| m.titles.clone());
        if !choices.is_empty() && dice.chance(60) {
            return vec![format!("pick:{}", choices[dice.below(choices.len())])];
        }
        match dice.below(100) {
            0..20 => {
                let keys = [
                    "down",
                    "down",
                    "down",
                    "up",
                    "up",
                    "left",
                    "right",
                    "right",
                    "home",
                    "end",
                    "pageup",
                    "pagedown",
                    "shift-down",
                    "shift-down",
                    "shift-down",
                    "shift-up",
                    "space",
                    "enter",
                    "escape",
                    "tab",
                    "backspace",
                    "cmd-a",
                    "cmd-down",
                    "cmd-up",
                    "cmd-enter",
                    "shift-end",
                ];
                vec![format!("key:{}", dice.one(&keys))]
            }
            20..48 => {
                let all = self.allowed();
                let (themes, rest): (Vec<_>, Vec<_>) =
                    all.into_iter().partition(|c| theme::index(c).is_some());
                let from = if dice.chance(6) { themes } else { rest };
                if from.is_empty() {
                    return one("key:escape");
                }
                vec![format!("menu:{}", from[dice.below(from.len())])]
            }
            48..60 => {
                let how = [
                    "click",
                    "click",
                    "double",
                    "right",
                    "right",
                    "cmd-click",
                    "shift-click",
                ];
                vec![format!("{}:{}", dice.one(&how), place(dice))]
            }
            60..68 => vec![format!("drag:{},{}", place(dice), place(dice))],
            68..72 => {
                let names = self.cx.read_entity(&self.app, |app, _| {
                    let rows = app.pane().rows.iter().take(40);
                    rows.map(|e| e.name.clone()).collect::<Vec<_>>()
                });
                let from = names.get(dice.below(names.len()));
                let from = from.map_or("zq", |n| n.as_str());
                let n = 1 + dice.below(4);
                vec![format!("type:{}", from.chars().take(n).collect::<String>())]
            }
            72..76 => vec![
                "menu:Rename".into(),
                format!("type:{}", dice.one(NAMES)),
                dice.one(&["key:enter", "key:enter", "key:escape", "key:cmd-f"])
                    .into(),
            ],
            76..80 => {
                let mut all = vec!["key:cmd-f".into(), format!("type:{}", dice.one(QUERIES))];
                let then = ["enter", "down", "cmd-enter", "escape", "tab", "cmd-a"];
                if dice.chance(75) {
                    all.push(format!("key:{}", dice.one(&then)))
                }
                all
            }
            80..83 => vec![format!("go:{}", dice.one(PLACES))],
            83..85 => {
                let text = dice.one(&[
                    "~/Pic",
                    "~/Projects/or",
                    "~/Downloads",
                    "src",
                    "..",
                    "~/nowhere/at/all",
                    "~/Projects/orbit/src/main.rs",
                    "~/Public/orbit-0.4.0.tar.gz/or",
                    "",
                ]);
                let then = dice.one(&["tab", "enter", "enter", "cmd-enter", "down", "escape"]);
                vec![
                    "key:shift-cmd-g".into(),
                    "key:cmd-a".into(),
                    format!("type:{text}"),
                    format!("key:{then}"),
                ]
            }
            85..88 => {
                let text = dice.one(&[
                    "", "tra", "dupl", "orb", "new f", "undo", "pan", "comp", "dark", "bit",
                    "main", "~/Doc", "tab", "sort", "info",
                ]);
                let then = dice.one(&["enter", "enter", "down enter", "cmd-enter", "escape", "up"]);
                vec![
                    "key:alt-cmd-k".into(),
                    format!("type:{text}"),
                    format!("key:{then}"),
                ]
            }
            88..91 => {
                let cut = dice.one(&["menu:Copy", "menu:Cut", "menu:Copy", "menu:Add to Shelf"]);
                let paste = if cut.ends_with("Shelf") {
                    dice.one(&["menu:Copy Shelf Here", "menu:Move Shelf Here"])
                } else {
                    dice.one(&["menu:Paste", "menu:Paste", "menu:Move Item Here"])
                };
                let mut all = vec![cut.to_owned()];
                if dice.chance(75) {
                    all.push(format!("go:{}", dice.one(PLACES)))
                }
                all.push(paste.into());
                all
            }
            91 => {
                let sizes = ["640x380", "1080x660", "1600x1000", "800x900", "1300x420"];
                vec![format!("size:{}", dice.one(&sizes))]
            }
            92 => vec![format!(
                "wheel:{},{}",
                place(dice),
                dice.below(800) as i32 - 400
            )],
            93 => vec![
                format!(
                    "clip:{}",
                    dice.one(&["~/Projects/orbit/src/lib.rs:3", "nothing", "src"])
                ),
                "menu:Go to Copied Path".into(),
            ],
            94 => vec![format!("window:{}", dice.below(4))],
            95..97 => one("menu:Undo"),
            97 => one("menu:Redo"),
            98 => one("undoall"),
            _ => one("redoall"),
        }
    }
    /// Another app makes, renames or takes away something that is on show.
    fn meddle(&mut self, dice: &mut Dice) -> Option<String> {
        let (dirs, files) = self.cx.read_entity(&self.app, |app, _| {
            let mut dirs = vec![];
            let mut files = vec![];
            for p in &app.panes {
                dirs.push(p.path().to_owned());
                dirs.extend(p.before.iter().map(|l| l.path.clone()));
                dirs.extend(p.after.iter().map(|l| l.path.clone()));
                dirs.extend(p.expanded.iter().cloned());
                files.extend(p.rows.iter().take(30).map(|e| e.path.clone()));
            }
            dirs.sort();
            (dirs, files)
        });
        let ours = |p: &&PathBuf| {
            let inside = p.strip_prefix(home()).ok();
            let real = p.canonicalize().is_ok_and(|real| real.starts_with(home()));
            // The folders of the first level are where everything else goes.
            inside.is_some_and(|p| p.components().count() > 1) && real
        };
        let all: Vec<_> = if dice.chance(50) { &dirs } else { &files }
            .iter()
            .filter(ours)
            .collect();
        let at = named(all.get(dice.below(all.len()))?).to_str()?;
        Some(format!(
            "disk:{} {at}",
            dice.one(&["make", "make", "name", "take"])
        ))
    }
    fn meddled(what: &str) {
        let (what, at) = what.split_once(' ').expect("disk:HOW PATH");
        let at = home().join(at);
        lose();
        MEDDLED.store(true, Relaxed);
        // It can be gone by now, or read-only.
        let _ = match what {
            "make" => std::fs::write(at.join("from elsewhere.txt"), "x"),
            "name" => std::fs::rename(&at, at.with_file_name("named elsewhere")),
            _ if at.is_dir() => std::fs::remove_dir_all(&at),
            _ => std::fs::remove_file(&at),
        };
    }
    /// The commands the menu bar would let one choose.
    fn allowed(&mut self) -> Vec<&'static str> {
        let app = self.app.clone();
        let all = self.cx.update_window(self.any, |_, w, cx| {
            let app = app.read(cx);
            let all = menu::entries().map(|e| e.cmd);
            all.filter(|cmd| app.allows(cmd, w, cx)).collect()
        });
        all.unwrap_or_default()
    }
    /// Mostly what changes how much room there is and what is told in it.
    fn squeeze(&mut self, dice: &mut Dice) -> Vec<String> {
        let one = |s: &str| vec![s.to_owned()];
        match dice.below(10) {
            0..3 => {
                let (x, y) = (400 + dice.below(1300), 260 + dice.below(800));
                vec![format!("size:{x}x{y}")]
            }
            3 => one("key:cmd-i"),
            4 => one(dice.one(&["menu:as Columns", "menu:as Columns", "menu:as List"])),
            5 => one(dice.one(&["menu:Two Panes", "menu:Toggle Sidebar", "key:tab"])),
            6 => one(dice.one(&["menu:Show Folder Sizes", "menu:Larger Icons", "key:cmd-a"])),
            7 => {
                let size = self.cx.update_window(self.any, |_, w, _| w.viewport_size());
                let size = size.unwrap_or_default();
                let (wide, high) = (f32::from(size.width), f32::from(size.height));
                let from = dice.below(wide as usize);
                let to = dice.below(wide as usize);
                let y = high as usize / 2;
                vec![format!("drag:{from},{y},{to},{y}")]
            }
            _ => one(dice.one(&["key:right", "key:left", "key:down", "key:right"])),
        }
    }
    /// `SEED,COUNT`, and `,room` for more of what needs room. Says each step
    /// before it is done.
    pub fn roam(&mut self, what: &str, checks: &mut Checks) -> Result<(), String> {
        let (what, tight) = what
            .strip_suffix(",room")
            .map_or((what, false), |w| (w, true));
        let (seed, count) = what.split_once(',').unwrap_or((what, "300"));
        let number = |s: &str| s.trim().parse::<u64>().expect("random:SEED,COUNT");
        let (mut dice, count) = (Dice(number(seed)), number(count));
        let mut ahead: std::collections::VecDeque<String> = Default::default();
        let mut hurry = false;
        for n in 0..count {
            self.keep_window();
            if ahead.is_empty() {
                let other = if dice.chance(5) {
                    self.meddle(&mut dice)
                } else {
                    None
                };
                ahead.extend(if let Some(step) = other {
                    vec![step]
                } else if tight && dice.chance(60) {
                    self.squeeze(&mut dice)
                } else {
                    self.idea(&mut dice)
                })
            }
            let step = ahead.pop_front().unwrap_or_default();
            let last = n + 1 == count;
            // The next one comes before anything can answer this one.
            let next = !last && dice.chance(12) && !step.ends_with("all");
            println!("do {}{step}", if hurry { "+" } else { "" });
            self.checked(&step, !next, checks)?;
            hurry = next
        }
        println!("do undoall");
        self.undo_all(checks)
    }
}
