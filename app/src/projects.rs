//! One project index per app. All filesystem discovery and Git subprocesses
//! run off the UI thread, including when several windows visit the same repo.
mod actions;
pub mod clean;
mod git;
mod ui;
pub mod changed;
use super::*;
use git::{Repo, Tree};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, fs, sync::mpsc};

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct Label {
    alias: String,
    group: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    roots: Vec<PathBuf>,
    remembered: Vec<PathBuf>,
    pins: Vec<PathBuf>,
    excluded: HashSet<PathBuf>,
    labels: HashMap<PathBuf, Label>,
    projects: PathBuf,
    worktrees: PathBuf,
    editor: String,
    terminal: String,
    hidden: bool,
    collapsed: bool,
    decorations: bool,
    dim_ignored: bool,
    /// Read what a changed file says now, not what changed in it.
    contents: bool,
    discover: bool,
    cleaning: clean::Rules,
}
impl Default for Preferences {
    fn default() -> Self {
        let projects = home().join("Developer");
        Self {
            roots: vec![
                projects.clone(),
                home().join("Projects"),
                home().join(".t3/projects"),
            ],
            worktrees: projects.join(".worktrees"),
            projects,
            remembered: vec![],
            pins: vec![],
            excluded: Default::default(),
            labels: Default::default(),
            editor: "Visual Studio Code".into(),
            terminal: "Terminal".into(),
            hidden: false,
            collapsed: false,
            decorations: true,
            dim_ignored: true,
            contents: false,
            discover: true,
            cleaning: Default::default(),
        }
    }
}
impl Preferences {
    fn title(&self, r: &Repo) -> String {
        self.labels
            .get(&r.id)
            .map(|l| l.alias.clone())
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| name(r.root()))
    }
    fn group(&self, r: &Repo) -> &str {
        self.labels.get(&r.id).map_or("", |l| l.group.as_str())
    }
    fn save(&self) {
        static WRITER: std::sync::LazyLock<mpsc::Sender<Preferences>> =
            std::sync::LazyLock::new(|| settings::writer("projects.json"));
        let _ = WRITER.send(self.clone());
    }
}

#[derive(Default, Clone)]
pub struct Index {
    repos: Vec<Arc<Repo>>,
    by_root: HashMap<PathBuf, (usize, usize)>,
    prefs: Preferences,
    scanning: bool,
    issue: Option<String>,
    busy: bool,
    clean: Arc<clean::Shown>,
    pub version: u64,
}
impl Index {
    fn sort(&mut self) {
        let p = &self.prefs;
        self.repos.sort_by_cached_key(|r| {
            (
                p.pins
                    .iter()
                    .position(|id| *id == r.id)
                    .unwrap_or(usize::MAX),
                p.group(r).to_lowercase(),
                p.title(r).to_lowercase(),
                r.id.clone(),
            )
        });
    }
    // Look up the closest checkout, including nested projects. This runs
    // for every visible file, so the cost should not grow with the library.
    fn reindex(&mut self) {
        self.by_root.clear();
        for (ri, repo) in self.repos.iter().enumerate() {
            for (ti, tree) in repo.trees.iter().enumerate() {
                if !tree.missing && !tree.bare {
                    self.by_root.insert(tree.root.clone(), (ri, ti));
                }
            }
        }
    }
    fn at(&self, path: &Path) -> Option<(&Repo, &Tree)> {
        if self.by_root.is_empty() {
            return None;
        }
        let &(ri, ti) = path.ancestors().find_map(|p| self.by_root.get(p))?;
        let repo = &self.repos[ri];
        Some((repo, &repo.trees[ti]))
    }
    fn listed(&self) -> impl Iterator<Item = &Arc<Repo>> {
        self.repos
            .iter()
            .filter(|r| !self.prefs.excluded.contains(&r.id))
    }
    pub fn repo_state(&self, path: &Path) -> (bool, bool) {
        match self.at(path) {
            Some((r, _)) => (true, r.remote.is_some()),
            None => (false, false),
        }
    }
    pub fn row_decoration(&self, e: &Entry, dir: &Path) -> (bool, Option<&str>) {
        if self.by_root.is_empty() || (!self.prefs.decorations && !self.prefs.dim_ignored) {
            return (false, None);
        }
        let tree = if !e.is_dir && !e.is_symlink && e.path.parent() == Some(dir) {
            self.at(dir)
        } else {
            self.at(&e.path)
        };
        let Some((_, tree)) = tree else {
            return (false, None);
        };
        // A checkout is a folder with changes to the one it is in.
        let whole = e.path == tree.root && !tree.changes.is_empty();
        let mark = tree.mark(&e.path).or(whole.then_some("●"));
        let Some(mark) = mark else {
            return (false, None);
        };
        let dim = self.prefs.dim_ignored && mark == "!";
        let badge = (self.prefs.decorations && mark != "!").then_some(mark);
        (dim, badge)
    }
    pub fn info(&self, path: &Path) -> Option<String> {
        let (r, t) = self.at(path)?;
        let mut details = vec![self.prefs.title(r), t.branch.clone()];
        if let Some(mark) = t.mark(path) {
            details.push(match mark {
                "!" => tr("Ignored"),
                "?" => tr("Untracked"),
                "●" => tr("Changed"),
                code => code.to_owned(),
            })
        }
        Some(details.join("  /  "))
    }
    pub fn destinations(&self) -> impl Iterator<Item = (String, PathBuf)> + '_ {
        self.listed().flat_map(move |r| {
            r.trees.iter().filter(|t| t.available()).map(move |t| {
                (
                    format!("{}  /  {}", self.prefs.title(r), t.branch),
                    t.root.clone(),
                )
            })
        })
    }
}

