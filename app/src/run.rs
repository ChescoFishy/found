//! Running and building a project with a button. A folder can have a command for
//! each, which someone chose for it. They are kept in the settings, never in the
//! folder, so nothing that was downloaded can bring one along.
use super::*;
use found_core::listing::Entry;
use locale::trf;
use serde::{Deserialize, Serialize};
use std::{cell::Cell, time::Duration};

mod log;
mod suggest;
mod task;
mod ui;
use log::Output;
use task::{News, Task};

/// The sheet where the commands of a folder are written, and what they said.
pub const SETUP: &str = "Set Up Run and Build";
pub const OUTPUT: &str = "Show Output";
/// A command that ignores being asked is told, and then made to stop.
const PATIENCE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Run,
    Build,
}
impl Kind {
    const ALL: [Self; 2] = [Self::Build, Self::Run];
    pub fn word(self) -> &'static str {
        match self {
            Self::Run => "Run",
            Self::Build => "Build",
        }
    }
    fn symbol(self) -> &'static str {
        match self {
            Self::Run => "play.fill",
            Self::Build => "hammer.fill",
        }
    }
}
/// What a folder is run and built with. Either can be missing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Commands {
    pub run: String,
    pub build: String,
}
impl Commands {
    fn get(&self, kind: Kind) -> &str {
        match kind {
            Kind::Run => &self.run,
            Kind::Build => &self.build,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.run.is_empty() && self.build.is_empty()
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Going,
    Done,
    /// With this number, or because of a signal.
    Failed(Option<i32>),
    Stopped,
}
struct Job {
    id: u64,
    root: PathBuf,
    kind: Kind,
    command: String,
    since: Instant,
    took: Duration,
    state: State,
    /// Someone asked it to stop.
    stopping: bool,
    output: Arc<Output>,
    address: Option<String>,
    task: Option<Task>,
}
/// What runs or ran last, of all windows: one of each kind for a folder.
#[derive(Default)]
pub struct Runs {
    jobs: Vec<Job>,
    next: u64,
    /// Goes up when more than the output has changed.
    turn: u64,
    /// Windows that have opened an output sheet, checked before notifying on streaming output.
    viewers: Vec<WeakEntity<Browser>>,
}
impl Global for Runs {}
impl Runs {
    fn has_viewer(&self, entity: &Entity<Browser>) -> bool {
        let id = entity.entity_id();
        self.viewers.iter().any(|w| w.entity_id() == id)
    }
    fn someone_views(&self, root: &Path, kind: Kind, cx: &App) -> bool {
        self.viewers.iter().any(|w| {
            w.upgrade().is_some_and(|e| {
                let app = e.read(cx);
                app.panel == OUTPUT && app.runner.kind == Some(kind) && app.runner.root == root
            })
        })
    }
    fn job(&self, root: &Path, kind: Kind) -> Option<&Job> {
        self.jobs.iter().find(|j| j.kind == kind && j.root == root)
    }
    fn is_going(&self, root: &Path, kind: Kind) -> bool {
        self.job(root, kind)
            .is_some_and(|j| j.state == State::Going)
    }
    /// The one whose output is worth a look first.
    fn latest(&self, root: &Path) -> Option<&Job> {
        self.jobs
            .iter()
            .filter(|j| j.root == root)
            .max_by_key(|j| j.id)
    }
    pub fn known(&self) -> Known {
        Known {
            turn: self.turn,
            jobs: self
                .jobs
                .iter()
                .map(|j| (j.root.clone(), j.state == State::Going))
                .collect(),
        }
    }
    /// Folders that were renamed or moved take their commands along.
    pub fn follow(&mut self, moves: &load::Moves) {
        for job in &mut self.jobs {
            if let Some(to) = moves.place(&job.root) {
                job.root = to;
                self.turn += 1
            }
        }
    }
    /// Nothing goes on without a Found that could stop it.
    pub fn end_all(&mut self) {
        for job in &mut self.jobs {
            if let Some(task) = job.task.take() {
                task.signal(libc::SIGTERM);
                task.signal(libc::SIGHUP)
            }
        }
    }
}
/// What the menus of a window have to know: which folders have output to show,
/// and whether something still runs there.
#[derive(Default)]
pub struct Known {
    turn: u64,
    jobs: Vec<(PathBuf, bool)>,
}
/// What the sheets of a window are about.
#[derive(Default)]
pub struct Sheet {
    root: PathBuf,
    kind: Option<Kind>,
    offers: Vec<(Kind, String)>,
    scroll: UniformListScrollHandle,
    /// How much of the output was on show.
    lines: Cell<usize>,
    /// The job id and output version last observed in the output sheet.
    seen: Option<(u64, u64)>,
    /// Updates the elapsed time once a second while the viewed job runs.
    tick: Option<gpui::Task<()>>,
}
/// "8 s", "3 min 5 s".
fn span(time: Duration) -> String {
    match time.as_secs() {
        0 => trf("%@ s", &[&"<1"]),
        s @ 1..60 => trf("%@ s", &[&s]),
        s @ 60..3600 => trf("%1$@ min %2$@ s", &[&(s / 60), &(s % 60)]),
        s => trf("%1$@ h %2$@ min", &[&(s / 3600), &(s % 3600 / 60)]),
    }
}
/// The folder with commands that `path` is, or is in.
fn root_of<'a>(all: &'a HashMap<PathBuf, Commands>, path: &Path) -> Option<&'a Path> {
    if all.is_empty() {
        return None;
    }
    let own = |dir: &Path| all.get_key_value(dir).map(|(dir, _)| dir.as_path());
    path.ancestors().find_map(own)
}
/// It can be run or built, but nobody has said how.
pub(crate) fn looks_like_project(rows: &[Entry]) -> bool {
    rows.iter().any(|e| !e.is_dir && suggest::marks(&e.name))
}
impl Settings {
    pub fn root_of(&self, path: &Path) -> Option<&Path> {
        root_of(&self.commands, path)
    }
    fn command(&self, root: &Path, kind: Kind) -> &str {
        self.commands.get(root).map_or("", |c| c.get(kind))
    }
}
impl Browser {
    /// The one folder that is chosen.
    fn chosen_folder(&self) -> Option<&Path> {
        let mut chosen = self.pane().chosen();
        match (chosen.next(), chosen.next()) {
            (Some(e), None) if e.is_folder() => Some(&e.path),
            _ => None,
        }
    }
    /// The folder that Run and Build are about: the project that the chosen
    /// folder is, or is in, or else the one that one is in.
    fn project(&self) -> PathBuf {
        let here = self.chosen_folder().unwrap_or(self.pane().path());
        self.settings.root_of(here).unwrap_or(here).to_owned()
    }
    /// The folder to give commands to. One inside a project can have its own.
    fn to_set_up(&self) -> PathBuf {
        let chosen = self.chosen_folder().map(Path::to_owned);
        chosen.unwrap_or_else(|| self.project())
    }
    /// Whether there is anything to stop, or to show.
    pub fn has_runs(&self, going: bool) -> bool {
        if self.runs.jobs.is_empty() {
            return false;
        }
        let root = self.project();
        let mut jobs = self.runs.jobs.iter();
        jobs.any(|(dir, on)| *dir == root && (*on || !going))
    }
    pub fn run_action(&mut self, cmd: &str, w: &mut Window, cx: &mut Cx) -> bool {
        match cmd {
            "Run" => self.press_run(self.project(), Kind::Run, w, cx),
            "Build" => self.press_run(self.project(), Kind::Build, w, cx),
            "Stop" => {
                let root = self.project();
                for kind in Kind::ALL {
                    self.stop_run(&root, kind, cx)
                }
            }
            SETUP => self.set_up(self.to_set_up(), w, cx),
            OUTPUT => self.show_output(self.project(), None, w, cx),
            "Save Commands" => self.save_commands(w, cx),
            "Remove Commands" => {
                for field in [&self.input, &self.other] {
                    field.update(cx, |field, _| field.fill(String::new()))
                }
                self.save_commands(w, cx)
            }
            "Stop This" | "Run Again" | "Copy Output" | "Open Address" => {
                let (root, kind) = (self.runner.root.clone(), self.runner.kind);
                let Some(kind) = kind else { return true };
                match cmd {
                    "Stop This" => self.stop_run(&root, kind, cx),
                    "Run Again" => self.start_run(root, kind, w, cx),
                    "Copy Output" => {
                        let job = cx.global::<Runs>().job(&root, kind);
                        let text = job.map(|j| {
                            j.output
                                .log
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .text()
                        });
                        if let Some(text) = text {
                            self.copy_output(text, cx)
                        }
                    }
                    _ => self.visit_run(&root, kind, cx),
                }
            }
            _ => return false,
        }
        true
    }
    fn copy_output(&mut self, text: String, cx: &mut Cx) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.check_clip(cx);
        self.announce(tr("Output copied"), "doc.on.doc", cx)
    }
    fn visit_run(&self, root: &Path, kind: Kind, cx: &App) {
        if let Some(to) = cx
            .global::<Runs>()
            .job(root, kind)
            .and_then(|j| j.address.as_ref())
        {
            platform::visit(to)
        }
    }
    /// A click on the button, or its shortcut.
    fn press_run(&mut self, root: PathBuf, kind: Kind, w: &mut Window, cx: &mut Cx) {
        if cx.global::<Runs>().is_going(&root, kind) {
            return self.show_output(root, Some(kind), w, cx);
        }
        if self.settings.command(&root, kind).is_empty() {
            return self.set_up(root, w, cx);
        }
        self.start_run(root, kind, w, cx)
    }
    fn start_run(&mut self, root: PathBuf, kind: Kind, _: &mut Window, cx: &mut Cx) {
        let command = self.settings.command(&root, kind).to_owned();
        if command.is_empty() || cx.global::<Runs>().is_going(&root, kind) {
            return;
        }
        let output = Arc::new(Output::default());
        let (tx, news) = async_channel::bounded(2);
        #[cfg(feature = "snapshots")]
        if !snap::may_run(&command) {
            return;
        }
        let task = match Task::start(&command, &root, output.clone(), tx) {
            Ok(task) => task,
            Err(e) => {
                let title = trf("“%@” couldn’t be started.", &[&command]);
                self.fail(title, platform::error(e.raw_os_error().unwrap_or(0)));
                return cx.notify();
            }
        };
        let viewing_this =
            self.panel == OUTPUT && self.runner.root == root && self.runner.kind == Some(kind);
        let runs = cx.global_mut::<Runs>();
        runs.jobs.retain(|j| j.kind != kind || j.root != root);
        runs.next += 1;
        runs.turn += 1;
        let id = runs.next;
        runs.jobs.push(Job {
            id,
            root,
            kind,
            command,
            since: Instant::now(),
            took: Duration::ZERO,
            state: State::Going,
            stopping: false,
            output,
            address: None,
            task: Some(task),
        });
        if viewing_this {
            self.runner.lines.set(0);
            self.runner.seen = Some((id, 0));
            if self.runner.tick.is_none() {
                self.tick(cx);
            }
        }
        cx.spawn(async move |this, cx| {
            let mut over = None;
            while over.is_none() {
                match news.recv().await {
                    Ok(News::More) => {}
                    Ok(News::Over(code)) => over = Some(code),
                    Err(_) => over = Some(None),
                }
                while over.is_none() {
                    match news.try_recv() {
                        Ok(News::More) => {}
                        Ok(News::Over(code)) => over = Some(code),
                        Err(async_channel::TryRecvError::Closed) => over = Some(None),
                        Err(async_channel::TryRecvError::Empty) => break,
                    }
                }
                let told = cx.update(|cx| {
                    let (needs_addr, viewed) = {
                        let runs = cx.global::<Runs>();
                        let job = runs.jobs.iter().find(|j| j.id == id)?;
                        let needs_addr = job.address.is_none() && job.output.has_address();
                        let viewed = runs.someone_views(&job.root, job.kind, cx);
                        (needs_addr, viewed)
                    };
                    if !needs_addr && over.is_none() && !viewed {
                        return None;
                    }
                    let runs = cx.global_mut::<Runs>();
                    let job = runs.jobs.iter_mut().find(|j| j.id == id)?;
                    if needs_addr {
                        let address = job
                            .output
                            .log
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .address
                            .clone();
                        if job.address != address {
                            job.address = address;
                            runs.turn += 1
                        }
                    }
                    let code = over?;
                    job.task = None;
                    job.took = job.since.elapsed();
                    job.state = match code {
                        _ if job.stopping => State::Stopped,
                        Some(0) => State::Done,
                        code => State::Failed(code),
                    };
                    runs.turn += 1;
                    let job = runs.jobs.iter().find(|j| j.id == id)?;
                    Some((job.told(), job.state))
                });
                if let Some(((text, symbol), _)) = told {
                    this.update(cx, |app, cx| app.announce(text, symbol, cx))
                        .ok();
                }
                if over.is_some() {
                    break;
                }
                // Hundreds of lines a second are drawn as fast as one can see.
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        })
        .detach();
        cx.notify()
    }
    fn stop_run(&mut self, root: &Path, kind: Kind, cx: &mut Cx) {
        if !cx.global::<Runs>().is_going(root, kind) {
            return;
        }
        let going = |j: &&mut Job| j.kind == kind && j.root == root && j.state == State::Going;
        let runs = cx.global_mut::<Runs>();
        let Some(job) = runs.jobs.iter_mut().find(going) else {
            return;
        };
        let Some(task) = &job.task else { return };
        // Asked twice, it no longer gets time to put things away.
        if std::mem::replace(&mut job.stopping, true) {
            return task.signal(libc::SIGKILL);
        }
        task.signal(libc::SIGINT);
        runs.turn += 1;
        let id = job.id;
        cx.spawn(async move |_, cx| {
            for signal in [libc::SIGTERM, libc::SIGKILL] {
                cx.background_executor().timer(PATIENCE).await;
                cx.update(|cx| {
                    let runs = cx.global::<Runs>();
                    let job = runs.jobs.iter().find(|j| j.id == id);
                    if let Some(task) = job.and_then(|j| j.task.as_ref()) {
                        task.signal(signal)
                    }
                })
            }
        })
        .detach()
    }
    fn set_up(&mut self, root: PathBuf, w: &mut Window, cx: &mut Cx) {
        let now = self.settings.commands.get(&root).cloned();
        let new = now.is_none();
        let now = now.unwrap_or_default();
        self.runner = Sheet {
            root: root.clone(),
            ..Default::default()
        };
        self.other.update(cx, |other, _| other.fill(now.build));
        self.prompt(SETUP, now.run, w, cx);
        let task = cx.background_executor().spawn({
            let root = root.clone();
            async move { suggest::all(&root) }
        });
        cx.spawn(async move |this, cx| {
            let offers = task.await;
            this.update(cx, |app, cx| {
                if app.panel != SETUP || app.runner.root != root {
                    return;
                }
                app.runner.offers = offers;
                let fields = [(Kind::Run, &app.input), (Kind::Build, &app.other)];
                // What is typed by then is what is wanted.
                if new && fields.iter().all(|(_, f)| f.read(cx).content.is_empty()) {
                    for (kind, field) in fields {
                        if let Some((_, c)) = app.runner.offers.iter().find(|o| o.0 == kind) {
                            let text = c.clone();
                            field.update(cx, |field, _| field.fill(text))
                        }
                    }
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    pub fn save_commands(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.panel != SETUP {
            return;
        }
        let read = |field: &Entity<input::TextInput>| field.read(cx).content.trim().to_owned();
        let commands = Commands {
            run: read(&self.input),
            build: read(&self.other),
        };
        let root = self.runner.root.clone();
        self.dismiss(w, cx);
        let all = &mut self.settings.commands;
        let old = all.get(&root).cloned().unwrap_or_default();
        if commands == old {
            return;
        }
        let known = if commands.run.is_empty() {
            "Build"
        } else {
            "Run"
        };
        let said = if commands.is_empty() {
            all.remove(&root);
            tr("Run and Build removed")
        } else {
            all.insert(root.clone(), commands);
            let key = menu::shortcut(known, &self.settings.shortcuts);
            let folder = paths::shown(&root);
            match known {
                _ if key.is_empty() => trf("“%@” is ready to run", &[&folder]),
                "Run" => trf("%1$@ now runs “%2$@”", &[&key, &folder]),
                _ => trf("%1$@ now builds “%2$@”", &[&key, &folder]),
            }
        };
        self.save(cx);
        // The new folder is followed from now on if another app moves it.
        self.scan_places(cx);
        self.announce(said, "play", cx)
    }
    fn show_output(&mut self, root: PathBuf, kind: Option<Kind>, w: &mut Window, cx: &mut Cx) {
        let (kind, job_id, version, going) = {
            let runs = cx.global::<Runs>();
            let Some(kind) = kind.or_else(|| runs.latest(&root).map(|j| j.kind)) else {
                return;
            };
            let Some(job) = runs.job(&root, kind) else {
                return;
            };
            (kind, job.id, job.output.version(), job.state == State::Going)
        };
        let me = cx.entity();
        if !cx.global::<Runs>().has_viewer(&me) {
            let runs = cx.global_mut::<Runs>();
            runs.viewers.retain(|w| w.upgrade().is_some());
            runs.viewers.push(me.downgrade());
        }
        self.runner = Sheet {
            root,
            kind: Some(kind),
            seen: Some((job_id, version)),
            ..Default::default()
        };
        self.panel = OUTPUT;
        w.focus(&self.focus, cx);
        if going {
            self.tick(cx);
        }
        cx.notify()
    }
    /// The time it takes goes on while someone looks at it.
    fn tick(&mut self, cx: &mut Cx) {
        self.runner.tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let on = this.update(cx, |app, cx| {
                    let going = app.panel == OUTPUT
                        && app
                            .runner
                            .kind
                            .is_some_and(|k| cx.global::<Runs>().is_going(&app.runner.root, k));
                    if going {
                        cx.notify()
                    } else {
                        app.runner.tick = None;
                    }
                    going
                });
                if !on.unwrap_or(false) {
                    return;
                }
            }
        }));
    }
    /// Whether this window shows anything that has changed.
    pub fn runs_changed(&mut self, cx: &mut Cx) {
        let (changed, start_tick) = {
            let runs = cx.global::<Runs>();
            let mut changed = false;
            if self.runs.turn != runs.turn {
                self.runs = runs.known();
                changed = true;
            }
            let mut start_tick = false;
            if self.panel == OUTPUT {
                let now = self
                    .runner
                    .kind
                    .and_then(|k| runs.job(&self.runner.root, k))
                    .map(|j| (j.id, j.output.version(), j.state == State::Going));
                let seen = now.map(|(id, v, _)| (id, v));
                if self.runner.seen.map(|(id, _)| id) != seen.map(|(id, _)| id) {
                    self.runner.lines.set(0);
                }
                if self.runner.seen != seen {
                    self.runner.seen = seen;
                    changed = true;
                }
                let going = now.is_some_and(|(_, _, going)| going);
                if !going {
                    self.runner.tick = None;
                } else if self.runner.tick.is_none() {
                    start_tick = true;
                }
            } else {
                self.runner.tick = None;
            }
            (changed, start_tick)
        };
        if start_tick {
            self.tick(cx);
        }
        if changed {
            cx.notify()
        }
    }
}
impl Job {
    fn told(&self) -> (String, &'static str) {
        let folder = paths::shown(&self.root);
        let time = span(self.took);
        match (self.state, self.kind) {
            (State::Going, _) => (String::new(), ""),
            (State::Stopped, _) => (trf("Stopped “%@”", &[&folder]), "stop.circle"),
            (State::Done, Kind::Build) => (
                trf("Built “%1$@” in %2$@", &[&folder, &time]),
                "checkmark.circle",
            ),
            (State::Done, Kind::Run) => (trf("“%@” has finished", &[&folder]), "checkmark.circle"),
            (State::Failed(_), Kind::Build) => (
                trf("“%@” couldn’t be built", &[&folder]),
                "exclamationmark.triangle",
            ),
            (State::Failed(_), Kind::Run) => (
                trf("“%@” ended with an error", &[&folder]),
                "exclamationmark.triangle",
            ),
        }
    }
    /// One line for the head of its output.
    fn words(&self) -> String {
        let time = span(match self.state {
            State::Going => self.since.elapsed(),
            _ => self.took,
        });
        match self.state {
            State::Going if self.stopping => tr("Stopping…"),
            State::Going => trf("Running for %@", &[&time]),
            State::Done => trf("Finished in %@", &[&time]),
            State::Stopped => trf("Stopped after %@", &[&time]),
            State::Failed(Some(code)) => trf("Failed with code %1$@ after %2$@", &[&code, &time]),
            State::Failed(None) => trf("Ended by the system after %@", &[&time]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn the_nearest_folder_with_commands_counts() {
        let some = Commands {
            run: "make".into(),
            ..Default::default()
        };
        let all: HashMap<PathBuf, Commands> = ["/p/web", "/p/web/api"]
            .map(|p| (p.into(), some.clone()))
            .into();
        let of = |path: &str| root_of(&all, Path::new(path)).map(|p| p.to_str().unwrap());
        assert_eq!(of("/p/web"), Some("/p/web"));
        assert_eq!(of("/p/web/src/ui"), Some("/p/web"));
        assert_eq!(of("/p/web/api/v1"), Some("/p/web/api"));
        assert_eq!(of("/p/website"), None);
        assert_eq!(of("/p"), None);
        assert_eq!(root_of(&HashMap::new(), Path::new("/p/web/src")), None);
    }
    #[::core::prelude::v1::test]
    fn pane_caches_looks_like_project_until_rows_change() {
        let base = std::env::temp_dir().join(format!("found-pane-proj-{}", std::process::id()));
        let dir_file = base.join("with-file");
        let dir_folder = base.join("with-folder");
        let dir_pkg = base.join("with-pkg");
        std::fs::create_dir_all(&dir_file).unwrap();
        std::fs::write(dir_file.join("Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(dir_folder.join("Cargo.toml")).unwrap();
        std::fs::create_dir_all(&dir_pkg).unwrap();
        std::fs::write(dir_pkg.join("package.json"), "{}").unwrap();

        let order = settings::Options::default().order();
        let mut pane = Pane::new(dir_file.clone());
        assert!(!pane.looks_like_project());
        pane.rows = Arc::new(listing::list(&dir_file, true, order).unwrap());
        pane.renew();
        assert!(pane.looks_like_project());
        assert!(pane.looks_like_project());
        // A folder named Cargo.toml is not a project marker file.
        pane.rows = Arc::new(listing::list(&dir_folder, true, order).unwrap());
        pane.renew();
        assert!(!pane.looks_like_project());
        // Even replacing the Arc without renew() invalidates via pointer key.
        pane.rows = Arc::new(listing::list(&dir_pkg, true, order).unwrap());
        assert!(pane.looks_like_project());

        let _ = std::fs::remove_dir_all(&base);
    }
    #[::core::prelude::v1::test]
    fn commands_are_saved_and_follow_their_folder() {
        let mut s = Settings::default();
        let commands = Commands {
            run: "npm run dev".into(),
            build: String::new(),
        };
        s.commands.insert("/p/web".into(), commands.clone());
        let text = serde_json::to_string(&s).unwrap();
        let mut s: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(s.command(Path::new("/p/web"), Kind::Run), "npm run dev");
        s.moved(&load::Moves::new(&vec![("/p".into(), "/q".into())], vec![]));
        assert_eq!(s.commands.get(Path::new("/q/web")), Some(&commands));
        assert!(s.root_of(Path::new("/p/web")).is_none());
        // Settings from before there were any.
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(old.commands.is_empty());
    }
    #[::core::prelude::v1::test]
    fn how_long_it_took_is_short() {
        let of = |s| span(Duration::from_secs(s));
        assert_eq!([of(0), of(8), of(185)], ["<1 s", "8 s", "3 min 5 s"]);
        assert_eq!(of(7380), "2 h 3 min");
    }
}
