//! What a project is on GitHub: its pull requests and issues, a place for new
//! projects, and forks. Everything goes through `gh.rs`, in the background,
//! and nothing on GitHub changes without a click on a button that says so.
use super::*;
mod data;
mod fork;
mod gh;
mod local;
mod publish;
mod sheet;
mod text;
mod views;
use archive::Leash;
use data::{Detail, Filter, Kind, List};
pub(super) use gh::{find as find_gh, hide_secrets, signed};
pub(super) use local::{is_unpublished, push_args};
use gh::{Hub, Slug, Trouble};
use locale::trf;

/// The sheet of everything that asks for something on its way to GitHub.
pub const PANEL: &str = "GitHub";
/// How long an answer counts as what is there now.
const FRESH: Duration = Duration::from_secs(90);
/// More than anyone looks at in one sitting.
const KEPT: usize = 60;

/// Which of the two is on show instead of the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tab {
    #[default]
    Off,
    Pulls,
    Issues,
}
impl Tab {
    fn kind(self) -> Option<Kind> {
        match self {
            Self::Off => None,
            Self::Pulls => Some(Kind::Pull),
            Self::Issues => Some(Kind::Issue),
        }
    }
}

/// Something GitHub was asked for: what it said, why it did not, or neither yet.
struct Slot<T> {
    value: Option<Arc<T>>,
    trouble: Option<Trouble>,
    asked: Option<Instant>,
    /// Let go of, the question is taken back.
    leash: Option<Leash>,
    ticket: u64,
}
impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            value: None,
            trouble: None,
            asked: None,
            leash: None,
            ticket: 0,
        }
    }
}
impl<T> Slot<T> {
    fn is_due(&self) -> bool {
        self.leash.is_none()
            && match (self.asked, &self.trouble) {
                (None, _) => true,
                // What went wrong is asked again when someone says so.
                (_, Some(_)) => false,
                (Some(at), None) => at.elapsed() > FRESH,
            }
    }
    fn begin(&mut self, ticket: u64) -> archive::Stop {
        let leash = Leash::default();
        let stop = leash.stop();
        self.leash = Some(leash);
        self.asked = Some(Instant::now());
        self.ticket = ticket;
        stop
    }
    fn finish(&mut self, ticket: u64, answer: Result<T, Trouble>) {
        if self.ticket != ticket {
            return;
        }
        self.leash = None;
        match answer {
            Ok(value) => {
                self.value = Some(Arc::new(value));
                self.trouble = None
            }
            Err(Trouble::Stopped) => self.asked = None,
            Err(e) => self.trouble = Some(e),
        }
    }
    /// Nobody looks at it any more.
    fn leave(&mut self) {
        if self.leash.take().is_some() {
            self.asked = None;
            self.ticket = 0
        }
    }
}
type Of = (Slug, Kind, Filter);
type One = (Slug, Kind, u64);

