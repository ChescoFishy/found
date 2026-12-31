//! The sheets: what someone writes for GitHub, and what is asked before
//! something changes there. Return never sends anything, only a click does.
use super::gh::{Hub, Slug, Trouble};
use super::local::Branch;
use super::views::{Press, fit, press};
use super::*;
use archive::Stop;
use context::Choices;
use data::{Checks, Facts, Fits, Method, NewPull, Standing, State as Condition};
use publish::{Begin, IGNORES, License};
use theme::look;
use ui::{note, toggle};
use view::*;

/// A pull request on its way.
pub struct Draft {
    root: PathBuf,
    own: Slug,
    /// It goes to the repository this one was forked from.
    original: bool,
    facts: Option<Result<(Branch, Standing), Trouble>>,
    /// Commits that GitHub does not have, if that can be known.
    missing: Option<usize>,
    base: String,
    draft: bool,
}
/// The local checkout captured when opening the Check Out sheet.
#[derive(Clone, Debug)]
pub struct CheckOutTarget {
    pub root: PathBuf,
    pub id: PathBuf,
    pub branch: String,
}
pub enum What {
    Issue(Slug),
    Pull(Box<Draft>),
    Comment(One, Arc<Detail>),
    /// Or open it again.
    Close(One, Arc<Detail>),
    Merge(One, Arc<Detail>),
    CheckOut(One, Arc<Detail>, CheckOutTarget),
    Publish(publish::Plan),
    Fork(fork::Plan),
}
impl What {
    fn title(&self) -> &'static str {
        match self {
            Self::Issue(_) => "New Issue",
            Self::Pull(_) => "New Pull Request",
            Self::Comment(..) => "Comment",
            Self::Close(one, detail) => match (one.1, detail.item.state.is_open()) {
                (Kind::Pull, true) => "Close this pull request?",
                (Kind::Pull, false) => "Reopen this pull request?",
                (Kind::Issue, true) => "Close this issue?",
                (Kind::Issue, false) => "Reopen this issue?",
            },
            Self::Merge(..) => "Merge this pull request?",
            Self::CheckOut(..) => "Check out this branch?",
            Self::Publish(p) if p.new.is_some() => "New Project",
            Self::Publish(_) => "Publish to GitHub",
            Self::Fork(_) => "Fork",
        }
    }
    fn icon(&self) -> &'static str {
        match self {
            Self::Issue(_) => "smallcircle.filled.circle",
            Self::Comment(..) => "bubble.left",
            Self::Close(one, _) if one.1 == Kind::Issue => "checkmark.circle",
            Self::Close(..) | Self::Pull(_) => "git-pull-request",
            Self::Merge(..) => "git-merge",
            Self::CheckOut(..) => BRANCH,
            Self::Publish(p) if p.new.is_some() => PROJECTS,
            Self::Publish(_) => "square.and.arrow.up",
            Self::Fork(_) => "git-fork",
        }
    }
    /// What a draft of it is kept under.
    fn key(&self) -> Option<String> {
        match self {
            Self::Issue(slug) => Some(format!("issue {slug}")),
            Self::Pull(d) => {
                let branch = d.facts.as_ref()?.as_ref().ok()?.0.name.clone();
                Some(format!("pull {} {branch}", d.own))
            }
            Self::Comment(one, _) => Some(format!("comment {} {}", one.0, one.2)),
            _ => None,
        }
    }
    /// The fields, and how many rows those have that take more than one.
    fn fields(&self) -> &'static [(&'static str, Option<f32>)] {
        match self {
            Self::Issue(_) | Self::Pull(_) => {
                &[("Title", None), ("Description", Some(8.))]
            }
            Self::Comment(..) => &[("Comment", Some(8.))],
            Self::Publish(p) if p.new.is_some() => &[("Name", None), ("Description", None)],
            Self::Publish(_) => &[("Repository name", None), ("Description", None)],
            Self::Fork(_) => &[("Name", None)],
            _ => &[],
        }
    }
}
/// Said by whoever does it, just before each thing that is done.
pub struct Progress(async_channel::Sender<String>);
impl Progress {
    pub fn begin(&self, what: String) {
        let _ = self.0.try_send(what);
    }
    #[cfg(test)]
    pub fn kept() -> (Self, async_channel::Receiver<String>) {
        let (tx, rx) = async_channel::unbounded();
        (Self(tx), rx)
    }
}
/// What came of it.
pub enum Outcome {
    Written(Kind, Slug, u64),
    Commented,
    Changed(Condition),
    CheckedOut(String),
    /// A project, on this Mac alone or on GitHub as well.
    Made(Option<Slug>, PathBuf),
    Forked(Slug, PathBuf, bool),
}
/// That it is done, and where to go from here.
pub struct Over {
    said: String,
    web: Option<String>,
    folder: Option<PathBuf>,
}
pub struct Form {
    what: What,
    fields: Vec<Entity<input::TextInput>>,
    method: Method,
    /// Closed because it is done, and not because nobody will do it.
    done: bool,
    ticket: u64,
    leash: Option<Leash>,
    busy: bool,
    steps: Vec<String>,
    trouble: Option<Trouble>,
    over: Option<Over>,
    scroll: ScrollHandle,
}
impl Form {
    pub fn again(&mut self) {
        match &mut self.what {
            What::Pull(d) if matches!(d.facts, Some(Err(_))) => d.facts = None,
            What::Publish(p) if matches!(p.me, Some(Err(_))) => p.me = None,
            What::Fork(p) if matches!(p.facts, Some(Err(_))) => p.facts = None,
            _ => {}
        }
    }
    /// When the user switches back from Terminal, they may have switched `gh`
    /// accounts with `gh auth switch`; reload the account list before creating
    /// anything on GitHub, returning the previously selected login so it can be
    /// preserved if still present.
    pub(super) fn refresh_account(&mut self) -> Option<String> {
        if self.busy || self.over.is_some() {
            return None;
        }
        match &mut self.what {
            What::Publish(p) if p.publish && p.made().slug.is_none() => {
                let prev = p.owner().map(|o| o.login.clone());
                p.me = None;
                prev
            }
            What::Fork(p) if p.publish && p.made().slug.is_none() => {
                let prev = p.owner().map(|o| o.login.clone());
                p.facts = None;
                prev
            }
            _ => None,
        }
    }
    fn text(&self, n: usize, cx: &App) -> String {
        self.fields
            .get(n)
            .map_or_default(|f| f.read(cx).content.trim().to_owned())
    }
    fn raw_text(&self, n: usize, cx: &App) -> String {
        self.fields
            .get(n)
            .map_or_default(|f| f.read(cx).content.to_string())
    }
    /// The GitHub page to check when a mutation ended without confirmation.
    fn web(&self) -> Option<String> {
        match &self.what {
            What::Issue(slug) => Some(format!("{}/issues", slug.web())),
            What::Pull(d) => Some(format!("{}/pulls", d.own.web())),
            What::Comment(one, _) | What::Close(one, _) | What::Merge(one, _) => {
                Some(page(&one.0, one.1, one.2))
            }
            What::Publish(p) => p
                .made()
                .slug
                .map(|s| s.web())
                .or_else(|| p.owner().map(|o| format!("https://github.com/{}", o.login))),
            What::Fork(p) => Some(p.of.web()),
            What::CheckOut(..) => None,
        }
    }
    /// Whether there is something to wait for before it can be sent.
    fn wants(&self) -> bool {
        match &self.what {
            What::Pull(d) => d.facts.is_none(),
            What::Publish(p) => p.publish && p.me.is_none(),
            What::Fork(p) => p.publish && p.facts.is_none(),
            _ => false,
        }
    }
}
impl State {
    pub fn fields(&self) -> impl Iterator<Item = &Entity<input::TextInput>> {
        self.form.iter().flat_map(|f| f.fields.iter())
    }
}
type Answers = Result<Outcome, Trouble>;
type Work = Box<dyn FnOnce(&Stop, &Progress) -> Answers + Send>;