#[derive(Default)]
pub struct State {
    pub index: Arc<Index>,
    expanded: HashSet<PathBuf>,
    target: PathBuf,
    id: PathBuf,
    branch: Option<String>,
    action: &'static str,
    description: String,
    input: &'static str,
    other: &'static str,
    existing: bool,
    copy_env: bool,
    open_editor: bool,
    destination: Option<PathBuf>,
    selection: Vec<PathBuf>,
    preview: Arc<Vec<SharedString>>,
    preview_list: Option<ListState>,
    changes_scroll: UniformListScrollHandle,
    serial: u64,
    watched: changed::Watched,
    /// What is about to be cleaned, and whether someone picked it.
    asked: Vec<(PathBuf, Option<clean::News>)>,
    by_hand: bool,
}
pub struct Library {
    index: Arc<Index>,
    requests: mpsc::Sender<Request>,
    refreshed: Instant,
    scan_id: u64,
}
impl Global for Library {}
enum Request {
    Scan(u64, Vec<PathBuf>, Vec<PathBuf>),
    Visit(PathBuf),
}
enum Event {
    Found(Arc<Repo>),
    Done(u64, HashSet<PathBuf>, HashSet<PathBuf>, Option<String>),
    Lost(PathBuf),
}

fn discover(roots: Vec<PathBuf>) -> (Vec<PathBuf>, bool) {
    let mut queue: VecDeque<_> = roots.into_iter().map(|p| (p, 0)).collect();
    let mut found = vec![];
    let mut budget = 20000;
    while let Some((dir, depth)) = queue.pop_front() {
        if dir.join(".git").exists() {
            found.push(dir);
            continue;
        }
        if depth >= 6 {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if budget == 0 {
                return (found, true);
            }
            budget -= 1;
            let file = entry.file_name();
            let name = file.to_string_lossy();
            if name.starts_with('.')
                || matches!(
                    &*name,
                    "node_modules" | "vendor" | "target" | "build" | "dist" | "DerivedData"
                )
                || name.ends_with(".app")
            {
                continue;
            }
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                queue.push_back((entry.path(), depth + 1))
            }
        }
    }
    (found, false)
}