/// What a pane shows of a project.
#[derive(Default)]
struct Here {
    root: PathBuf,
    pulls: Filter,
    issues: Filter,
    /// The repository this one was forked from is on show.
    original: bool,
    open: Option<One>,
    /// What the pane is waiting for.
    list: Option<Of>,
    rows: UniformListScrollHandle,
    text: ScrollHandle,
}
impl Here {
    fn filter(&self, kind: Kind) -> Filter {
        match kind {
            Kind::Pull => self.pulls,
            Kind::Issue => self.issues,
        }
    }
}
/// A branch pushed from the New Pull Request sheet, so the sheet reopens for
/// that exact repository once the push finishes.
pub(super) struct Pushed {
    pub root: PathBuf,
    pub own: Slug,
    pub original: bool,
}
#[derive(Default)]
pub struct State {
    lists: HashMap<Of, Slot<List>>,
    ones: HashMap<One, Slot<Detail>>,
    here: [Here; 2],
    ticket: u64,
    pub(super) form: Option<sheet::Form>,
    /// What was typed in a sheet that was left, by what it was about.
    drafts: HashMap<String, Vec<String>>,
    /// The project whose branch is pushed so that a pull request can follow.
    pub(super) pushes: Option<Pushed>,
}
impl State {
    fn next_ticket(&mut self) -> u64 {
        self.ticket += 1;
        self.ticket
    }
    /// Something changed there: what is known is shown until the news come.
    fn touched(&mut self, slug: &Slug) {
        for (key, slot) in &mut self.lists {
            if key.0.is(slug) {
                slot.leave();
                slot.asked = None
            }
        }
        for (key, slot) in &mut self.ones {
            if key.0.is(slug) {
                slot.leave();
                slot.asked = None
            }
        }
    }
    pub fn clear_pushes(&mut self) {
        self.pushes = None
    }
    /// Someone may have signed in, or got back to a network.
    pub fn again(&mut self) {
        fn clear<K, T>(all: &mut HashMap<K, Slot<T>>) {
            for slot in all.values_mut() {
                if slot.trouble.take().is_some() {
                    slot.asked = None
                }
            }
        }
        clear(&mut self.lists);
        clear(&mut self.ones);
        if let Some(form) = &mut self.form {
            form.again()
        }
    }
    /// Take back what no pane waits for.
    fn settle(&mut self) {
        let here = &self.here;
        for (key, slot) in &mut self.lists {
            if !here.iter().any(|h| h.list.as_ref() == Some(key)) {
                slot.leave()
            }
        }
        for (key, slot) in &mut self.ones {
            if !here
                .iter()
                .any(|h| h.list.is_some() && h.open.as_ref() == Some(key))
            {
                slot.leave()
            }
        }
        fn trim<K: Clone + Eq + std::hash::Hash, T>(
            all: &mut HashMap<K, Slot<T>>,
            used: impl Fn(&K) -> bool,
        ) {
            while all.len() > KEPT {
                let old = all.iter().filter(|(key, _)| !used(key));
                let Some((key, _)) = old.min_by_key(|(_, slot)| slot.asked) else {
                    return;
                };
                let key = key.clone();
                all.remove(&key);
            }
        }
        trim(&mut self.lists, |key| {
            here.iter().any(|h| h.list.as_ref() == Some(key))
        });
        trim(&mut self.ones, |key| {
            here.iter().any(|h| h.open.as_ref() == Some(key))
        });
    }
}

/// An address of GitHub in the browser of the person.
fn browse(url: &str, cx: &mut Cx) {
    #[cfg(feature = "snapshots")]
    return {
        let _ = cx;
        snap::instead("open", &[Path::new(url)])
    };
    #[cfg(not(feature = "snapshots"))]
    cx.open_url(url)
}
fn page(slug: &Slug, kind: Kind, number: u64) -> String {
    let part = match kind {
        Kind::Pull => "pull",
        Kind::Issue => "issues",
    };
    format!("{}/{part}/{number}", slug.web())
}