impl Browser {
    pub(super) fn ask_issue(&mut self, slug: Slug, w: &mut Window, cx: &mut Cx) {
        self.open_github(What::Issue(slug), w, cx)
    }
    pub(super) fn ask_check_out(
        &mut self,
        i: usize,
        one: One,
        detail: Arc<Detail>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let Some((repo, tree)) = self.mapped(i) else {
            return;
        };
        let target = CheckOutTarget {
            root: tree.root.clone(),
            id: repo.id.clone(),
            branch: tree.branch.clone(),
        };
        self.open_github(What::CheckOut(one, detail, target), w, cx)
    }
    pub(super) fn retry_github(&mut self, cx: &mut Cx) {
        self.projects.github.again();
        if self
            .projects
            .github
            .form
            .as_ref()
            .is_some_and(|f| !f.busy && f.wants())
        {
            self.look_up(cx);
        }
        cx.notify()
    }
    pub fn github_activated(&mut self, cx: &mut Cx) {
        self.projects.github.again();
        if self.panel == PANEL
            && let Some(form) = &mut self.projects.github.form
        {
            let keep = form.refresh_account();
            if !form.busy && form.wants() {
                self.look_up_keeping(keep, cx);
            }
        }
    }
    pub(super) fn ask_pull(&mut self, w: &mut Window, cx: &mut Cx) {
        let i = self.active;
        let Some((_, own)) = self.github_tab(i) else {
            return;
        };
        let root = self
            .mapped(i)
            .map_or_default(|(_, tree)| tree.root.clone());
        let original = self.projects.github.here[i].original;
        self.ask_pull_of(root, own, original, w, cx)
    }
    fn ask_pull_of(
        &mut self,
        root: PathBuf,
        own: Slug,
        original: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let draft = Draft {
            root,
            own,
            original,
            facts: None,
            missing: None,
            base: String::new(),
            draft: false,
        };
        self.open_github(What::Pull(Box::new(draft)), w, cx)
    }
    pub(super) fn ask_new_project(&mut self, w: &mut Window, cx: &mut Cx) {
        let begin = Begin {
            readme: true,
            ignore: Some(0),
            license: License::None,
        };
        let place = self.projects.index.prefs.projects.clone();
        let plan = publish::Plan::new(place, Some(begin));
        self.open_github(What::Publish(plan), w, cx)
    }
    pub(super) fn ask_publish(&mut self, root: &Path, w: &mut Window, cx: &mut Cx) {
        let plan = publish::Plan::new(root.to_owned(), None);
        self.open_github(What::Publish(plan), w, cx)
    }
    pub(super) fn ask_fork(&mut self, root: &Path, w: &mut Window, cx: &mut Cx) {
        let Some(of) = self.slug_at(root) else {
            return;
        };
        let plan = fork::Plan {
            root: root.to_owned(),
            of,
            publish: true,
            facts: None,
            owner: 0,
            point: false,
            place: self.projects.index.prefs.projects.clone(),
            remotes: vec![],
            made: Default::default(),
        };
        self.open_github(What::Fork(plan), w, cx)
    }