fn worker(rx: mpsc::Receiver<Request>, tx: async_channel::Sender<Event>) {
    while let Ok(first) = rx.recv() {
        let mut visits = HashSet::new();
        let mut scan = None;
        for req in std::iter::once(first).chain(rx.try_iter()) {
            match req {
                Request::Scan(id, roots, known) => scan = Some((id, roots, known)),
                Request::Visit(path) => {
                    visits.insert(path);
                }
            }
        }
        let scanned = scan
            .as_ref()
            .map(|(id, _, known)| (*id, known.iter().cloned().collect()));
        let mut issue = None;
        let mut roots = vec![];
        for visit in visits {
            if let Some(root) = visit.ancestors().find(|p| p.join(".git").exists()) {
                roots.push(root.to_owned());
            } else {
                let _ = tx.send_blocking(Event::Lost(visit));
            }
        }
        if let Some((_, folders, known)) = scan {
            let (new, limited) = discover(folders);
            if limited {
                issue = Some(tr("Scan limit reached. Add a more specific folder."))
            }
            roots.extend(known.into_iter().filter(|p| p.join(".git").exists()));
            roots.extend(new);
        }
        let mut queue = VecDeque::with_capacity(roots.len());
        let mut dedup = HashSet::with_capacity(roots.len());
        for root in roots {
            if dedup.insert(root.clone()) {
                queue.push_back(root);
            }
        }
        struct Shared {
            queue: VecDeque<PathBuf>,
            checked: HashSet<PathBuf>,
            in_flight: HashSet<PathBuf>,
            seen: HashSet<PathBuf>,
            issue: Option<String>,
        }
        let run_one = |shared: &std::sync::Mutex<Shared>| {
            loop {
                let root = {
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        let Some(root) = s.queue.pop_front() else {
                            return;
                        };
                        if s.checked.insert(root.clone()) {
                            break root;
                        }
                    }
                };
                let id = match git::common(&root) {
                    Ok(id) => id,
                    Err(e) => {
                        shared.lock().unwrap_or_else(|e| e.into_inner()).issue =
                            Some(format!("{} • {e}", paths::short(&root)));
                        continue;
                    }
                };
                {
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    if s.seen.contains(&id) || !s.in_flight.insert(id.clone()) {
                        continue;
                    }
                }
                match git::inspect(&root, id.clone()) {
                    Ok(repo) => {
                        {
                            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                            s.in_flight.remove(&id);
                            s.seen.insert(id);
                            s.checked.extend(repo.trees.iter().map(|t| t.root.clone()));
                        }
                        let _ = tx.send_blocking(Event::Found(Arc::new(repo)));
                    }
                    Err(e) => {
                        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                        s.in_flight.remove(&id);
                        s.issue = Some(format!("{} • {e}", paths::short(&root)));
                    }
                }
            }
        };
        let workers = queue.len().min(4);
        let shared = std::sync::Mutex::new(Shared {
            queue,
            checked: HashSet::new(),
            in_flight: HashSet::new(),
            seen: HashSet::new(),
            issue,
        });
        if workers <= 1 {
            run_one(&shared);
        } else {
            std::thread::scope(|s| {
                for _ in 0..workers {
                    s.spawn(|| run_one(&shared));
                }
            });
        }
        let shared = shared.into_inner().unwrap_or_else(|e| e.into_inner());
        if let Some((scan_id, scanned)) = scanned {
            let _ = tx.send_blocking(Event::Done(scan_id, scanned, shared.seen, shared.issue));
        }
    }
}
pub fn read_preferences() -> Preferences {
    fs::read(settings::data_dir().join("projects.json"))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}