impl Browser {
    /// The repository on GitHub that a folder is a checkout of.
    fn slug_at(&self, path: &Path) -> Option<Slug> {
        Slug::of(self.projects.index.at(path)?.0.remote.as_deref()?)
    }
    /// What this pane shows instead of the map, and of which repository.
    fn github_tab(&self, i: usize) -> Option<(Kind, Slug)> {
        let kind = self.projects.index.prefs.github.kind()?;
        let (repo, _) = self.mapped(i)?;
        Some((kind, Slug::of(repo.remote.as_deref()?)?))
    }
    pub fn shows_github(&self, i: usize) -> bool {
        self.github_tab(i).is_some()
    }
    /// Another tab came to the front, or another project, or Get Info closed.
    pub fn leave_github(&mut self, i: usize) {
        let all = &mut self.projects.github;
        let here = &mut all.here[i];
        if here.list.is_some() {
            here.list = None;
            all.settle()
        }
    }
    fn load_list(&mut self, key: Of, more: bool, cx: &mut Cx) {
        let all = &mut self.projects.github;
        if all.lists.get(&key).is_some_and(|s| s.leash.is_some()) {
            return;
        }
        let ticket = all.next_ticket();
        let slot = all.lists.entry(key.clone()).or_default();
        let before = slot.value.clone().filter(|_| more);
        let stop = slot.begin(ticket);
        let of = key.clone();
        let task = cx.background_executor().spawn(async move {
            let (slug, kind, filter) = &of;
            let next = before.as_ref().and_then(|b| b.next.clone());
            let mut list = data::list(&Hub::here()?, slug, *kind, *filter, next.as_deref(), &stop)?;
            if let Some(before) = before {
                let known: HashSet<_> = before.items.iter().map(|n| n.number).collect();
                list.items.retain(|n| !known.contains(&n.number));
                list.items.splice(..0, before.items.iter().cloned());
            }
            Ok(list)
        });
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            this.update(cx, |app, cx| {
                if let Some(slot) = app.projects.github.lists.get_mut(&key) {
                    slot.finish(ticket, answer);
                    cx.notify()
                }
            })
            .ok();
        })
        .detach()
    }
    fn load_one(&mut self, key: One, cx: &mut Cx) {
        let all = &mut self.projects.github;
        if all.ones.get(&key).is_some_and(|s| s.leash.is_some()) {
            return;
        }
        let ticket = all.next_ticket();
        let stop = all.ones.entry(key.clone()).or_default().begin(ticket);
        let of = key.clone();
        let task = cx
            .background_executor()
            .spawn(async move { data::detail(&Hub::here()?, &of.0, of.1, of.2, &stop) });
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            this.update(cx, |app, cx| {
                if let Some(slot) = app.projects.github.ones.get_mut(&key) {
                    slot.finish(ticket, answer);
                    cx.notify()
                }
            })
            .ok();
        })
        .detach()
    }
    fn open_one(&mut self, i: usize, one: Option<One>, cx: &mut Cx) {
        let here = &mut self.projects.github.here[i];
        if here.open != one {
            here.open = one;
            here.text = ScrollHandle::new();
            self.projects.github.settle()
        }
        cx.notify()
    }
    /// Escape goes from what is open back to the list.
    pub fn close_github(&mut self, i: usize, cx: &mut Cx) -> bool {
        let open = self.shows_github(i) && self.projects.github.here[i].open.is_some();
        if open {
            self.open_one(i, None, cx)
        }
        open
    }
    /// Whether a command of the menus means something for the project in front.
    /// `None` if it is not about GitHub.
    pub fn github_enabled(&self, cmd: &str) -> Option<bool> {
        let at = |app: &Self| {
            app.git_path()
                .and_then(|path| app.projects.index.at(path))
                .map(|(repo, _)| repo.remote.clone())
        };
        Some(match cmd.trim_end_matches('…') {
            "New Project" => true,
            "Publish to GitHub" => at(self).is_some_and(|remote| remote.is_none()),
            "Pull Requests" | "Issues" | "Fork" => {
                at(self).is_some_and(|r| r.as_deref().and_then(Slug::of).is_some())
            }
            _ => return None,
        })
    }
    pub(super) fn github_action(
        &mut self,
        cmd: &'static str,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        match cmd {
            "New Project" => self.ask_new_project(w, cx),
            "Publish to GitHub" | "Fork" => {
                if let Some(root) = self.github_root() {
                    self.tree_on_github(cmd, &root, w, cx)
                }
            }
            "Pull Requests" | "Issues" => {
                let Some(root) = self.github_root() else {
                    return true;
                };
                let tab = match cmd {
                    "Issues" => Tab::Issues,
                    _ => Tab::Pulls,
                };
                self.configure(cx, |p| p.github = tab);
                // The window for its Git shows nothing else, so it is there already.
                if self.is_about_git() {
                    cx.notify();
                    return true;
                }
                // It is shown for the folder of the project, in its details.
                if !self.pane().find.projects && self.pane().path() != root {
                    self.go(root, cx)
                }
                if !self.pane().find.projects {
                    self.current().selected = HashSet::new().into()
                }
                if !self.inspector {
                    self.run("Get Info", w, cx)
                }
            }
            "GitHub Go" => self.submit_github(w, cx),
            "GitHub Stop" => self.stop_github(cx),
            _ => return false,
        }
        cx.notify();
        true
    }
    fn github_root(&self) -> Option<PathBuf> {
        let (_, tree) = self.projects.index.at(self.git_path()?)?;
        Some(tree.root.clone())
    }
    /// The same for a project of the list, from its menu.
    pub(super) fn tree_on_github(
        &mut self,
        cmd: &'static str,
        root: &Path,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.target_tree(root);
        match cmd {
            "Fork" => self.ask_fork(root, w, cx),
            _ => self.ask_publish(root, w, cx),
        }
        cx.notify()
    }
    /// What the right-click menu of a project has to say about GitHub.
    pub(super) fn github_choices(&self, m: &mut context::Choices, repo: &Repo, path: &Path) {
        let Some((cmd, label)) = (match &repo.remote {
            None => Some(("Publish to GitHub", "Publish to GitHub…")),
            Some(remote) => Slug::of(remote).map(|_| ("Fork", "Fork…")),
        }) else {
            return;
        };
        let root = path.to_owned();
        m.add(tr(label), move |a, w, cx| a.tree_on_github(cmd, &root, w, cx));
    }
}