    /// Open a sheet. One that is still at work comes back instead.
    pub(super) fn open_github(&mut self, what: What, w: &mut Window, cx: &mut Cx) {
        self.keep_draft(cx);
        let all = &mut self.projects.github;
        all.pushes = None;
        if all.form.as_ref().is_some_and(|f| f.busy) {
            self.panel = PANEL;
            w.focus(&self.focus, cx);
            return cx.notify();
        }
        let mut start = vec![String::new(); what.fields().len()];
        match &what {
            What::Publish(p) if p.new.is_none() => {
                let title = self.projects.index.at(&p.root).map(|(r, _)| name(r.root()));
                start[0] = publish::repo_name(&title.unwrap_or_default())
            }
            What::Fork(p) => start[0] = p.of.name.clone(),
            _ => {}
        }
        let all = &mut self.projects.github;
        if let Some(draft) = what.key().and_then(|key| all.drafts.get(&key)) {
            start.clone_from(draft)
        }
        let fields: Vec<_> = what
            .fields()
            .iter()
            .zip(start)
            .map(|((label, rows), text)| {
                cx.new(|cx| {
                    let mut field = input::TextInput::new(cx);
                    if let Some(rows) = rows {
                        field = field.with_rows(*rows)
                    }
                    field.call(tr(label));
                    field.fill(text);
                    field
                })
            })
            .collect();
        for field in &fields {
            // What is typed changes what the sheet says will happen.
            cx.observe(field, |_, _, cx| cx.notify()).detach()
        }
        let method = match &what {
            What::Merge(_, d) => d
                .pull
                .as_ref()
                .and_then(|p| p.methods.first().copied())
                .unwrap_or_default(),
            _ => Method::Merge,
        };
        let focus = match fields.first() {
            Some(first) => first.focus_handle(cx),
            None => self.focus.clone(),
        };
        let ticket = all.next_ticket();
        all.form = Some(Form {
            what,
            fields,
            method,
            done: true,
            ticket,
            leash: None,
            busy: false,
            steps: vec![],
            trouble: None,
            over: None,
            scroll: ScrollHandle::new(),
        });
        self.panel = PANEL;
        w.focus(&focus, cx);
        self.look_up(cx);
        cx.notify()
    }
    /// What a sheet has to know before it can say what it will do.
    fn look_up(&mut self, cx: &mut Cx) {
        self.look_up_keeping(None, cx)
    }
    fn look_up_keeping(&mut self, keep_owner: Option<String>, cx: &mut Cx) {
        let all = &mut self.projects.github;
        let ticket = all.next_ticket();
        let Some(form) = &mut all.form else { return };
        form.ticket = ticket;
        let leash = Leash::default();
        let stop = leash.stop();
        form.leash = Some(leash);
        match &form.what {
            What::Pull(d) => {
                let (root, own) = (d.root.clone(), d.own.clone());
                let work = async move {
                    let look = || {
                        let mut branch = local::branch(&root)?;
                        let hub = Hub::here()?;
                        let mut there = data::standing(&hub, &own, &branch.name, &stop)?;
                        // It can be called something else over there.
                        if there.commit.is_none()
                            && let Some(name) = branch.there.clone()
                            && name != there.main
                        {
                            let other = data::standing(&hub, &own, &name, &stop)?;
                            if other.commit.is_some() {
                                there = other
                            }
                        } else {
                            branch.there = None
                        }
                        let missing = there
                            .commit
                            .as_ref()
                            .and_then(|c| local::missing_there(&root, c, &branch.head));
                        Ok((branch, there, missing))
                    };
                    look()
                };
                self.told(ticket, work, cx, |app, answer, cx| {
                    let Some(Form {
                        what: What::Pull(d),
                        fields,
                        ..
                    }) = &mut app.projects.github.form
                    else {
                        return;
                    };
                    d.facts = Some(answer.map(|(branch, there, missing)| {
                        d.missing = missing;
                        (branch, there)
                    }));
                    let Some(Ok((branch, there))) = &d.facts else {
                        return;
                    };
                    let parent = there.parent.as_ref().filter(|_| d.original);
                    d.original = parent.is_some();
                    d.base = parent.map_or(&there.main, |p| &p.1).clone();
                    let (title, text) = (branch.subject.clone(), branch.text.clone());
                    let key = format!("pull {} {}", d.own, branch.name);
                    let fields = fields.clone();
                    let draft = app.projects.github.drafts.get(&key).cloned();
                    let start = draft.unwrap_or_else(|| vec![title, text]);
                    for (field, text) in fields.iter().zip(start) {
                        field.update(cx, |f, cx| {
                            if f.content.is_empty() {
                                f.fill(text)
                            }
                            cx.notify()
                        })
                    }
                })
            }
            What::Publish(p) => {
                let root = p.new.is_none().then(|| p.root.clone());
                let (known, wanted) = (p.stock.is_some(), p.publish && p.me.is_none());
                let prev_login = keep_owner.or_else(|| p.owner().map(|o| o.login.clone()));
                if let Some(root) = root.filter(|_| !known) {
                    let stop = stop.clone();
                    let work = async move { Ok(local::stock(&root, &stop)) };
                    self.told(ticket, work, cx, |app, answer, _| {
                        if let Some(Form {
                            what: What::Publish(p),
                            ..
                        }) = &mut app.projects.github.form
                        {
                            p.stock = answer.ok().map(Arc::new)
                        }
                    })
                }
                if wanted {
                    let work = async move { data::me(&Hub::here()?, &stop) };
                    self.told(ticket, work, cx, move |app, answer, _| {
                        if let Some(Form {
                            what: What::Publish(p),
                            ..
                        }) = &mut app.projects.github.form
                        {
                            if let Ok(facts) = &answer {
                                p.owner = prev_login
                                    .as_deref()
                                    .and_then(|login| {
                                        facts
                                            .owners
                                            .iter()
                                            .position(|o| o.login.eq_ignore_ascii_case(login))
                                    })
                                    .unwrap_or(0);
                            }
                            p.me = Some(answer.map(Arc::new))
                        }
                    })
                }
            }
            What::Fork(p) if p.publish && p.facts.is_none() => {
                let (root, of) = (p.root.clone(), p.of.clone());
                let prev_login = keep_owner.or_else(|| p.owner().map(|o| o.login.clone()));
                let work = async move {
                    let remotes = local::remotes(&root);
                    let facts = Hub::here().and_then(|hub| data::facts(&hub, &of, &stop));
                    Ok((facts, remotes))
                };
                self.told(ticket, work, cx, move |app, answer, _| {
                    if let Some(Form {
                        what: What::Fork(p),
                        ..
                    }) = &mut app.projects.github.form
                        && let Ok((facts, remotes)) = answer
                    {
                        p.remotes = remotes;
                        // It can have another name by now.
                        if let Ok(Facts { slug: Some(slug), .. }) = &facts {
                            p.of = slug.clone()
                        }
                        p.facts = Some(facts.map(Arc::new));
                        let owners = p.owners();
                        p.owner = prev_login
                            .as_deref()
                            .and_then(|login| {
                                owners
                                    .iter()
                                    .position(|o| o.login.eq_ignore_ascii_case(login))
                            })
                            .unwrap_or(0);
                    }
                })
            }
            _ => {}
        }
    }
    /// Find something out in the background, for the sheet that is open.
    fn told<T: Send + 'static>(
        &self,
        ticket: u64,
        work: impl Future<Output = Result<T, Trouble>> + Send + 'static,
        cx: &mut Cx,
        then: impl FnOnce(&mut Self, Result<T, Trouble>, &mut Cx) + 'static,
    ) {
        let task = cx.background_executor().spawn(work);
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            this.update(cx, |app, cx| {
                let form = app.projects.github.form.as_ref();
                if form.is_some_and(|f| f.ticket == ticket) {
                    then(app, answer, cx);
                    cx.notify()
                }
            })
            .ok();
        })
        .detach()
    }
    /// What was typed so far waits for whoever comes back to it.
    pub(super) fn keep_draft(&mut self, cx: &mut Cx) {
        let all = &mut self.projects.github;
        let Some(form) = all.form.as_ref().filter(|f| !f.busy && f.over.is_none()) else {
            return;
        };
        if let Some(key) = form.what.key() {
            let texts: Vec<_> = (0..form.fields.len())
                .map(|n| form.raw_text(n, cx))
                .collect();
            let trimmed: Vec<_> = texts.iter().map(|s| s.trim()).collect();
            // What the last commit says is no draft: the next one says more.
            let own = matches!(&form.what, What::Pull(d) if matches!(&d.facts, Some(Ok((branch, _)))
                if trimmed[..] == [branch.subject.trim(), branch.text.trim()]));
            if own || trimmed.iter().all(|s| s.is_empty()) {
                all.drafts.remove(&key);
            } else {
                all.drafts.insert(key, texts);
            }
        }
    }
    /// The sheet was closed. What it began goes on and says how it ended.
    pub fn leave_github_sheet(&mut self, cx: &mut Cx) {
        self.keep_draft(cx);
        let all = &mut self.projects.github;
        if all.form.as_ref().is_some_and(|f| !f.busy) {
            all.form = None
        }
    }
    pub fn github_field_after(&self, back: bool, w: &Window, cx: &App) -> Option<FocusHandle> {
        let all: Vec<_> = self
            .projects
            .github
            .fields()
            .map(|f| f.focus_handle(cx))
            .collect();
        let n = all.len();
        let at = all.iter().position(|f| f.is_focused(w));
        let next = match (at, back) {
            (Some(at), true) => (at + n - 1) % n,
            (Some(at), false) => (at + 1) % n,
            (None, _) => 0,
        };
        all.get(next).cloned()
    }
    /// The branch is there now, so the pull request it was for goes on.
    pub(in crate::projects) fn pushed(&mut self, pushed: Pushed, cx: &mut Cx) {
        if self.panel.is_empty() {
            self.soon(cx, move |app, w, cx| {
                if app.panel.is_empty() {
                    app.ask_pull_of(pushed.root, pushed.own, pushed.original, w, cx)
                }
            })
        }
    }
    pub(super) fn stop_github(&mut self, cx: &mut Cx) {
        if let Some(form) = &mut self.projects.github.form {
            form.leash = None;
        }
        cx.notify()
    }

    pub(super) fn submit_github(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.panel != PANEL || !self.can_submit(cx) {
            return;
        }
        let Some(form) = &self.projects.github.form else {
            return;
        };
        let text = |n| form.text(n, cx);
        // What may be another afterwards, for work that is done on this Mac.
        let mut on_disk = None;
        let work: Work = match &form.what {
            What::Issue(slug) => {
                let (slug, title, body) = (slug.clone(), text(0), text(1));
                Box::new(move |stop, _| {
                    let n = data::create_issue(&Hub::here()?, &slug, &title, &body, stop)?;
                    Ok(Outcome::Written(Kind::Issue, slug, n))
                })
            }
            What::Pull(d) => {
                let Some(Ok((branch, there))) = &d.facts else {
                    return;
                };
                let from = d.own.clone();
                let to = match &there.parent {
                    Some(parent) if d.original => parent.0.clone(),
                    _ => from.clone(),
                };
                let head = branch.there.clone().unwrap_or_else(|| branch.name.clone());
                let (base, draft) = (d.base.clone(), d.draft);
                let (title, body) = (text(0), text(1));
                Box::new(move |stop, _| {
                    let new = NewPull {
                        to: &to,
                        from: &from,
                        head: &head,
                        base: &base,
                        title: &title,
                        body: &body,
                        draft,
                    };
                    let n = data::create_pull(&Hub::here()?, &new, stop)?;
                    Ok(Outcome::Written(Kind::Pull, to, n))
                })
            }
            What::Comment(one, _) => {
                let (one, body) = (one.clone(), text(0));
                Box::new(move |stop, _| {
                    data::comment(&Hub::here()?, &one.0, one.2, &body, stop)?;
                    Ok(Outcome::Commented)
                })
            }
            What::Close(one, detail) => {
                let (one, open, done) = (one.clone(), !detail.item.state.is_open(), form.done);
                Box::new(move |stop, _| {
                    data::set_open(&Hub::here()?, &one.0, one.1, one.2, open, done, stop)?;
                    Ok(Outcome::Changed(if open {
                        Condition::Open
                    } else {
                        Condition::Closed
                    }))
                })
            }
            What::Merge(one, detail) => {
                let Some(pull) = &detail.pull else { return };
                let (one, method, commit) = (one.clone(), form.method, pull.commit.clone());
                Box::new(move |stop, _| {
                    data::merge(&Hub::here()?, &one.0, one.2, method, &commit, stop)?;
                    Ok(Outcome::Changed(Condition::Merged))
                })
            }
            What::CheckOut(one, detail, target) => {
                let Some(pull) = detail.pull.clone() else {
                    return;
                };
                let (one, target) = (one.clone(), target.clone());
                on_disk = Some(vec![target.root.clone()]);
                Box::new(move |stop, step| {
                    git::validate(&target.root, &target.id).map_err(|e| gh::judge_git(&e))?;
                    step.begin(tr("Get the branch from GitHub"));
                    let into = local::check_out(&target.root, &one.0, one.2, &pull, stop)?;
                    Ok(Outcome::CheckedOut(into))
                })
            }
            What::Publish(p) => {
                let new = p.new.map(|begin| (text(0), begin));
                let job = publish::Job {
                    root: p.root.clone(),
                    name: publish::repo_name(&text(0)),
                    new,
                    description: text(1),
                    owner: p.owner().filter(|_| p.publish).cloned(),
                    private: !p.public,
                };
                let made = p.made.clone();
                // The place of a new one is no project.
                let known = p.new.is_none().then(|| p.root.clone());
                on_disk = Some(known.into_iter().collect());
                Box::new(move |stop, step| {
                    publish::go(&job, &made, Hub::here, step, stop)?;
                    let made = made.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let folder = made.folder.unwrap_or(job.root);
                    Ok(Outcome::Made(made.slug, folder))
                })
            }
            What::Fork(p) if !p.publish => {
                let (root, of, dest) = (p.root.clone(), p.of.clone(), p.place.join(text(0)));
                on_disk = Some(vec![]);
                Box::new(move |stop, step| {
                    fork::copy(&root, &of, &dest, step, stop)?;
                    Ok(Outcome::Made(None, dest))
                })
            }
            What::Fork(p) => {
                let Some(owner) = p.owner().cloned() else {
                    return;
                };
                let have = match p.stand() {
                    fork::Stand::Have(fork) => Some(fork),
                    _ => None,
                };
                let job = fork::Job {
                    root: p.root.clone(),
                    of: p.of.clone(),
                    have,
                    owner,
                    name: text(0),
                    point: p.point,
                    place: p.place.clone(),
                    patience: Duration::from_secs(90),
                };
                let made = p.made.clone();
                on_disk = Some(vec![p.root.clone()]);
                Box::new(move |stop, step| {
                    let fork = fork::go(&job, &made, &Hub::here()?, step, stop)?;
                    let made = made.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let folder = made.folder.unwrap_or(job.root);
                    Ok(Outcome::Forked(fork, folder, job.point))
                })
            }
        };
        self.work_on_github(work, on_disk, cx);
        w.focus(&self.focus, cx)
    }
    fn work_on_github(&mut self, work: Work, on_disk: Option<Vec<PathBuf>>, cx: &mut Cx) {
        let all = &mut self.projects.github;
        let ticket = all.next_ticket();
        let Some(form) = &mut all.form else { return };
        let leash = Leash::default();
        let stop = leash.stop();
        form.leash = Some(leash);
        form.ticket = ticket;
        form.busy = true;
        form.trouble = None;
        form.steps.clear();
        if on_disk.is_some() {
            cx.global_mut::<Library>().busy = true
        }
        let (tx, steps) = async_channel::unbounded();
        let task = cx.background_executor().spawn(async move {
            let step = Progress(tx);
            let work = std::panic::AssertUnwindSafe(|| work(&stop, &step));
            std::panic::catch_unwind(work)
                .unwrap_or_else(|_| Err(Trouble::Said(tr("Unknown Git operation"))))
        });
        cx.spawn(async move |this, cx| {
            while let Ok(step) = steps.recv().await {
                this.update(cx, |app, cx| {
                    if let Some(form) = &mut app.projects.github.form {
                        form.steps.push(step)
                    }
                    cx.notify()
                })
                .ok();
            }
            let answer = task.await;
            if let Some(known) = on_disk {
                cx.update(|cx| {
                    let lib = cx.global_mut::<Library>();
                    lib.busy = false;
                    let new = match &answer {
                        Ok(Outcome::Made(_, folder) | Outcome::Forked(_, folder, _)) => {
                            Some(folder.clone())
                        }
                        _ => None,
                    };
                    for path in new.iter().chain(&known) {
                        let _ = lib.requests.send(Request::Visit(path.clone()));
                    }
                });
            }
            this.update(cx, |app, cx| {
                app.github_did(ticket, answer, cx);
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    fn github_did(&mut self, ticket: u64, answer: Answers, cx: &mut Cx) {
        let open = self.panel == PANEL;
        let all = &mut self.projects.github;
        let Some(form) = all.form.as_mut().filter(|f| f.ticket == ticket) else {
            return;
        };
        form.busy = false;
        form.leash = None;
        let outcome = match answer {
            Ok(outcome) => outcome,
            Err(e) => {
                let title = tr(form.what.title());
                let told = e.told();
                let slug = match &form.what {
                    What::Close(one, _) | What::Merge(one, _) | What::Comment(one, _) => {
                        Some(one.0.clone())
                    }
                    _ => None,
                };
                form.trouble = Some(e);
                if let What::Publish(p) = &mut form.what {
                    // The folder is there now: what is left is to publish it.
                    let made = p.made();
                    if let Some(folder) = made.folder {
                        let _ = cx
                            .global::<Library>()
                            .requests
                            .send(Request::Visit(folder.clone()));
                        if p.publish {
                            p.root = folder;
                            p.new = None;
                            p.stock = None;
                            self.look_up(cx)
                        }
                    }
                }
                // It may be another one by now.
                if let Some(slug) = slug {
                    self.projects.github.touched(&slug)
                }
                if !open {
                    self.leave_github_sheet(cx);
                    if self.panel.is_empty() {
                        self.fail(title, told)
                    } else {
                        self.announce(title, "exclamationmark.triangle", cx)
                    }
                } else {
                    // What was wrong can be typed again right away.
                    self.soon(cx, |app, w, cx| {
                        let field = app.projects.github.fields().next().map(|f| f.focus_handle(cx));
                        if let Some(field) = field.filter(|_| app.panel == PANEL) {
                            w.focus(&field, cx)
                        }
                    })
                }
                return;
            }
        };
        let Some(mut form) = all.form.take() else {
            return;
        };
        if let Some(key) = form.what.key() {
            all.drafts.remove(&key);
        }
        let one = match &form.what {
            What::Comment(one, _)
            | What::Close(one, _)
            | What::Merge(one, _)
            | What::CheckOut(one, _, _) => Some(one.clone()),
            _ => None,
        };
        if let Some(one) = &one {
            all.touched(&one.0)
        }
        let mut close = true;
        match outcome {
            Outcome::Written(kind, slug, number) => {
                all.touched(&slug);
                // Open the created item in the pane actually showing that repository
                // (or a fork whose parent is that repository), never in an unrelated pane.
                let mut target = None;
                for pane in [self.active, 1 - self.active] {
                    if pane < self.panes.len()
                        && let Some((_, own)) = self.github_tab(pane)
                    {
                        if own.is(&slug) {
                            target = Some((pane, false));
                            break;
                        }
                        let is_parent = self
                            .projects
                            .github
                            .lists
                            .iter()
                            .filter(|(key, _)| key.0.is(&own))
                            .any(|(_, slot)| {
                                slot.value
                                    .as_ref()
                                    .and_then(|v| v.parent.as_ref())
                                    .is_some_and(|p| p.is(&slug))
                            });
                        if is_parent {
                            target = Some((pane, true));
                            break;
                        }
                    }
                }
                if let Some((pane, is_original)) = target {
                    let here = &mut self.projects.github.here[pane];
                    here.original = is_original;
                    match kind {
                        Kind::Pull => here.pulls = Filter::Open,
                        Kind::Issue => here.issues = Filter::Open,
                    }
                    let one = (slug, kind, number);
                    self.open_one(pane, (number > 0).then_some(one), cx);
                }
                let said = match kind {
                    Kind::Pull => "Pull request #%d created",
                    Kind::Issue => "Issue #%d created",
                };
                self.announce(trf(said, &[&number]), "checkmark", cx)
            }
            Outcome::Commented => self.announce(tr("Comment added"), "checkmark", cx),
            Outcome::Changed(state) => {
                let said = match state {
                    Condition::Open => "Reopened",
                    Condition::Merged => "Merged on GitHub",
                    _ => "Closed on GitHub",
                };
                self.announce(tr(said), "checkmark", cx)
            }
            Outcome::CheckedOut(branch) => {
                self.announce(trf("“%@” is checked out", &[&branch]), "checkmark", cx)
            }
            Outcome::Made(None, folder) => {
                self.announce(tr("Project created"), "checkmark", cx);
                self.new_tab(folder, cx)
            }
            Outcome::Made(Some(slug), folder) => {
                let said = trf("%@ is on GitHub.", &[&slug]);
                close = !open;
                form.over = Some(Over {
                    said: said.clone(),
                    web: Some(slug.web()),
                    folder: Some(folder),
                });
                if !open {
                    self.announce(said, "checkmark", cx)
                }
            }
            Outcome::Forked(slug, folder, pointed) => {
                let said = if pointed {
                    trf("This checkout now belongs to your fork %@.", &[&slug])
                } else {
                    trf("Your fork %1$@ is in %2$@.", &[&slug, &paths::short(&folder)])
                };
                close = !open;
                form.over = Some(Over {
                    said: said.clone(),
                    web: Some(slug.web()),
                    folder: (!pointed).then_some(folder),
                });
                if !open {
                    self.announce(said, "checkmark", cx)
                }
            }
        }
        if !close {
            self.projects.github.form = Some(form)
        } else if open {
            self.panel = ""
        }
    }
    /// Whether everything is there for the button to do what it says.
    fn can_submit(&self, cx: &App) -> bool {
        let Some(form) = &self.projects.github.form else {
            return false;
        };
        if form.busy || form.over.is_some() {
            return false;
        }
        let text = |n| form.text(n, cx);
        match &form.what {
            What::Issue(_) => !text(0).is_empty(),
            What::Pull(d) => !text(0).is_empty() && !d.base.is_empty() && obstacle(d).is_none(),
            What::Comment(..) => !text(0).is_empty(),
            What::Close(..) => true,
            What::Merge(_, d) => d
                .pull
                .as_ref()
                .is_some_and(|p| p.fits != Fits::Conflicts && !p.methods.is_empty()),
            What::CheckOut(..) => !is_busy(cx),
            What::Publish(p) => {
                let named = match p.new {
                    Some(_) => publish::is_folder_name(&text(0)),
                    None => true,
                };
                let there = !p.publish
                    || p.owner().is_some_and(|o| o.can_create)
                        && gh::is_name(&publish::repo_name(&text(0)));
                let counted = p.new.is_some() || p.stock.is_some();
                named && there && counted && !is_busy(cx)
            }
            What::Fork(p) => {
                let named = match p.stand() {
                    _ if !p.publish => publish::is_folder_name(&text(0)),
                    fork::Stand::Ready => gh::is_name(&text(0)),
                    fork::Stand::Have(_) => true,
                    _ => false,
                };
                named && !is_busy(cx)
            }
        }
    }

    pub fn github_sheet(&self, w: &Window, cx: &mut Cx) -> AnyElement {
        let Some(form) = &self.projects.github.form else {
            return gpui::Empty.into_any_element();
        };
        let t = look();
        let width = f32::from(w.viewport_size().width);
        let head = row()
            .gap(px(9.))
            .flex_shrink_0()
            .child(symbol(form.what.icon(), 16., t.accent_text))
            .child(dialog::heading(tr(form.what.title())))
            .child(div().flex_1())
            .when(form.busy, |d| d.child(note(tr("Working…"))));
        let sheet = dialog::sheet((width - 44.).min(560.))
            .text_size(px(13.))
            .child(head);
        if let Some(over) = &form.over {
            return self.github_over(sheet, over, cx).into_any_element();
        }
        let body = match &form.what {
            What::Issue(slug) => self.github_fields(form, w, cx).child(note(trf(
                "It is created in %@, where everyone who can see the repository can read it.",
                &[slug],
            ))),
            What::Pull(d) => self.pull_body(form, d, w, cx),
            What::Comment(one, detail) => col()
                .gap(px(8.))
                .child(about(one, detail))
                .child(self.github_fields(form, w, cx)),
            What::Close(one, detail) => self.close_body(form, one, detail, cx),
            What::Merge(one, detail) => self.merge_body(form, one, detail, cx),
            What::CheckOut(one, detail, target) => self.check_out_body(one, detail, target),
            What::Publish(p) => self.publish_body(form, p, w, cx),
            What::Fork(p) => self.fork_body(form, p, w, cx),
        };
        let trouble = form.trouble.as_ref().filter(|_| !form.busy).map(|e| {
            let detail = e.detail();
            let check = (*e == Trouble::Unsure).then(|| form.web()).flatten();
            row()
                .items_start()
                .gap(px(8.))
                .p(px(9.))
                .rounded(theme::round(7.))
                .bg(t.button)
                .text_size(px(12.))
                .child(symbol("exclamationmark.triangle", 13., t.danger).mt(px(1.)))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(div().font_weight(FontWeight::MEDIUM).child(e.title()))
                        .when(!detail.is_empty(), |d| {
                            d.child(div().text_color(t.soft).child(detail))
                        })
                        .children(check.map(|web| {
                            let open = move |_: &mut Browser, _: &mut Window, cx: &mut Cx| {
                                browse(&web, cx)
                            };
                            row().pt(px(2.)).child(press(
                                "github-unsure-web",
                                tr("Open in Browser"),
                                Press::Plain,
                                open,
                                cx,
                            ))
                        })),
                )
        });
        let body = col()
            .id("github-body")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&form.scroll)
            .gap(px(10.))
            .child(body)
            .children((!form.steps.is_empty()).then(|| steps(form)))
            .children(trouble);
        let label = go_label(form);
        let go = if self.can_submit(cx) {
            let careful = matches!(&form.what, What::Close(_, d) if d.item.state.is_open());
            if careful {
                dialog::risky(button(label, "GitHub Go", cx))
            } else {
                main_button(label, "GitHub Go", cx)
            }
        } else {
            disabled_button(label, "GitHub Go")
        };
        // What Git does can be stopped, a few words to GitHub are there at once.
        let stops = form.busy && !form.steps.is_empty();
        let foot = row()
            .flex_shrink_0()
            .justify_end()
            .gap(px(8.))
            .when(form.wants() && !form.busy, |d| {
                d.child(note(tr("Asking GitHub…"))).child(div().flex_1())
            })
            .child(if stops {
                if form.leash.is_some() {
                    button(tr("Stop"), "GitHub Stop", cx)
                } else {
                    disabled_button(tr("Stop"), "GitHub Stop")
                }
            } else if form.busy || !form.steps.is_empty() {
                // What was done stays.
                button(tr("Close"), "Dismiss", cx)
            } else {
                button(tr("Cancel"), "Dismiss", cx)
            })
            .child(go);
        sheet.child(body).child(foot).into_any_element()
    }
    fn github_over(&self, sheet: Div, over: &Over, cx: &mut Cx) -> Div {
        let t = look();
        let mut foot = row().flex_wrap().justify_end().gap(px(8.));
        if let Some(web) = over.web.clone() {
            let open = move |_: &mut Browser, _: &mut Window, cx: &mut Cx| browse(&web, cx);
            let label = tr("Open in Browser");
            foot = foot.child(press("github-over-web", label, Press::Plain, open, cx))
        }
        if let Some(folder) = over.folder.clone() {
            let open = move |app: &mut Browser, w: &mut Window, cx: &mut Cx| {
                app.dismiss(w, cx);
                if app.pane().path() != folder {
                    app.new_tab(folder.clone(), cx)
                }
            };
            let label = tr("Show Project");
            foot = foot.child(press("github-over-folder", label, Press::Plain, open, cx))
        }
        sheet
            .child(
                row()
                    .gap(px(9.))
                    .child(symbol("checkmark.circle.fill", 18., t.added))
                    .child(div().flex_1().min_w_0().child(over.said.clone())),
            )
            .child(foot.child(main_button(tr("Done"), "Dismiss", cx)))
    }
    /// The fields of a sheet with their names above them.
    fn github_fields(&self, form: &Form, w: &Window, cx: &mut Cx) -> Div {
        let mut all = col().gap(px(8.));
        for (field, (label, _)) in form.fields.iter().zip(form.what.fields()) {
            all = all.child(labeled(label, field, w, cx))
        }
        all
    }

    fn pull_body(&self, form: &Form, d: &Draft, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let mut all = col().gap(px(10.));
        let (branch, there) = match &d.facts {
            None => return all.child(note(tr("Looking at the branch and at GitHub…"))),
            Some(Err(e)) => return all.child(self.github_trouble(e, None, cx)),
            Some(Ok(facts)) => facts,
        };
        let mut into = row()
            .flex_wrap()
            .gap(px(6.))
            .text_size(px(12.))
            .child(note(tr("From")))
            .child(plate(&branch.name))
            .child(note(tr("into")));
        // A fork can send it to itself or to where it comes from.
        if let Some(parent) = &there.parent {
            let to = if d.original { &parent.0 } else { &d.own };
            let (own, original) = (d.own.clone(), parent.clone());
            let main = there.main.clone();
            let menu = move |_: &mut Browser, w: &mut Window, cx: &mut Cx| {
                let mut m = Choices::default();
                for (slug, main, on) in [
                    (&original.0, original.1.clone(), true),
                    (&own, main.clone(), false),
                ] {
                    m.add(slug.to_string(), move |app, _, cx| {
                        app.change_form(cx, |form| {
                            if let What::Pull(d) = &mut form.what {
                                d.original = on;
                                d.base = main
                            }
                        })
                    });
                }
                m.open(w, cx)
            };
            into = into.child(picker("github-to", tr("Repository"), to.to_string(), menu, cx))
        }
        let branches = match &there.parent {
            Some(parent) if d.original => parent.2.clone(),
            _ => there.branches.clone(),
        };
        let menu = move |_: &mut Browser, w: &mut Window, cx: &mut Cx| {
            let mut m = Choices::default();
            for name in &branches {
                let base = name.clone();
                m.add(name.clone(), move |app, _, cx| {
                    app.change_form(cx, |form| {
                        if let What::Pull(d) = &mut form.what {
                            d.base = base
                        }
                    })
                });
            }
            m.open(w, cx)
        };
        into = into.child(picker("github-base", tr("Base branch"), d.base.clone(), menu, cx));
        all = all.child(into);
        let push = |cx: &mut Cx| {
            let (root, own, original) = (d.root.clone(), d.own.clone(), d.original);
            let go = move |app: &mut Browser, w: &mut Window, cx: &mut Cx| {
                app.keep_draft(cx);
                app.projects.github.form = None;
                app.target_tree(&root);
                app.tree_action("Push", w, cx);
                app.projects.github.pushes = Some(Pushed {
                    root: root.clone(),
                    own: own.clone(),
                    original,
                })
            };
            press("github-push", tr("Push…"), Press::Plain, go, cx)
        };
        if let Some(why) = obstacle(d) {
            let pushes = matches!(why, Obstacle::NotThere);
            let open = match &why {
                Obstacle::Open(slug, number) => Some((slug.clone(), Kind::Pull, *number)),
                _ => None,
            };
            let i = self.active;
            return all
                .child(warned(why.told(branch, d), t.warning))
                .children(pushes.then(|| row().child(push(cx))))
                .children(open.map(|one| {
                    let show = move |app: &mut Browser, w: &mut Window, cx: &mut Cx| {
                        app.dismiss(w, cx);
                        app.projects.github.here[i].original = !one.0.is(&app.own_slug(i, &one.0));
                        app.open_one(i, Some(one.clone()), cx)
                    };
                    row().child(press("github-show", tr("Show It"), Press::Plain, show, cx))
                }));
        }
        let behind = match d.missing {
            Some(0) => None,
            Some(n) => Some(ui::counted(
                n,
                "1 commit is only on this Mac. It is not in the pull request until you push it.",
                "%d commits are only on this Mac. They are not in the pull request until you push them.",
            )),
            None => Some(tr(
                "GitHub has commits on this branch that this Mac does not. They will be in the pull request too.",
            )),
        };
        let can_push = d.missing.is_some_and(|n| n > 0);
        all.children(behind.map(|said| {
            row()
                .gap(px(8.))
                .child(warned(said, t.warning).flex_1().min_w_0())
                .children(can_push.then(|| push(cx)))
        }))
        .child(self.github_fields(form, w, cx))
        .child(toggle(
            "Draft, not ready for review",
            d.draft,
            |app, cx| {
                app.change_form(cx, |form| {
                    if let What::Pull(d) = &mut form.what {
                        d.draft ^= true
                    }
                })
            },
            cx,
        ))
    }
    /// The repository of the checkout in a pane, or `other` if there is none.
    fn own_slug<'a>(&self, i: usize, other: &'a Slug) -> std::borrow::Cow<'a, Slug> {
        match self.github_tab(i) {
            Some((_, own)) => std::borrow::Cow::Owned(own),
            None => std::borrow::Cow::Borrowed(other),
        }
    }
    fn change_form(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Form)) {
        if let Some(form) = self.projects.github.form.as_mut().filter(|f| !f.busy) {
            change(form)
        }
        cx.notify()
    }

    /// GitHub is only asked once it has something to do with it.
    fn switch_publish(&mut self, cx: &mut Cx) {
        let mut wants = false;
        self.change_form(cx, |form| {
            match &mut form.what {
                What::Publish(p) => p.publish ^= true,
                What::Fork(p) => p.publish ^= true,
                _ => return,
            }
            wants = form.wants()
        });
        if wants {
            self.look_up(cx)
        }
    }

    fn close_body(&self, form: &Form, one: &One, detail: &Arc<Detail>, cx: &mut Cx) -> Div {
        let open = detail.item.state.is_open();
        let all = col().gap(px(10.)).child(about(one, detail));
        if one.1 == Kind::Issue && open {
            let reasons = [
                (true, "Completed", "It is done or solved."),
                (false, "Not planned", "Nobody will work on it."),
            ];
            return all.child(col().gap(px(4.)).children(reasons.map(|(done, label, says)| {
                let set = move |app: &mut Browser, cx: &mut Cx| {
                    app.change_form(cx, |form| form.done = done)
                };
                radio(label, tr(label), tr(says), form.done == done, set, cx)
            })));
        }
        all.child(note(tr(match (one.1, open) {
            (Kind::Pull, true) => {
                "It is closed without merging. Its branch stays, and it can be reopened."
            }
            _ => "It goes back to the list of open ones.",
        })))
    }
    fn merge_body(&self, form: &Form, one: &One, detail: &Arc<Detail>, cx: &mut Cx) -> Div {
        let t = look();
        let mut all = col().gap(px(10.)).child(about(one, detail));
        let Some(pull) = &detail.pull else { return all };
        let commits = ui::counted(pull.commits as usize, "1 commit", "%d commits");
        all = all.child(
            row()
                .flex_wrap()
                .gap(px(6.))
                .text_size(px(12.))
                .child(note(trf("%@ from", &[&commits])))
                .child(plate(&pull.head))
                .child(note(tr("into")))
                .child(plate(&pull.base)),
        );
        let ways = pull.methods.iter().map(|&method| {
            let (label, says) = match method {
                Method::Merge => (
                    "Create a merge commit",
                    "All commits stay as they are, and one more joins them to the base branch.",
                ),
                Method::Squash => (
                    "Squash and merge",
                    "All changes go into the base branch as a single commit.",
                ),
                Method::Rebase => (
                    "Rebase and merge",
                    "The commits are added one by one to the base branch, without a merge commit.",
                ),
            };
            let set = move |app: &mut Browser, cx: &mut Cx| {
                app.change_form(cx, |form| form.method = method)
            };
            radio(label, tr(label), tr(says), form.method == method, set, cx)
        });
        all = all.child(col().gap(px(4.)).children(ways.collect::<Vec<_>>()));
        if pull.methods.is_empty() {
            all = all.child(warned(
                tr("This repository does not allow merging from here."),
                t.danger,
            ))
        }
        if pull.fits != Fits::Yes {
            let (_, color, said) = fit(pull.fits);
            all = all.child(warned(tr(said), color))
        }
        let checks = match detail.item.checks {
            Checks::Failed => Some("Some checks failed."),
            Checks::Waiting => Some("Some checks are still running."),
            _ => None,
        };
        if let Some(said) = checks {
            all = all.child(warned(tr(said), t.warning))
        }
        if detail.item.state == Condition::Draft {
            all = all.child(warned(
                tr("It is a draft. GitHub may ask to mark it as ready first."),
                t.warning,
            ))
        }
        all.child(note(trf(
            "This changes “%1$@” in %2$@ for everyone. The branch is not deleted.",
            &[&pull.base, &one.0],
        )))
    }
    fn check_out_body(&self, one: &One, detail: &Arc<Detail>, target: &CheckOutTarget) -> Div {
        let all = col().gap(px(10.)).child(about(one, detail));
        let Some(pull) = &detail.pull else {
            return all;
        };
        let tree = self.projects.index.at(&target.root).map(|(_, t)| t);
        let branch = tree.map_or(target.branch.as_str(), |t| t.branch.as_str());
        let all = all.child(note(trf(
            "Found gets “%1$@” from GitHub and switches %2$@ from “%3$@” to it.",
            &[&pull.head, &paths::short(&target.root), &branch],
        )));
        let all = if pull.crosses {
            all.child(note(trf(
                "It comes from another repository, so here the branch is called “%@”.",
                &[&format!("pr/{}", one.2)],
            )))
        } else {
            all
        };
        let changes_len = tree.map_or(0, |t| t.changes.len());
        if changes_len == 0 {
            return all;
        }
        let changes = ui::counted(
            changes_len,
            "1 uncommitted change",
            "%d uncommitted changes",
        );
        all.child(warned(
            trf(
                "There are %@ here. They come along, or Git refuses to switch if they are in the way. Nothing is lost.",
                &[&changes],
            ),
            look().warning,
        ))
    }

    /// The accounts something can go to, each with what kind it is.
    fn owner_menu(
        owners: Vec<data::Owner>,
    ) -> impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static {
        move |_, w, cx| {
            let mut m = Choices::default();
            for (n, owner) in owners.iter().enumerate() {
                m.line(
                    owner.login.clone(),
                    owner.can_create,
                    None,
                    None,
                    move |app, _, cx| {
                        app.change_form(cx, |form| match &mut form.what {
                            What::Publish(p) => p.owner = n,
                            What::Fork(p) => p.owner = n,
                            _ => {}
                        })
                    },
                );
            }
            m.open(w, cx)
        }
    }
    fn place_picker(&self, place: &Path, cx: &mut Cx) -> Div {
        let choose = |app: &mut Browser, w: &mut Window, cx: &mut Cx| {
            app.choose_folders(false, w, cx, |app, folders, cx| {
                let Some(folder) = folders.into_iter().next() else {
                    return;
                };
                app.change_form(cx, |form| match &mut form.what {
                    What::Publish(p) if p.new.is_some() => p.root = folder,
                    What::Fork(p) => p.place = folder,
                    _ => {}
                })
            })
        };
        row()
            .gap(px(7.))
            .child(note(tr("Place")))
            .child(symbol("folder", 12., look().accent_text))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .child(paths::short(place)),
            )
            .child(press("github-place", tr("Choose…"), Press::Plain, choose, cx))
    }
    fn publish_body(&self, form: &Form, p: &publish::Plan, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let mut all = col().gap(px(10.));
        let typed = form.text(0, cx);
        let repo = publish::repo_name(&typed);
        let made = p.made();
        if made.slug.is_none() {
            all = all.child(labeled(form.what.fields()[0].0, &form.fields[0], w, cx))
        }
        if let Some(begin) = p.new {
            all = all.child(self.place_picker(&p.root, cx));
            let kinds = move |_: &mut Browser, w: &mut Window, cx: &mut Cx| {
                let mut m = Choices::default();
                let set = |n: Option<usize>| {
                    move |app: &mut Browser, _: &mut Window, cx: &mut Cx| {
                        app.change_form(cx, |form| {
                            if let What::Publish(p) = &mut form.what
                                && let Some(begin) = &mut p.new
                            {
                                begin.ignore = n
                            }
                        })
                    }
                };
                m.add(tr("No .gitignore"), set(None)).rule();
                for (n, (name, _)) in IGNORES.iter().enumerate() {
                    m.add(tr(name), set(Some(n)));
                }
                m.open(w, cx)
            };
            let licenses = move |_: &mut Browser, w: &mut Window, cx: &mut Cx| {
                let mut m = Choices::default();
                for license in License::ALL {
                    m.add(tr(license.name()), move |app, _, cx| {
                        app.change_form(cx, |form| {
                            if let What::Publish(p) = &mut form.what
                                && let Some(begin) = &mut p.new
                            {
                                begin.license = license
                            }
                        })
                    });
                }
                m.open(w, cx)
            };
            let ignore = begin.ignore.and_then(|n| IGNORES.get(n));
            let ignore = tr(ignore.map_or("No .gitignore", |(name, _)| name));
            all = all.child(
                row()
                    .flex_wrap()
                    .gap_x(px(16.))
                    .gap_y(px(6.))
                    .child(toggle(
                        "README",
                        begin.readme,
                        |app, cx| {
                            app.change_form(cx, |form| {
                                if let What::Publish(p) = &mut form.what
                                    && let Some(begin) = &mut p.new
                                {
                                    begin.readme ^= true
                                }
                            })
                        },
                        cx,
                    ))
                    .child(row().gap(px(6.)).child(note(".gitignore".into())).child(picker(
                        "github-ignore",
                        ".gitignore".into(),
                        ignore,
                        kinds,
                        cx,
                    )))
                    .child(row().gap(px(6.)).child(note(tr("License"))).child(picker(
                        "github-license",
                        tr("License"),
                        tr(begin.license.name()),
                        licenses,
                        cx,
                    ))),
            );
            all = all.child(publish_switch(p.publish, cx));
        }
        if p.publish {
            match &p.me {
                None => return all.child(note(tr("Asking GitHub…"))),
                Some(Err(e)) => return all.child(self.github_trouble(e, None, cx).pb(px(8.))),
                Some(Ok(_)) if made.slug.is_some() => {}
                Some(Ok(facts)) => {
                    let owners = facts.owners.clone();
                    let login = p.owner().map_or_default(|o| o.login.clone());
                    let menu = Self::owner_menu(owners);
                    all = all
                        .child(
                            row()
                                .gap(px(7.))
                                .child(note(tr("Account")))
                                .child(picker("github-owner", tr("Account"), login, menu, cx)),
                        )
                        .child(labeled("Description", &form.fields[1], w, cx))
                        .child(col().gap(px(4.)).children(
                            [
                                (
                                    false,
                                    "Private repository",
                                    "Only you and those you invite can see it.",
                                ),
                                (true, "Public repository", "Everyone can see it."),
                            ]
                            .map(|(public, label, says)| {
                                let set = move |app: &mut Browser, cx: &mut Cx| {
                                    app.change_form(cx, |form| {
                                        if let What::Publish(p) = &mut form.what {
                                            p.public = public
                                        }
                                    })
                                };
                                radio(label, tr(label), tr(says), p.public == public, set, cx)
                            }),
                        ));
                }
            }
        }
        if typed.is_empty() && made.slug.is_none() {
            return all;
        }
        if p.new.is_none() && p.stock.is_none() {
            return all.child(note(tr("Counting what there is to upload…")));
        }
        if p.new.is_some() && !publish::is_folder_name(&typed) {
            return all.child(warned(tr("Choose another name for the folder."), t.warning));
        }
        all.child(what_happens(publish::tell(p, &typed, &repo)))
    }
    fn fork_body(&self, form: &Form, p: &fork::Plan, w: &Window, cx: &mut Cx) -> Div {
        use fork::Stand;
        let t = look();
        let mut all = col().gap(px(10.)).child(
            row()
                .flex_wrap()
                .gap(px(6.))
                .child(note(tr("Original")))
                .child(plate(&p.of.to_string())),
        );
        // One that is on GitHub already is not taken back.
        if p.made().slug.is_none() {
            all = all.child(publish_switch(p.publish, cx))
        }
        if !p.publish {
            let typed = form.text(0, cx);
            all = all
                .child(self.github_fields(form, w, cx))
                .child(self.place_picker(&p.place, cx));
            return if typed.is_empty() {
                all
            } else if publish::is_folder_name(&typed) {
                all.child(what_happens(fork::tell(p, None, &typed)))
            } else {
                all.child(warned(tr("Choose another name for the folder."), t.warning))
            };
        }
        let stand = p.stand();
        match &stand {
            Stand::Asking => return all.child(note(tr("Asking GitHub…"))),
            Stand::Trouble(e) => return all.child(self.github_trouble(e, None, cx)),
            Stand::Own => {
                return all.child(warned(
                    tr("This repository is already in your account. GitHub only lets you fork your own repositories into an organization, and you are in none."),
                    t.warning,
                ));
            }
            _ => {}
        }
        let owners: Vec<_> = p.owners().into_iter().cloned().collect();
        let login = p.owner().map_or_default(|o| o.login.clone());
        all = all.child(
            row()
                .gap(px(7.))
                .child(note(tr("Account")))
                .child(picker("github-owner", tr("Account"), login.clone(), Self::owner_menu(owners), cx)),
        );
        let mine = match &stand {
            Stand::Forbidden => {
                return all.child(warned(
                    tr("Whoever owns this repository does not allow forks of it."),
                    t.warning,
                ));
            }
            Stand::Have(fork) => {
                all = all.child(warned(
                    trf("There is already a fork: %@. Found uses that one.", &[fork]),
                    t.soft,
                ));
                Some(fork.clone())
            }
            _ => {
                all = all.child(self.github_fields(form, w, cx));
                Slug::new(&login, &form.text(0, cx))
            }
        };
        let Some(mine) = mine else {
            return all.child(warned(
                tr("Use letters, numbers, hyphens and dots for the name."),
                t.warning,
            ));
        };
        let choice = |point: bool, label: &'static str, says: String, cx: &mut Cx| {
            let set = move |app: &mut Browser, cx: &mut Cx| {
                app.change_form(cx, |form| {
                    if let What::Fork(p) = &mut form.what {
                        p.point = point
                    }
                })
            };
            radio(label, tr(label), says, p.point == point, set, cx)
        };
        all = all.child(
            col()
                .gap(px(4.))
                .child(choice(
                    false,
                    "Clone the fork as a separate project",
                    tr("This checkout stays exactly as it is."),
                    cx,
                ))
                .child(choice(
                    true,
                    "Use the fork in this checkout",
                    tr("Your files, branches and commits stay. Only its remotes change."),
                    cx,
                )),
        );
        if !p.point {
            return all
                .child(self.place_picker(&p.place, cx))
                .child(what_happens(fork::tell(p, Some(&mine), &mine.name)));
        }
        let origin = p.remotes.iter().find(|r| r.name == "origin");
        let ssh = origin
            .and_then(|r| r.urls.first())
            .is_some_and(|url| !url.starts_with("http"));
        let edits = fork::edits(&p.remotes, &p.of, &mine, ssh);
        let table = |title: String, lines: Vec<(String, String)>| {
            col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(t.soft)
                        .child(title),
                )
                .children(lines.into_iter().map(|(name, url)| {
                    row()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .child(
                            div()
                                .w(px(78.))
                                .flex_shrink_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(name),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis_middle()
                                .child(url),
                        )
                }))
        };
        let now = p.remotes.iter().map(|r| (r.name.clone(), r.shown())).collect();
        all.child(
            col()
                .gap(px(9.))
                .p(px(10.))
                .rounded(theme::round(8.))
                .bg(t.button)
                .child(table(tr("Remotes now"), now))
                .child(table(tr("Remotes afterwards"), fork::after(&p.remotes, &edits))),
        )
        .child(note(tr(
            "Push then sends to your fork. Pull still gets what is new in the original, for the branches that follow it.",
        )))
    }
}