#[cfg(feature = "snapshots")]
pub fn init_empty(cx: &mut App) {
    let (requests, _rx) = mpsc::channel();
    let mut prefs = Preferences::default();
    prefs.roots.clear();
    prefs.discover = false;
    cx.set_global(Library {
        index: Arc::new(Index {
            prefs,
            ..Default::default()
        }),
        requests,
        refreshed: Instant::now(),
        scan_id: 0,
    });
}
/// The projects of the made-up home, looked at as always.
#[cfg(feature = "snapshots")]
pub fn init_git(cx: &mut App) {
    let mut prefs = Preferences::default();
    prefs.roots = vec![home().join("Projects")];
    // The made-up home is inside the repository of Found, which is not in it.
    prefs.discover = false;
    start(prefs, cx)
}
pub fn start(prefs: Preferences, cx: &mut App) {
    let (requests, rx) = mpsc::channel();
    let (tx, events) = async_channel::unbounded();
    std::thread::spawn(move || worker(rx, tx));
    cx.set_global(Library {
        index: Arc::new(Index {
            prefs,
            ..Default::default()
        }),
        requests,
        refreshed: Instant::now(),
        scan_id: 0,
    });
    refresh(cx);
    clean::start(cx);
    cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            cx.update(|cx| {
                let lib = cx.global_mut::<Library>();
                let current_scan = lib.scan_id;
                let requests = lib.requests.clone();
                let index = Arc::make_mut(&mut lib.index);
                match event {
                    Event::Found(repo) => {
                        index
                            .repos
                            .retain(|r| r.id != repo.id && r.root() != repo.root());
                        index.repos.push(repo);
                        index.sort();
                    }
                    Event::Lost(path) => {
                        if let Some((repo, tree)) = index.at(&path) {
                            let repo_id = repo.id.clone();
                            let main_root = repo.root().to_owned();
                            let is_main = tree.root == main_root;
                            if is_main {
                                index.repos.retain(|r| r.id != repo_id);
                            } else {
                                // A linked worktree disappeared: re-inspect the main checkout.
                                let _ = requests.send(Request::Visit(main_root));
                            }
                        } else {
                            index.repos.retain(|r| r.root() != path);
                        }
                    }
                    Event::Done(scan_id, scanned, seen, issue) => {
                        if scan_id == current_scan {
                            index.scanning = false;
                            index.issue = issue;
                        }
                        // A visit queued after the scan was requested may have
                        // discovered another checkout outside the scan folders.
                        index
                            .repos
                            .retain(|r| !scanned.contains(r.root()) || seen.contains(&r.id));
                    }
                }
                index.reindex();
                index.version = index.version.wrapping_add(1);
                if !index.scanning {
                    let known: Vec<_> = index
                        .repos
                        .iter()
                        .filter_map(|r| {
                            r.trees
                                .iter()
                                .find(|t| t.available())
                                .map(|t| t.root.clone())
                        })
                        .collect();
                    if known != index.prefs.remembered {
                        index.prefs.remembered = known;
                        index.prefs.save()
                    }
                }
            })
        }
    })
    .detach()
}
pub fn is_busy(cx: &App) -> bool {
    cx.try_global::<Library>().is_some_and(|lib| lib.index.busy)
}
pub fn on_activation(cx: &mut App) {
    let lib = cx.global::<Library>();
    if !lib.index.scanning && lib.refreshed.elapsed().as_secs() >= 60 {
        refresh(cx)
    }
}
pub fn refresh(cx: &mut App) {
    let lib = cx.global_mut::<Library>();
    lib.scan_id += 1;
    let scan_id = lib.scan_id;
    let index = Arc::make_mut(&mut lib.index);
    lib.refreshed = Instant::now();
    index.scanning = true;
    index.version = index.version.wrapping_add(1);
    let mut known = index.prefs.remembered.clone();
    known.extend(index.repos.iter().map(|r| r.root().to_owned()));
    let _ = lib
        .requests
        .send(Request::Scan(scan_id, index.prefs.roots.clone(), known));
}
pub fn visit(path: &Path, cx: &App) {
    let lib = cx.global::<Library>();
    if lib.index.prefs.discover || lib.index.at(path).is_some() {
        let _ = lib.requests.send(Request::Visit(path.to_owned()));
    }
}
impl Browser {
    pub fn observe_projects(&mut self, cx: &mut Cx) {
        self.projects.index = cx.global::<Library>().index.clone();
        cx.observe_global::<Library>(|app, cx| {
            let index = cx.global::<Library>().index.clone();
            app.changes_came(index, cx)
        })
        .detach()
    }
    fn configure(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Preferences)) {
        let lib = cx.global_mut::<Library>();
        let index = Arc::make_mut(&mut lib.index);
        change(&mut index.prefs);
        index.sort();
        index.reindex();
        index.version = index.version.wrapping_add(1);
        index.prefs.save();
        self.projects.index = lib.index.clone();
        cx.notify()
    }
    pub fn clear_git_preview(&mut self) {
        self.projects.serial += 1;
        if !self.projects.preview.is_empty() || self.projects.preview_list.is_some() {
            self.projects.preview = Arc::default();
            self.projects.preview_list = None;
        }
    }
    pub fn in_repo(&self) -> bool {
        self.projects.index.at(self.pane().path()).is_some()
    }
}

#[cfg(test)]
mod tests;