#[cfg(feature = "snapshots")]
impl Browser {
    /// What the tabs and the sheet show, for `tell` and `expect`.
    pub fn github_told(&self, i: usize) -> Option<String> {
        let all = &self.projects.github;
        let mut told = String::new();
        if let Some((kind, _)) = self.github_tab(i) {
            let here = &all.here[i];
            let list = here.list.as_ref().and_then(|key| all.lists.get(key));
            told = format!("github {kind:?} {:?}", here.filter(kind));
            if let Some(list) = list.and_then(|l| l.value.as_ref()) {
                let rows = list.items.iter().map(|n| format!("#{} {:?}", n.number, n.state));
                told += &format!(" rows {}", rows.collect::<Vec<_>>().join(", "))
            }
            if let Some(e) = list.and_then(|l| l.trouble.as_ref()) {
                told += &format!(" trouble {e:?}")
            }
            if let Some(one) = &here.open {
                let slot = all.ones.get(one).and_then(|s| s.value.as_ref());
                let state = slot.map(|d| (d.item.state, d.said.len()));
                told += &format!(" open #{} {state:?}", one.2)
            }
        }
        if let Some(form) = all.form.as_ref().filter(|_| self.panel == PANEL) {
            told += &form.told()
        }
        (!told.is_empty()).then_some(told)
    }
    /// The buttons of the tabs and of the sheets, which have no command.
    pub fn pretend_github(&mut self, what: &str, w: &mut Window, cx: &mut Cx) {
        let i = self.active;
        let Some((kind, slug)) = self.github_tab(i) else {
            return self.pretend_form(what, cx);
        };
        if let Ok(number) = what.parse() {
            return self.open_one(i, Some((slug, kind, number)), cx);
        }
        let one = self.projects.github.here[i].open.clone();
        let of = |one: &One| self.projects.github.ones.get(one)?.value.clone();
        let detail = one.as_ref().and_then(of);
        let ask = match what {
            "issue" => return self.ask_issue(slug, w, cx),
            "pull" => return self.ask_pull(w, cx),
            "checkout" => {
                let (one, detail) = one.zip(detail).expect("nothing is open");
                return self.ask_check_out(i, one, detail, w, cx);
            }
            "close" => sheet::What::Close,
            "comment" => sheet::What::Comment,
            "merge" => sheet::What::Merge,
            _ => return self.pretend_form(what, cx),
        };
        let (one, detail) = one.zip(detail).expect("nothing is open");
        self.open_github(ask(one, detail), w, cx)
    }
}

#[cfg(test)]
mod tests;