/// Why a branch can’t become a pull request yet.
#[derive(Clone, Debug, PartialEq)]
pub enum Obstacle {
    NotThere,
    /// It would go into itself.
    Same,
    Open(Slug, u64),
    Archived,
}
impl Obstacle {
    fn told(&self, branch: &Branch, d: &Draft) -> String {
        match self {
            Self::NotThere => trf(
                "“%1$@” is not on GitHub yet. Push it to %2$@ first, then write the pull request. Nothing is pushed until you say so.",
                &[&branch.name, &d.own],
            ),
            Self::Same => trf(
                "“%@” is the branch it would go into. Switch to a branch with your changes, or choose another base branch.",
                &[&branch.name],
            ),
            Self::Open(slug, number) => trf(
                "There is already an open pull request from this branch: %1$@ #%2$@.",
                &[slug, number],
            ),
            Self::Archived => tr("This repository is archived, so nothing in it can change."),
        }
    }
}
fn obstacle(d: &Draft) -> Option<Obstacle> {
    let Some(Ok((branch, there))) = &d.facts else {
        return Some(Obstacle::NotThere);
    };
    blocks(branch, there, &d.own, d.original, &d.base)
}
pub fn blocks(
    branch: &Branch,
    there: &Standing,
    own: &Slug,
    original: bool,
    base: &str,
) -> Option<Obstacle> {
    let head = branch.there.as_ref().unwrap_or(&branch.name);
    let to = match &there.parent {
        Some(parent) if original => &parent.0,
        _ => own,
    };
    if there.archived && !original {
        Some(Obstacle::Archived)
    } else if !original && head == base {
        Some(Obstacle::Same)
    } else if there.commit.is_none() {
        Some(Obstacle::NotThere)
    } else {
        there
            .open
            .iter()
            .find(|(slug, _)| slug.is(to))
            .map(|(slug, number)| Obstacle::Open(slug.clone(), *number))
    }
}

