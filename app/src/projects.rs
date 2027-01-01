//! One project index per app. All filesystem discovery and Git subprocesses
//! run off the UI thread, including when several windows visit the same repo.
mod actions;
pub mod clean;
pub mod find;
mod git;
pub mod github;
mod icon;
pub mod map;
pub mod merge;
pub mod order;
mod ui;
mod window;
pub use ui::{BRANCH, PROJECTS, WORKTREES};
pub mod changed;
pub use ui::{ChangeLayout, Part, UNCOMMITTED, is_first_place};
pub use window::{offers, open as open_window};
use super::*;
use git::Repo;
pub use git::Tree;
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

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
    order: Vec<PathBuf>,
    excluded: HashSet<PathBuf>,
    labels: HashMap<PathBuf, Label>,
    projects: PathBuf,
    worktrees: PathBuf,
    editor: String,
    terminal: String,
    // Migration from versions with a standalone project sidebar.
    #[serde(skip_serializing)]
    pub hidden: bool,
    #[serde(skip_serializing)]
    pub collapsed: bool,
    decorations: bool,
    dim_ignored: bool,
    /// Read what a changed file says now, not what changed in it.
    contents: bool,
    discover: bool,
    cleaning: clean::Rules,
    /// What the map of a project shows, and whether its files are there instead.
    map: map::View,
    map_hidden: bool,
    history: bool,
    /// Its pull requests or issues, in the place of all of that.
    github: github::Tab,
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
            order: vec![],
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
            map: Default::default(),
            map_hidden: false,
            history: false,
            github: Default::default(),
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
    fn pin(&mut self, id: PathBuf, on: bool) {
        self.pins.retain(|i| *i != id);
        self.order.retain(|i| *i != id);
        if on {
            if !self.order.is_empty() {
                self.order.insert(0, id.clone());
            }
            self.pins.insert(0, id);
        }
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
    repo_roots: HashSet<PathBuf>,
    pinned: HashSet<PathBuf>,
    listed_count: usize,
    prefs: Arc<Preferences>,
    scanning: bool,
    issue: Option<String>,
    busy: bool,
    clean: Arc<clean::Shown>,
    pub version: u64,
}
/// Directory-scoped Git decoration lookup so a folder view resolves `Index::at(dir)`
/// once per frame instead of once per visible file row.
pub struct DirGit<'a, 'd> {
    index: &'a Index,
    dir: &'d Path,
    tree: Option<&'a Tree>,
    decorations: bool,
    dim_ignored: bool,
}
impl<'a, 'd> DirGit<'a, 'd> {
    pub fn row_decoration(&self, e: &Entry) -> (bool, Option<&'a str>) {
        if !self.decorations && !self.dim_ignored {
            return (false, None);
        }
        let tree = if !e.is_dir && !e.is_symlink && e.path.parent() == Some(self.dir) {
            self.tree
        } else {
            self.index.at(&e.path).map(|(_, t)| t)
        };
        let Some(tree) = tree else {
            return (false, None);
        };
        // A checkout is a folder with changes to the one it is in.
        let whole = e.path == tree.root && !tree.changes.is_empty();
        let mark = tree.mark(&e.path).or(whole.then_some("●"));
        let Some(mark) = mark else {
            return (false, None);
        };
        let dim = self.dim_ignored && mark == "!";
        let badge = (self.decorations && mark != "!").then_some(mark);
        (dim, badge)
    }
}
impl Index {
    fn sort(&mut self) {
        let p = &self.prefs;
        let positions: HashMap<_, _> = p.order.iter().enumerate().map(|(n, id)| (id, n)).collect();
        self.repos.sort_by_cached_key(|r| {
            (
                positions.get(&r.id).copied().unwrap_or(usize::MAX),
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
    // Keep positions for checkouts that are temporarily offline during a scan.
    fn moved_order(&self, id: &Path, before: Option<&Path>) -> Vec<PathBuf> {
        let mut order = self.prefs.order.clone();
        let known: HashSet<_> = self.prefs.order.iter().collect();
        order.extend(
            self.repos
                .iter()
                .filter(|r| !known.contains(&r.id))
                .map(|r| r.id.clone()),
        );
        order.retain(|i| i != id);
        let at = order
            .iter()
            .position(|i| Some(i.as_path()) == before)
            .unwrap_or(order.len());
        order.insert(at, id.to_owned());
        order
    }
    // Cache the closest checkout for visible files independently of library size.
    fn reindex(&mut self) {
        self.by_root.clear();
        self.repo_roots.clear();
        self.pinned.clear();
        self.pinned.extend(self.prefs.pins.iter().cloned());
        self.listed_count = 0;
        for (ri, repo) in self.repos.iter().enumerate() {
            self.repo_roots.insert(repo.root().to_owned());
            if !self.prefs.excluded.contains(&repo.id) {
                self.listed_count += 1;
            }
            for (ti, tree) in repo.trees.iter().enumerate() {
                if !tree.missing && !tree.bare {
                    self.by_root.insert(tree.root.clone(), (ri, ti));
                }
            }
        }
    }
    pub fn has_root(&self, root: &Path) -> bool {
        self.repo_roots.contains(root)
    }
    fn is_pinned(&self, id: &Path) -> bool {
        self.pinned.contains(id)
    }
    pub(crate) fn at(&self, path: &Path) -> Option<(&Repo, &Tree)> {
        if self.by_root.is_empty() {
            return None;
        }
        let &(ri, ti) = path.ancestors().find_map(|p| self.by_root.get(p))?;
        let repo = &self.repos[ri];
        Some((repo, &repo.trees[ti]))
    }
    /// The checkout that is this very folder, and what it is called.
    pub fn named(&self, path: &Path) -> Option<(String, &Tree)> {
        let &(ri, ti) = self.by_root.get(path)?;
        let repo = &self.repos[ri];
        let title = match ti {
            0 => self.prefs.title(repo),
            _ => name(path),
        };
        Some((title, &repo.trees[ti]))
    }
    /// The checkout that is this very folder, and its custom project icon if it
    /// is the main checkout.
    pub fn checkout(&self, path: &Path) -> Option<(&Tree, Option<&Path>)> {
        let &(ri, ti) = self.by_root.get(path)?;
        let repo = &self.repos[ri];
        let tree = &repo.trees[ti];
        let main = repo.checkouts().next().is_some_and(|m| m.root == tree.root);
        Some((tree, main.then(|| repo.icon.as_deref()).flatten()))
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
    pub fn for_dir<'a, 'd>(&'a self, dir: &'d Path) -> DirGit<'a, 'd> {
        let decorations = self.prefs.decorations;
        let dim_ignored = self.prefs.dim_ignored;
        let tree = if self.by_root.is_empty() || (!decorations && !dim_ignored) {
            None
        } else {
            self.at(dir).map(|(_, t)| t)
        };
        DirGit {
            index: self,
            dir,
            tree,
            decorations,
            dim_ignored,
        }
    }
    pub fn row_decoration(&self, e: &Entry, dir: &Path) -> (bool, Option<&str>) {
        self.for_dir(dir).row_decoration(e)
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
    /// The file whose diff is on show.
    diffed: Option<PathBuf>,
    preview: Arc<Vec<SharedString>>,
    preview_list: Option<ListState>,
    preview_leash: Option<archive::Leash>,
    changes_scroll: UniformListScrollHandle,
    serial: u64,
    watched: changed::Watched,
    pub(crate) merge: merge::State,
    pub(crate) maps: [map::Map; 2],
    pub(crate) avatars: map::avatars::Cache,
    pub(crate) github: github::State,
    /// What is about to be cleaned, and whether someone picked it.
    asked: Vec<(PathBuf, Option<clean::News>)>,
    by_hand: bool,
    /// The same for worktrees, and whether the sheet is about those.
    asked_trees: Vec<(clean::trees::Case, clean::trees::Fit)>,
    asked_trees_rules: Option<clean::trees::Rules>,
    sees_trees: bool,
    /// What a time is counted in.
    unit: usize,
}
pub struct Library {
    pub index: Arc<Index>,
    requests: mpsc::Sender<Request>,
    refreshed: Instant,
    scan_id: u64,
    latest_scan_id: Arc<AtomicU64>,
    busy: bool,
}
impl Global for Library {}
enum Request {
    Scan(u64, Vec<PathBuf>, Vec<PathBuf>),
    Visit(PathBuf),
    PassiveVisit(PathBuf),
}
const PASSIVE_COOLDOWN: Duration = Duration::from_secs(5);
enum Event {
    Found(Arc<Repo>),
    Done(u64, HashSet<PathBuf>, HashSet<PathBuf>, Option<String>),
    Lost(PathBuf),
}

fn scan_superseded(scan_id: u64, latest: &AtomicU64) -> bool {
    let cur = latest.load(Ordering::Acquire);
    cur != 0 && cur != scan_id
}

/// Hidden, made by a build or an app: no folder with projects in it.
fn is_no_place(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "node_modules" | "vendor" | "target" | "build" | "dist" | "DerivedData"
        )
        || name.ends_with(".app")
}
fn discover_cancellable(
    roots: Vec<PathBuf>,
    scan_id: Option<u64>,
    latest: &AtomicU64,
) -> (Vec<PathBuf>, bool) {
    let mut queue: VecDeque<_> = roots.into_iter().map(|p| (p, 0)).collect();
    let mut found = vec![];
    let mut budget = 20000;
    while let Some((dir, depth)) = queue.pop_front() {
        if let Some(id) = scan_id
            && scan_superseded(id, latest)
        {
            return (found, false);
        }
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
            if is_no_place(&name) {
                continue;
            }
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                queue.push_back((entry.path(), depth + 1))
            }
        }
    }
    (found, false)
}

/// What the folders someone wants to add are.
#[derive(Default)]
struct Added {
    projects: Vec<PathBuf>,
    /// Folders with projects in them.
    roots: Vec<PathBuf>,
    empty: Vec<PathBuf>,
}
impl Added {
    fn sort(folders: Vec<PathBuf>) -> Self {
        let mut all = Self::default();
        for dir in folders {
            let (found, limited) = discover(vec![dir.clone()]);
            if found.first() == Some(&dir) {
                all.projects.push(dir)
            } else if limited || !found.is_empty() {
                all.roots.push(dir)
            } else {
                all.empty.push(dir)
            }
        }
        all
    }
}

fn discover(roots: Vec<PathBuf>) -> (Vec<PathBuf>, bool) {
    discover_cancellable(roots, None, &AtomicU64::new(0))
}

#[cfg(test)]
fn worker(rx: mpsc::Receiver<Request>, tx: async_channel::Sender<Event>) {
    worker_loop(rx, tx, Arc::new(AtomicU64::new(0)));
}

fn worker_loop(
    rx: mpsc::Receiver<Request>,
    tx: async_channel::Sender<Event>,
    latest_scan_id: Arc<AtomicU64>,
) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Visit,
        Passive,
        Scan,
    }
    let mut last_inspected: HashMap<PathBuf, Instant> = HashMap::new();
    let mut known_roots: HashMap<PathBuf, PathBuf> = HashMap::new();
    while let Ok(first) = rx.recv() {
        let mut visits = HashSet::new();
        let mut passive_visits = HashSet::new();
        let mut scan = None;
        for req in std::iter::once(first).chain(rx.try_iter()) {
            match req {
                Request::Scan(id, roots, known) => scan = Some((id, roots, known)),
                Request::Visit(path) => {
                    visits.insert(path);
                }
                Request::PassiveVisit(path) => {
                    passive_visits.insert(path);
                }
            }
        }
        let scanned = scan
            .as_ref()
            .map(|(id, _, known)| (*id, known.iter().cloned().collect::<HashSet<_>>()));
        let active_scan_id = scan.as_ref().map(|(id, _, _)| *id);
        let mut issue = None;
        let mut items: Vec<(PathBuf, Kind)> = vec![];
        for visit in visits {
            if let Some(root) = visit.ancestors().find(|p| p.join(".git").exists()) {
                items.push((root.to_owned(), Kind::Visit));
            } else {
                let _ = tx.send_blocking(Event::Lost(visit));
            }
        }
        for visit in passive_visits {
            if let Some(root) = visit.ancestors().find(|p| p.join(".git").exists()) {
                let fresh = known_roots
                    .get(root)
                    .and_then(|id| last_inspected.get(id))
                    .is_some_and(|at| at.elapsed() < PASSIVE_COOLDOWN);
                if !fresh {
                    items.push((root.to_owned(), Kind::Passive));
                }
            } else {
                let _ = tx.send_blocking(Event::Lost(visit));
            }
        }
        if let Some((scan_id, folders, known)) = scan
            && !scan_superseded(scan_id, &latest_scan_id)
        {
            let (new, limited) = discover_cancellable(folders, Some(scan_id), &latest_scan_id);
            if limited {
                issue = Some(tr("Scan limit reached. Add a more specific folder."))
            }
            if !scan_superseded(scan_id, &latest_scan_id) {
                items.extend(
                    known
                        .into_iter()
                        .filter(|p| p.join(".git").exists())
                        .map(|p| (p, Kind::Scan)),
                );
                items.extend(new.into_iter().map(|p| (p, Kind::Scan)));
            }
        }
        // Prioritize explicit visits ahead of passive visits and scan entries.
        let mut queue = VecDeque::with_capacity(items.len());
        let mut dedup: HashMap<PathBuf, Kind> = HashMap::with_capacity(items.len());
        for (root, kind) in items {
            if !dedup.contains_key(&root) {
                dedup.insert(root.clone(), kind);
                queue.push_back((root, kind));
            }
        }
        struct Shared {
            queue: VecDeque<(PathBuf, Kind)>,
            checked: HashSet<PathBuf>,
            in_flight: HashSet<PathBuf>,
            seen: HashSet<PathBuf>,
            issue: Option<String>,
            inspected: Vec<(PathBuf, Vec<PathBuf>, Instant)>,
        }
        let last_inspected_ref = &last_inspected;
        let latest_ref = &latest_scan_id;
        let run_one = |shared: &std::sync::Mutex<Shared>| {
            loop {
                let (root, kind) = {
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        let Some((root, kind)) = s.queue.pop_front() else {
                            return;
                        };
                        if kind == Kind::Scan
                            && let Some(scan_id) = active_scan_id
                            && scan_superseded(scan_id, latest_ref)
                        {
                            continue;
                        }
                        if s.checked.insert(root.clone()) {
                            break (root, kind);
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
                if kind == Kind::Passive
                    && last_inspected_ref
                        .get(&id)
                        .is_some_and(|at| at.elapsed() < PASSIVE_COOLDOWN)
                {
                    continue;
                }
                {
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    if s.seen.contains(&id) || !s.in_flight.insert(id.clone()) {
                        continue;
                    }
                }
                match git::inspect(&root, id.clone()) {
                    Ok(repo) => {
                        let roots: Vec<PathBuf> =
                            repo.trees.iter().map(|t| t.root.clone()).collect();
                        let inspected_at = repo.inspected;
                        {
                            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                            s.in_flight.remove(&id);
                            s.seen.insert(id.clone());
                            s.checked.extend(roots.iter().cloned());
                            s.inspected.push((id, roots, inspected_at));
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
            inspected: Vec::new(),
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
        for (id, tree_roots, at) in shared.inspected {
            last_inspected.insert(id.clone(), at);
            for tree_root in tree_roots {
                known_roots.insert(tree_root, id.clone());
            }
        }
        if let Some((scan_id, scanned)) = scanned
            && !scan_superseded(scan_id, &latest_scan_id)
        {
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
            prefs: Arc::new(prefs),
            ..Default::default()
        }),
        requests,
        refreshed: Instant::now(),
        scan_id: 0,
        latest_scan_id: Arc::new(AtomicU64::new(0)),
        busy: false,
    });
}
/// The projects of the made-up home, looked at as always.
#[cfg(feature = "snapshots")]
pub fn init_git(cx: &mut App) {
    // The made-up home is inside the repository of Found, which is not in it.
    let prefs = Preferences {
        roots: vec![home().join("Projects")],
        discover: false,
        ..Default::default()
    };
    start(prefs, cx)
}
pub fn start(prefs: Preferences, cx: &mut App) {
    let (requests, rx) = mpsc::channel();
    let (tx, events) = async_channel::unbounded();
    let latest_scan_id = Arc::new(AtomicU64::new(0));
    let worker_scan_id = latest_scan_id.clone();
    std::thread::spawn(move || worker_loop(rx, tx, worker_scan_id));
    cx.set_global(Library {
        index: Arc::new(Index {
            prefs: Arc::new(prefs),
            ..Default::default()
        }),
        requests,
        refreshed: Instant::now(),
        scan_id: 0,
        latest_scan_id,
        busy: false,
    });
    refresh(cx);
    clean::start(cx);
    cx.spawn(async move |cx| {
        while let Ok(first) = events.recv().await {
            let mut batch = vec![first];
            while let Ok(ev) = events.try_recv() {
                batch.push(ev);
            }
            if batch.iter().any(|e| matches!(e, Event::Found(_)))
                && !batch.iter().any(|e| matches!(e, Event::Done(..)))
            {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                while let Ok(ev) = events.try_recv() {
                    batch.push(ev);
                }
            }
            cx.update(|cx| {
                // Guard no-op Event::Lost storms before touching global_mut / Arc::make_mut.
                let any_effect = {
                    let lib = cx.global::<Library>();
                    batch.iter().any(|ev| match ev {
                        Event::Lost(path) => {
                            lib.index.at(path).is_some() || lib.index.has_root(path)
                        }
                        Event::Found(_) | Event::Done(..) => true,
                    })
                };
                if !any_effect {
                    return;
                }
                let lib = cx.global_mut::<Library>();
                let current_scan = lib.scan_id;
                let requests = lib.requests.clone();
                let index = Arc::make_mut(&mut lib.index);
                let mut need_sort = false;
                let mut changed = false;
                for event in batch {
                    match event {
                        Event::Found(repo) => {
                            index
                                .repos
                                .retain(|r| r.id != repo.id && r.root() != repo.root());
                            index.repos.push(repo);
                            need_sort = true;
                            changed = true;
                        }
                        Event::Lost(path) => {
                            if let Some((repo_id, next_root, is_main)) = index
                                .repos
                                .iter()
                                .flat_map(|r| r.trees.iter().map(move |t| (r, t)))
                                .filter(|(_, t)| {
                                    !t.missing && !t.bare && path.starts_with(&t.root)
                                })
                                .max_by_key(|(_, t)| t.root.as_os_str().len())
                                .map(|(r, t)| {
                                    let is_main = t.root == r.root();
                                    let fallback = r
                                        .trees
                                        .iter()
                                        .find(|other| other.available() && other.root != t.root)
                                        .map(|other| other.root.clone());
                                    (r.id.clone(), fallback, is_main)
                                })
                            {
                                if is_main {
                                    index.repos.retain(|r| r.id != repo_id);
                                    changed = true;
                                } else if let Some(next_root) = next_root {
                                    // A linked worktree disappeared: re-inspect a surviving checkout.
                                    let _ = requests.send(Request::Visit(next_root));
                                } else {
                                    index.repos.retain(|r| r.id != repo_id);
                                    changed = true;
                                }
                            } else if index.repos.iter().any(|r| r.root() == path) {
                                index.repos.retain(|r| r.root() != path);
                                changed = true;
                            }
                        }
                        Event::Done(scan_id, scanned, seen, issue) => {
                            if scan_id != current_scan {
                                continue;
                            }
                            index.scanning = false;
                            index.issue = issue;
                            // A visit queued after the scan was requested may have
                            // discovered another checkout outside the scan folders.
                            index
                                .repos
                                .retain(|r| !scanned.contains(r.root()) || seen.contains(&r.id));
                            changed = true;
                        }
                    }
                }
                if !changed {
                    return;
                }
                if need_sort {
                    index.sort();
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
                        let prefs = Arc::make_mut(&mut index.prefs);
                        prefs.remembered = known;
                        prefs.save()
                    }
                }
            })
        }
    })
    .detach()
}
pub fn is_busy(cx: &App) -> bool {
    cx.try_global::<Library>()
        .is_some_and(|lib| lib.busy || lib.index.busy)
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
    lib.latest_scan_id.store(scan_id, Ordering::Release);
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
/// Passive navigation visit: skips re-inspecting an already-known repo whose
/// status was freshly inspected recently.
pub fn visit_passive(path: &Path, cx: &App) {
    let lib = cx.global::<Library>();
    if let Some((repo, _)) = lib.index.at(path) {
        if repo.inspected.elapsed() < PASSIVE_COOLDOWN {
            return;
        }
        let _ = lib.requests.send(Request::PassiveVisit(path.to_owned()));
    } else if lib.index.prefs.discover {
        let _ = lib.requests.send(Request::PassiveVisit(path.to_owned()));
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
    pub fn project_order_choices(&self, m: &mut context::Choices) {
        if !self.projects.index.prefs.order.is_empty() {
            m.add(tr("Reset Project Order"), |app, _, cx| {
                app.configure(cx, |p| p.order.clear())
            });
        }
    }
    pub fn move_project(&mut self, id: &Path, before: Option<&Path>, cx: &mut Cx) {
        if before == Some(id) || !self.projects.index.listed().any(|r| r.id == id) {
            return;
        }
        let order = self.projects.index.moved_order(id, before);
        self.configure(cx, |p| p.order = order);
    }
    fn configure(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Preferences)) {
        let lib = cx.global_mut::<Library>();
        let index = Arc::make_mut(&mut lib.index);
        let prefs = Arc::make_mut(&mut index.prefs);
        change(prefs);
        index.sort();
        index.reindex();
        index.version = index.version.wrapping_add(1);
        index.prefs.save();
        let next = lib.index.clone();
        self.changes_came(next, cx)
    }
    pub fn clear_git_preview(&mut self) {
        self.projects.serial += 1;
        self.projects.preview_leash = None;
        if !self.projects.preview.is_empty() || self.projects.preview_list.is_some() {
            self.projects.preview = Arc::default();
            self.projects.preview_list = None;
        }
    }
    // The folder underneath a Projects search must never receive a Git command.
    pub fn git_path(&self) -> Option<&Path> {
        let pane = self.pane();
        if pane.find.projects {
            if pane.selected.len() != 1 {
                return None;
            }
            return pane.selected.iter().next().map(PathBuf::as_path);
        }
        Some(pane.path())
    }
    pub fn git_state(&self) -> (bool, bool) {
        self.git_path()
            .map_or((false, false), |path| self.projects.index.repo_state(path))
    }
    pub fn in_repo(&self) -> bool {
        self.git_state().0
    }
}

#[cfg(test)]
mod tests;