fn go_label(form: &Form) -> String {
    tr(match &form.what {
        What::Issue(_) => "Create Issue",
        What::Pull(d) if d.draft => "Create Draft",
        What::Pull(_) => "Create Pull Request",
        What::Comment(..) => "Add Comment",
        What::Close(one, d) => match (d.item.state.is_open(), one.1) {
            (true, Kind::Pull) => "Close Pull Request",
            (true, Kind::Issue) => "Close Issue",
            _ => "Reopen",
        },
        What::Merge(..) => match form.method {
            Method::Merge => "Merge Pull Request",
            Method::Squash => "Squash and Merge",
            Method::Rebase => "Rebase and Merge",
        },
        What::CheckOut(..) => "Check Out",
        What::Publish(_) if form.trouble.is_some() => "Try Again",
        // What becomes of it is written above.
        What::Publish(p) if p.new.is_some() => "Create",
        What::Publish(p) if p.public => "Publish Publicly",
        What::Publish(_) => "Publish",
        What::Fork(_) if form.trouble.is_some() => "Try Again",
        What::Fork(_) => "Create",
    })
}
/// Which one it is about.
fn about(one: &One, detail: &Detail) -> Div {
    let t = look();
    let (icon, color, _) = views::sign(one.1, detail.item.state);
    row()
        .items_start()
        .gap(px(8.))
        .child(symbol(icon, 13., color).w(px(15.)).h(px(21.)))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .line_clamp(2)
                        .child(detail.item.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(t.soft)
                        .child(format!("{} #{}", one.0, one.2)),
                ),
        )
}
/// The name of a branch or a repository, apart from the words around it.
fn plate(text: &str) -> Div {
    let t = look();
    div()
        .max_w(px(260.))
        .truncate()
        .px(px(6.))
        .rounded(theme::round(4.))
        .bg(t.button)
        .font_family(theme::MONO)
        .text_size(px(11.5))
        .line_height(px(18.))
        .child(text.to_owned())
}
fn warned(text: String, color: Rgba) -> Div {
    let t = look();
    let icon = if color == t.soft {
        "info.circle"
    } else {
        "exclamationmark.triangle"
    };
    row()
        .items_start()
        .gap(px(7.))
        .text_size(px(12.))
        .line_height(px(17.))
        .child(symbol(icon, 12., color).h(px(17.)))
        .child(div().flex_1().min_w_0().child(text))
}
fn labeled(label: &str, field: &Entity<input::TextInput>, w: &Window, cx: &App) -> Div {
    let t = look();
    let on = field.focus_handle(cx).is_focused(w);
    col().gap(px(4.)).child(note(tr(label))).child(
        view::field(field)
            .py(px(2.))
            .border_color(if on { t.accent } else { t.line }),
    )
}
/// Whether what is made here goes to GitHub as well.
fn publish_switch(on: bool, cx: &mut Cx) -> Stateful<Div> {
    row()
        .id("github-publish")
        .role(Role::Switch)
        .aria_label(tr("Publish to GitHub"))
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .h(px(26.))
        .gap(px(12.))
        .cursor_pointer()
        .child(div().flex_1().min_w_0().child(tr("Publish to GitHub")))
        .child(settings::Switch(on))
        .on_click(cx.listener(|app, _, _, cx| {
            cx.stop_propagation();
            app.switch_publish(cx)
        }))
}
/// What the button will do, line by line.
fn what_happens(lines: Vec<publish::Told>) -> Stateful<Div> {
    let t = look();
    let lines = lines.into_iter().map(|line| {
        row()
            .items_start()
            .gap(px(7.))
            .child(
                symbol(
                    if line.warns { "exclamationmark.triangle" } else { "arrow.right" },
                    if line.warns { 11. } else { 9. },
                    if line.warns { t.warning } else { t.soft },
                )
                .w(px(14.))
                .h(px(17.)),
            )
            .child(div().flex_1().min_w_0().child(line.text))
    });
    col()
        .id("github-told")
        .role(Role::Group)
        .aria_label(tr("What will happen"))
        .gap(px(5.))
        .p(px(10.))
        .rounded(theme::round(8.))
        .bg(t.button)
        .text_size(px(12.))
        .line_height(px(17.))
        .children(lines)
}
/// What was chosen, and that there is more.
fn picker(
    id: &'static str,
    label: String,
    value: String,
    menu: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    let t = look();
    let hover = t.pressed;
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(format!("{label}: {value}"))
        .h(px(22.))
        .max_w(px(260.))
        .px(px(8.))
        .gap(px(5.))
        .rounded(theme::round(6.))
        .bg(t.button)
        .hover(move |s| s.bg(hover))
        .cursor_pointer()
        .text_size(px(12.))
        .child(div().min_w_0().truncate().child(value))
        .child(symbol("chevron.up.chevron.down", 8., t.soft))
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            menu(app, w, cx)
        }))
}
fn radio(
    id: &'static str,
    label: String,
    says: String,
    on: bool,
    set: impl Fn(&mut Browser, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    let t = look();
    let hover = t.hover;
    row()
        .id(id)
        .role(Role::RadioButton)
        .aria_label(format!("{label}. {says}"))
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .items_start()
        .gap(px(8.))
        .px(px(6.))
        .py(px(4.))
        .rounded(theme::round(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(
            symbol(
                if on { "largecircle.fill.circle" } else { "circle" },
                14.,
                if on { t.accent } else { t.soft },
            )
            .h(px(21.)),
        )
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(label)
                .child(div().text_size(px(11.5)).text_color(t.soft).child(says)),
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            cx.stop_propagation();
            set(app, cx)
        }))
}
/// What was done so far, and what it is at or stopped at.
fn steps(form: &Form) -> Div {
    let t = look();
    let last = form.steps.len() - 1;
    let lines = form.steps.iter().enumerate().map(|(n, step)| {
        let (icon, color, state) = match (n == last, form.busy, &form.trouble) {
            (true, true, _) => ("arrow.triangle.2.circlepath", t.soft, "Working…"),
            (true, false, Some(_)) => ("xmark.circle.fill", t.danger, "Not done"),
            _ => ("checkmark.circle.fill", t.added, "Done"),
        };
        row()
            .id(("github-step", n))
            .role(Role::ListItem)
            .aria_label(format!("{step}: {}", tr(state)))
            .items_start()
            .gap(px(7.))
            .child(symbol(icon, 12., color).w(px(15.)).h(px(17.)))
            .child(div().flex_1().min_w_0().child(step.clone()))
    });
    col()
        .gap(px(4.))
        .text_size(px(12.))
        .line_height(px(17.))
        .children(lines.collect::<Vec<_>>())
}

#[cfg(feature = "snapshots")]
impl Form {
    pub fn told(&self) -> String {
        let done = self.over.as_ref().map(|o| &*o.said).unwrap_or_default();
        format!(
            " sheet {:?} busy {} steps {:?} trouble {:?} over {done:?}",
            self.what.title(),
            self.busy,
            self.steps,
            self.trouble
        )
    }
}
#[cfg(feature = "snapshots")]
impl Browser {
    pub fn pretend_form(&mut self, what: &str, cx: &mut Cx) {
        if what == "publish" {
            return self.switch_publish(cx);
        }
        self.change_form(cx, |form| match (&mut form.what, what) {
            (What::Publish(p), "public") => p.public = true,
            (What::Fork(p), "point") => p.point = true,
            (_, "squash") => form.method = Method::Squash,
            _ => panic!("no github-{what} here"),
        });
        self.look_up(cx)
    }
}
