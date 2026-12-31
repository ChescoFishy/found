//! When repositories are looked at, who has to agree, and what is said about
//! it. The work itself runs on a thread of its own.
use super::*;
use locale::trf;

/// How often it is time to see whether something is due. The looking itself
/// happens once a day.
const PAUSE: Duration = Duration::from_secs(60 * 60);
pub(super) const ROUND: u64 = 20 * 60 * 60;
/// Serializes `found_core::size::measure` calls (each uses up to 4 APFS walk
/// threads) so `review()` workers don't spawn 3 × 4 = 12 APFS walk threads.
pub(super) static SIZE_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// The sheet with the rules and every repository, and the question before
/// anything goes, as `panel` calls them.
pub const PANEL: &str = "Repository Cleanup";
pub const QUESTION: &str = "Clean Repositories";

#[derive(Clone, PartialEq, Debug)]
pub struct Fit {
    pub last: u64,
    pub size: u64,
    /// Files that are only here and will be kept, and what they take.
    pub keep: Vec<PathBuf>,
    pub kept: u64,
    /// What will be lost, if anything.
    pub risk: Option<Skip>,
}
#[derive(Clone, PartialEq, Debug)]
pub enum News {
    Fits(Fit),
    Stays(Skip),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Card {
    /// So many can go, and nobody has agreed yet.
    Asks(usize, u64),
    Cleaned(usize, u64),
}
/// What the windows show of it.
#[derive(Clone, Default)]
pub struct Shown {
    /// Whether it is known what was cleaned before. Nothing happens until then.
    pub ready: bool,
    pub gone: Vec<Arc<Record>>,
    pub news: HashMap<PathBuf, News>,
    pub looking: bool,
    pub card: Option<Card>,
    pub trees: trees::Shown,
    pub(super) saved: Saved,
    turn: u64,
    cancel: Arc<found_core::job::State>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Saved {
    /// When a repository was last seen open in a tab, or came back. A worktree
    /// goes by its folder.
    pub used: HashMap<PathBuf, u64>,
    round: u64,
    /// The same for worktrees, and those that were removed.
    pub trees_round: u64,
    pub removed: Vec<trees::Removed>,
}
impl Saved {
    pub fn save(&self) {
        static WRITER: std::sync::LazyLock<mpsc::Sender<Saved>> =
            std::sync::LazyLock::new(|| settings::writer("cleanup.json"));
        let _ = WRITER.send(self.clone());
    }
}
impl Shown {
    /// Those whose place is empty; what was cloned again by hand is no news.
    pub fn missing<'a>(&'a self, index: &'a Index) -> impl Iterator<Item = &'a Arc<Record>> {
        let roots: HashSet<&Path> = if self.gone.is_empty() {
            HashSet::new()
        } else {
            index.repos.iter().map(|repo| repo.root()).collect()
        };
        self.gone
            .iter()
            .filter(move |r| !roots.contains(r.root.as_path()))
    }
}

/// One repository to look at.
#[derive(Clone, Debug)]
pub struct Case {
    pub id: PathBuf,
    pub root: PathBuf,
    pub title: String,
    pub rule: Rule,
    /// When it was seen open last.
    pub seen: u64,
}
enum Due {
    Ready(u64, Option<look::Walk>),
    Recent(u64, u32, Option<look::Walk>),
    Never,
}
fn check_due(case: &Case, visits: &[(PathBuf, u64)]) -> Result<Due, Skip> {
    let Some(days) = case.rule.days else {
        return Ok(Due::Never);
    };
    let (last, walk) = look::last_use_with_walk(&case.root, visits, case.seen, true)?;
    // A date from the future is no reason to hurry.
    match now().checked_sub(last) {
        Some(past) if past >= u64::from(days) * 86400 => Ok(Due::Ready(last, walk)),
        _ => Ok(Due::Recent(last, days, walk)),
    }
}
/// Whether its time has come. Says when it was used last.
pub fn is_due(case: &Case, visits: &[(PathBuf, u64)]) -> Result<u64, Skip> {
    match check_due(case, visits)? {
        Due::Ready(last, _) => Ok(last),
        Due::Recent(last, days, _) => Err(Skip::Recent(last, days)),
        Due::Never => Err(Skip::Never),
    }
}
fn measure_bounded(root: &Path, cancel: &found_core::job::State) -> Option<u64> {
    if cancel.is_cancelled() {
        return None;
    }
    let _guard = SIZE_GATE.lock().unwrap_or_else(|e| e.into_inner());
    if cancel.is_cancelled() {
        return None;
    }
    found_core::size::measure(root, cancel)
}
fn judge_checked(
    case: &Case,
    last: u64,
    walk: Option<look::Walk>,
    world: &World,
    using: Option<&look::UsingSnapshot>,
    cancel: &found_core::job::State,
) -> Option<News> {
    if cancel.is_cancelled() {
        return None;
    }
    let look = match look::judge_look(&case.root, &case.id, case.rule.mode, world, walk, using) {
        Ok(look) => look,
        Err(why) => return Some(News::Stays(why)),
    };
    let size = measure_bounded(&case.root, cancel)?;
    let kept = look
        .keep
        .iter()
        .filter_map(|p| case.root.join(p).symlink_metadata().ok());
    Some(News::Fits(Fit {
        last,
        size,
        kept: kept.map(|m| m.len()).sum(),
        keep: look.keep,
        risk: look.risk,
    }))
}
/// What would happen to it now. By hand it does not have to be due.
pub fn judge(case: &Case, visits: &[(PathBuf, u64)], by_hand: bool, world: &World) -> News {
    let cancel = found_core::job::State::default();
    let (last, walk) = match check_due(case, visits) {
        Ok(Due::Ready(last, walk)) => (last, walk),
        Ok(Due::Recent(last, _, walk)) if by_hand => (last, walk),
        Ok(Due::Recent(last, days, _)) => return News::Stays(Skip::Recent(last, days)),
        Ok(Due::Never) if by_hand => {
            match look::last_use_with_walk(&case.root, visits, case.seen, true) {
                Ok(pair) => pair,
                Err(why) => return News::Stays(why),
            }
        }
        Ok(Due::Never) => return News::Stays(Skip::Never),
        Err(why) => return News::Stays(why),
    };
    judge_checked(case, last, walk, world, None, &cancel).unwrap_or(News::Stays(Skip::Working))
}

pub(super) fn show<T>(cx: &mut App, change: impl FnOnce(&mut Shown) -> T) -> T {
    let index = Arc::make_mut(&mut cx.global_mut::<Library>().index);
    change(Arc::make_mut(&mut index.clean))
}
/// Whether a window has a folder of the repository open, in any of its tabs.
fn is_open(root: &Path, cx: &mut App) -> bool {
    let windows: Vec<_> = cx.windows();
    windows
        .into_iter()
        .filter_map(|w| w.downcast::<Browser>())
        .any(|w| {
            // A window that can't be asked right now may well have it open.
            w.read(cx).map_or(true, |app| app.has_open(root))
        })
}
pub(super) fn world(index: &Index, cx: &mut App) -> World {
    type Answer = mpsc::Sender<Result<(), Skip>>;
    let (ask, asked) = async_channel::unbounded::<(PathBuf, Answer)>();
    // The windows only answer on their own thread. The task ends with the
    // last one who could ask.
    cx.spawn(async move |cx| {
        while let Ok((root, answer)) = asked.recv().await {
            let state = cx.update(|cx| {
                if is_open(&root, cx) {
                    Err(Skip::Open)
                } else if cx.global::<Settings>().menu_bar.is_within(&root) {
                    Err(Skip::Pinned)
                } else if cx.global::<jobs::Jobs>().is_busy() {
                    Err(Skip::Working)
                } else {
                    Ok(())
                }
            });
            let _ = answer.send(state);
        }
    })
    .detach();
    let free = move |root: &Path| {
        let (tx, rx) = mpsc::channel();
        let _ = ask.send_blocking((root.to_owned(), tx));
        rx.recv_timeout(Duration::from_secs(20))
            .unwrap_or(Err(Skip::Working))
    };
    let prefs = &index.prefs;
    let places = prefs
        .roots
        .iter()
        .chain([&prefs.projects, &prefs.worktrees]);
    World {
        store: store(),
        others: index.repos.iter().map(|r| r.root().to_owned()).collect(),
        alternates: None,
        places: places.cloned().collect(),
        // In a made-up home it is a folder.
        #[cfg(feature = "snapshots")]
        github: |_, url| url.contains("/github.com/"),
        #[cfg(not(feature = "snapshots"))]
        github: look::is_github,
        trash: |p| objc2::rc::autoreleasepool(|_| platform::trash(p)),
        free: Arc::new(free),
        extra: &[],
        patience: Duration::from_secs(40),
    }
}
fn store() -> PathBuf {
    settings::data_dir().join("Cleaned Repositories")
}
pub(super) fn visits() -> Vec<(PathBuf, u64)> {
    let all = found_core::access::snapshot().into_iter();
    all.map(|(p, s)| (p, (s.last_ms / 1000).max(0) as u64))
        .collect()
}
/// The repositories people see in Projects. A hidden one is left alone: it
/// would go without anyone noticing.
fn cases(index: &Index) -> Vec<Case> {
    index.listed().map(|r| case(index, r)).collect()
}
fn case(index: &Index, r: &Repo) -> Case {
    Case {
        id: r.id.clone(),
        root: r.root().to_owned(),
        title: index.prefs.title(r),
        rule: index.prefs.cleaning.of(&r.id),
        seen: index.clean.saved.used.get(&r.id).copied().unwrap_or(0),
    }
}

/// Find out what was cleaned before, and look again every day.
pub fn start(cx: &mut App) {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let saved = fs::read(settings::data_dir().join("cleanup.json")).ok();
        let saved: Saved = saved
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        let _ = tx.send_blocking((keep::recover(&store()), saved));
    });
    cx.spawn(async move |cx| {
        let Ok((gone, saved)) = rx.recv().await else {
            return;
        };
        cx.update(|cx| {
            show(cx, |s| {
                s.gone = gone.into_iter().map(Arc::new).collect();
                s.saved = saved;
                s.ready = true
            })
        });
        // Not while everything else begins.
        let mut pause = Duration::from_secs(4 * 60);
        loop {
            cx.background_executor().timer(pause).await;
            pause = PAUSE;
            cx.update(tick)
        }
    })
    .detach()
}
fn tick(cx: &mut App) {
    let index = cx.global::<Library>().index.clone();
    let rules = &index.prefs.cleaning;
    if !index.clean.ready || !rules.on && !rules.trees.on {
        return;
    }
    let linked = index.repos.iter().flat_map(|r| r.trees.iter().skip(1));
    let linked = linked.filter(|t| is_open(&t.root, cx)).map(|t| t.root.clone());
    let linked: Vec<_> = linked.collect();
    let open: Vec<_> = index
        .repos
        .iter()
        .filter(|r| r.trees.iter().any(|t| is_open(&t.root, cx)))
        .map(|r| r.id.clone())
        .chain(linked)
        .collect();
    let now = now();
    let round = index.clean.saved.round;
    // A clock that was set back must not put it off for years.
    let due = round > now || now - round >= ROUND;
    let free = !index.scanning && !index.busy && !index.clean.looking;
    if !open.is_empty() {
        show(cx, |s| {
            s.saved.used.extend(open.into_iter().map(|id| (id, now)));
            s.saved.save()
        })
    }
    if index.prefs.cleaning.on && due && free && !cx.global::<jobs::Jobs>().is_busy() {
        review(true, cx)
    }
    trees::tick(cx)
}
/// Refresh cached `in_trash` flags off the UI thread, only notifying windows
/// if any record's Trash presence changed.
fn refresh_trash(cx: &mut App) {
    let gone = cx.global::<Library>().index.clean.gone.clone();
    if gone.is_empty() {
        return;
    }
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let changes: Vec<_> = gone
            .into_iter()
            .filter_map(|r| {
                let now_in_trash = r.is_in_trash();
                (now_in_trash != r.in_trash).then_some((r.root.clone(), r.at, now_in_trash))
            })
            .collect();
        if !changes.is_empty() {
            let _ = tx.send_blocking(changes);
        }
    });
    cx.spawn(async move |cx| {
        let Ok(changes) = rx.recv().await else {
            return;
        };
        cx.update(|cx| {
            show(cx, |s| {
                for (root, at, in_trash) in changes {
                    if let Some(rec) = s.gone.iter_mut().find(|r| r.root == root && r.at == at) {
                        Arc::make_mut(rec).in_trash = in_trash;
                    }
                }
            })
        })
    })
    .detach()
}

/// Look at every repository. On its own it goes on to clean them, once someone
/// has agreed to that.
pub fn review(alone: bool, cx: &mut App) {
    let index = cx.global::<Library>().index.clone();
    if !index.clean.ready || index.clean.looking || index.busy {
        return;
    }
    let (turn, cancel) = show(cx, |s| {
        s.cancel
            .cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let cancel = Arc::new(found_core::job::State::default());
        s.cancel = cancel.clone();
        s.looking = true;
        s.turn += 1;
        (s.turn, cancel)
    });
    let (cases, mut world) = (cases(&index), world(&index, cx));
    let (tx, rx) = async_channel::unbounded::<Vec<(PathBuf, News)>>();
    let all: HashSet<PathBuf> = cases.iter().map(|c| c.id.clone()).collect();
    std::thread::spawn(move || {
        if cancel.is_cancelled() {
            return;
        }
        world.prepare_alternates();
        let visits = visits();

        // Phase 1: check due status (short-circuiting walks for repos used today)
        // and carry any completed `Walk` into Phase 2 without re-walking.
        let next = std::sync::atomic::AtomicUsize::new(0);
        let early = std::sync::Mutex::new(Vec::<(PathBuf, News)>::new());
        let due = std::sync::Mutex::new(Vec::<(usize, u64, Option<look::Walk>)>::new());
        std::thread::scope(|s| {
            for _ in 0..cases.len().min(3) {
                s.spawn(|| {
                    let mut local_early = Vec::new();
                    let mut local_due = Vec::new();
                    loop {
                        if cancel.is_cancelled() {
                            break;
                        }
                        let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(case) = cases.get(idx) else {
                            break;
                        };
                        match check_due(case, &visits) {
                            Ok(Due::Ready(last, walk)) => local_due.push((idx, last, walk)),
                            Ok(Due::Recent(last, days, _)) => {
                                local_early.push((case.id.clone(), News::Stays(Skip::Recent(last, days))))
                            }
                            Ok(Due::Never) => {
                                local_early.push((case.id.clone(), News::Stays(Skip::Never)))
                            }
                            Err(why) => local_early.push((case.id.clone(), News::Stays(why))),
                        }
                    }
                    if !local_early.is_empty() {
                        early.lock().unwrap_or_else(|e| e.into_inner()).extend(local_early);
                    }
                    if !local_due.is_empty() {
                        due.lock().unwrap_or_else(|e| e.into_inner()).extend(local_due);
                    }
                });
            }
        });
        if cancel.is_cancelled() {
            return;
        }
        let early = early.into_inner().unwrap_or_else(|e| e.into_inner());
        if !early.is_empty() {
            let _ = tx.send_blocking(early);
        }
        let mut due = due.into_inner().unwrap_or_else(|e| e.into_inner());
        if due.is_empty() || cancel.is_cancelled() {
            return;
        }
        due.sort_by_key(|(idx, _, _)| *idx);

        // Phase 2: take ONE read-only `using::snapshot` across all due roots,
        // then inspect due repositories in parallel.
        let due_roots: Vec<&Path> = due.iter().map(|(i, _, _)| cases[*i].root.as_path()).collect();
        let using_snap = using::snapshot(&due_roots);
        if cancel.is_cancelled() {
            return;
        }
        let queue = std::sync::Mutex::new(due.into_iter());
        std::thread::scope(|s| {
            for _ in 0..due_roots.len().min(3) {
                s.spawn(|| loop {
                    if cancel.is_cancelled() {
                        break;
                    }
                    let next = queue.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some((idx, last, walk)) = next else {
                        break;
                    };
                    let case = &cases[idx];
                    if let Some(news) =
                        judge_checked(case, last, walk, &world, Some(&using_snap), &cancel)
                        && !cancel.is_cancelled()
                    {
                        let _ = tx.send_blocking(vec![(case.id.clone(), news)]);
                    }
                });
            }
        });
    });
    cx.spawn(async move |cx| {
        let mut fits = vec![];
        let mut pending = vec![];
        let flush_interval = Duration::from_millis(150);
        // Allow the first batch (Phase 1 non-due repos) to flush right away when visible.
        let mut last_flush = Instant::now().checked_sub(flush_interval).unwrap_or_else(Instant::now);
        while let Ok(first) = rx.recv().await {
            pending.extend(first);
            while let Ok(more) = rx.try_recv() {
                pending.extend(more);
            }
            if !alone && last_flush.elapsed() >= flush_interval {
                let batch = std::mem::take(&mut pending);
                for (id, news) in &batch {
                    if let News::Fits(fit) = news {
                        fits.push((id.clone(), fit.size));
                    }
                }
                let ours = cx.update(|cx| {
                    show(cx, |s| {
                        if s.turn != turn {
                            return false;
                        }
                        for (id, news) in batch {
                            s.news.insert(id, news);
                        }
                        true
                    })
                });
                last_flush = Instant::now();
                if !ours {
                    return;
                }
            }
        }
        for (id, news) in &pending {
            if let News::Fits(fit) = news {
                fits.push((id.clone(), fit.size));
            }
        }
        cx.update(|cx| {
            let ours = show(cx, |s| {
                if s.turn != turn {
                    return false;
                }
                for (id, news) in pending {
                    s.news.insert(id, news);
                }
                s.looking = false;
                s.news.retain(|id, _| all.contains(id));
                if alone {
                    s.saved.round = now();
                    s.saved.save()
                }
                true
            });
            if !ours || !alone || fits.is_empty() {
                return;
            }
            let rules = &cx.global::<Library>().index.prefs.cleaning;
            // They may have been changed since this began.
            if rules.on && rules.agreed {
                clean(fits, false, None, cx)
            } else if rules.on {
                let size = fits.iter().map(|(_, size)| size).sum();
                show(cx, |s| s.card = Some(Card::Asks(fits.len(), size)))
            }
        })
    })
    .detach()
}
/// Stop believing what was found out under other rules. Whoever has the list in
/// front of them wants to see where the new ones lead.
fn start_over(seen: bool, cx: &mut App) {
    let on = seen || cx.global::<Library>().index.prefs.cleaning.on;
    show(cx, |s| {
        s.cancel
            .cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        s.turn += 1;
        s.looking = false;
        s.news.clear();
        s.card = None;
        s.saved.round = 0;
        s.saved.save()
    });
    if on {
        review(false, cx)
    }
}

/// Take these away, one after the other. Whoever asked by hand wants an answer.
fn clean(
    these: Vec<(PathBuf, u64)>,
    by_hand: bool,
    who: Option<WeakEntity<Browser>>,
    cx: &mut App,
) {
    let index = cx.global::<Library>().index.clone();
    if index.busy || !index.clean.ready {
        return;
    }
    let cases: Vec<_> = these
        .into_iter()
        .filter_map(|(id, size)| {
            let repo = index.repos.iter().find(|r| r.id == id)?;
            Some((case(&index, repo), size))
        })
        .collect();
    let mut world = world(&index, cx);
    Arc::make_mut(&mut cx.global_mut::<Library>().index).busy = true;
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        world.prepare_alternates();
        let visits = visits();
        for (case, size) in cases {
            let done = is_due(&case, &visits)
                .map(drop)
                .or_else(|why| match why {
                    Skip::Never | Skip::Recent(..) if by_hand => Ok(()),
                    why => Err(why),
                })
                .and_then(|()| {
                    keep::clean(
                        &case.root,
                        &case.id,
                        case.title.clone(),
                        size,
                        case.rule,
                        &world,
                    )
                });
            let _ = tx.send_blocking((case, done));
        }
    });
    cx.spawn(async move |cx| {
        let (mut count, mut freed) = (0, 0);
        let mut trouble = vec![];
        while let Ok((case, done)) = rx.recv().await {
            cx.update(|cx| match done {
                Ok(record) => {
                    count += 1;
                    freed += record.size;
                    // What it does on its own is told later, and not heard.
                    if let Some(who) = &who {
                        use platform::sound::{Sound, play};
                        let to_bin = !case.rule.direct;
                        if count == 1 {
                            play(if to_bin { Sound::Trash } else { Sound::Empty })
                        }
                        who.update(cx, |app, cx| app.project_left(&case.root, to_bin, cx))
                            .ok();
                    }
                    let index = Arc::make_mut(&mut cx.global_mut::<Library>().index);
                    index.repos.retain(|r| r.id != case.id);
                    index.reindex();
                    index.version = index.version.wrapping_add(1);
                    show(cx, |s| {
                        s.news.remove(&case.id);
                        s.gone.insert(0, Arc::new(record))
                    })
                }
                Err(why) => {
                    trouble.push(format!("{} • {}", case.title, ui::why(&why)));
                    show(cx, |s| s.news.insert(case.id, News::Stays(why)));
                }
            })
        }
        cx.update(|cx| {
            Arc::make_mut(&mut cx.global_mut::<Library>().index).busy = false;
            show(cx, |s| {
                s.card = match count {
                    0 => None,
                    _ => Some(Card::Cleaned(count, freed)),
                }
            });
            refresh(cx);
            if let Some(who) = who.filter(|_| !trouble.is_empty()) {
                let title = tr("Some repositories were not cleaned");
                let _ = who.update(cx, |app, cx| {
                    app.fail(title, trouble.join("\n"));
                    cx.notify()
                });
            }
        })
    })
    .detach()
}

impl Browser {
    /// Whether one of its tabs is at this folder or inside of it, or a merge is
    /// open on it.
    pub fn has_open(&self, root: &Path) -> bool {
        self.panes
            .iter()
            .any(|p| p.path().starts_with(root) || p.base().starts_with(root))
            || self.tabs.are_in(root)
            || self.panel == merge::PANEL && self.projects.merge.is_at(root)
    }
    pub(in crate::projects) fn clean_action(
        &mut self,
        cmd: &'static str,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        match cmd {
            PANEL | "See Cleanup" => {
                if cmd != PANEL {
                    self.projects.sees_trees = false
                }
                if self.panel.is_empty() || self.panel != PANEL {
                    self.dismiss(w, cx)
                }
                self.panel = PANEL;
                w.focus(&self.focus, cx);
                show(cx, |s| s.card = None);
                show(cx, |s| s.trees.card = None);
                refresh_trash(cx);
                review(false, cx);
                trees::review(false, cx)
            }
            "Look Again" => {
                refresh_trash(cx);
                review(false, cx);
                trees::review(false, cx)
            }
            "Hide Cleanup" => show(cx, |s| s.card = None),
            QUESTION => {
                let index = &self.projects.index;
                let fits = index
                    .listed()
                    .filter_map(|r| match index.clean.news.get(&r.id) {
                        Some(News::Fits(fit)) => {
                            Some((r.id.clone(), Some(News::Fits(fit.clone()))))
                        }
                        _ => None,
                    });
                self.projects.asked = fits.collect();
                self.projects.by_hand = false;
                self.ask_to_clean(w, cx)
            }
            "Clean Now" => self.clean_asked(w, cx),
            "Clone Cleaned Repository" => {
                if let Some(record) = self.cleaned_at(self.pane().path()).cloned() {
                    self.bring_back(record, false, cx)
                }
            }
            _ => return trees::clean_action(self, cmd, w, cx),
        }
        cx.notify();
        true
    }
    fn ask_to_clean(&mut self, w: &mut Window, cx: &mut Cx) {
        self.panel = QUESTION;
        w.focus(&self.focus, cx);
        cx.notify()
    }
    /// One repository, now. It is looked at first, and then there is a question.
    pub(in crate::projects) fn clean_one(&mut self, id: PathBuf, w: &mut Window, cx: &mut Cx) {
        let index = self.projects.index.clone();
        let Some(repo) = index.repos.iter().find(|r| r.id == id) else {
            return;
        };
        self.dismiss(w, cx);
        self.projects.asked = vec![(id.clone(), None)];
        self.projects.by_hand = true;
        self.ask_to_clean(w, cx);
        let (case, mut world) = (case(&index, repo), world(&index, cx));
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            world.prepare_alternates();
            let _ = tx.send_blocking(judge(&case, &visits(), true, &world));
        });
        cx.spawn(async move |this, cx| {
            let Ok(news) = rx.recv().await else {
                return;
            };
            this.update(cx, |app, cx| {
                for (_, now) in app.projects.asked.iter_mut().filter(|(i, _)| *i == id) {
                    *now = Some(news.clone())
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    fn clean_asked(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.projects.index.busy || self.panel != QUESTION {
            return;
        }
        let these: Vec<_> = std::mem::take(&mut self.projects.asked)
            .into_iter()
            .filter_map(|(id, news)| match news {
                Some(News::Fits(fit)) => Some((id, fit.size)),
                _ => None,
            })
            .collect();
        let by_hand = self.projects.by_hand;
        self.dismiss(w, cx);
        if these.is_empty() {
            return;
        }
        // This was the list the rules lead to. From now on they are enough.
        if !by_hand && self.projects.index.prefs.cleaning.on {
            self.configure(cx, |p| p.cleaning.agreed = true)
        }
        self.announce(tr("Cleaning…"), "sparkles", cx);
        clean(these, by_hand, Some(cx.weak_entity()), cx)
    }
    pub(in crate::projects) fn clean_rules(
        &mut self,
        cx: &mut Cx,
        change: impl FnOnce(&mut Rules),
    ) {
        self.configure(cx, |p| p.cleaning.change(change));
        start_over(self.panel == PANEL, cx)
    }
    /// Leave one alone from now on. The others stay as they were agreed on.
    pub(in crate::projects) fn never_clean(&mut self, id: PathBuf, cx: &mut Cx) {
        self.configure(cx, |p| {
            p.cleaning.own.entry(id.clone()).or_default().never = true
        });
        self.projects.asked.retain(|(i, _)| *i != id);
        show(cx, |s| s.news.insert(id, News::Stays(Skip::Never)));
        cx.notify()
    }
    /// Bring a cleaned repository back: from GitHub, or out of the Trash.
    pub(in crate::projects) fn bring_back(
        &mut self,
        record: Arc<Record>,
        trash: bool,
        cx: &mut Cx,
    ) {
        let index = self.projects.index.clone();
        if index.busy {
            return;
        }
        let world = world(&index, cx);
        Arc::make_mut(&mut cx.global_mut::<Library>().index).busy = true;
        let title = record.title.clone();
        let says = tr(if trash {
            "Putting back…"
        } else {
            "Cloning again…"
        });
        self.announce(
            format!("{title} • {says}"),
            "arrow.triangle.2.circlepath",
            cx,
        );
        let (tx, rx) = async_channel::bounded(1);
        let mut work = (*record).clone();
        std::thread::spawn(move || {
            let done = if trash {
                work.put_back().map(|()| vec![])
            } else {
                work.restore(&world)
            };
            let _ = tx.send_blocking(done);
        });
        cx.spawn(async move |this, cx| {
            let done = rx.recv().await.unwrap_or_else(|e| Err(e.to_string()));
            cx.update(|cx| {
                Arc::make_mut(&mut cx.global_mut::<Library>().index).busy = false;
                if done.is_ok() {
                    show(cx, |s| {
                        s.gone.retain(|r| r.root != record.root || r.at != record.at);
                        s.saved.used.insert(record.id.clone(), now());
                        s.saved.save()
                    });
                    visit_found(&record.root, cx);
                }
            });
            this.update(cx, |app, cx| {
                match done {
                    Err(e) => app.fail(trf("“%@” could not be brought back", &[&title]), e),
                    Ok(lost) => {
                        for i in 0..app.panes.len() {
                            if app.panes[i].path().starts_with(&record.root) {
                                app.load(i, cx)
                            }
                        }
                        if lost.is_empty() {
                            app.announce(trf("“%@” is back", &[&title]), "checkmark", cx)
                        } else {
                            app.fail(
                                trf("“%@” is back, but not all of it", &[&title]),
                                format!(
                                    "{}\n{}",
                                    tr("GitHub no longer has these, or something was in their place:"),
                                    lost.join("\n")
                                ),
                            )
                        }
                    }
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    pub(in crate::projects) fn forget_cleaned(&mut self, record: Arc<Record>, cx: &mut Cx) {
        let world = world(&self.projects.index.clone(), cx);
        let work = record.clone();
        let task = cx
            .background_executor()
            .spawn(async move { work.drop_it(&world) });
        cx.spawn(async move |this, cx| {
            let done = task.await;
            this.update(cx, |app, cx| {
                match done {
                    Err(e) => app.fail(tr("Remove from List"), e),
                    Ok(()) => show(cx, |s| {
                        s.gone
                            .retain(|r| r.root != record.root || r.at != record.at)
                    }),
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    /// The cleaned repository a folder that is not there belongs to.
    pub fn cleaned_at(&self, path: &Path) -> Option<&Arc<Record>> {
        self.projects
            .index
            .clean
            .gone
            .iter()
            .find(|r| path.starts_with(&r.root))
    }
}
/// Look at a repository that is there again, even if visits are not looked at.
fn visit_found(root: &Path, cx: &App) {
    let _ = cx
        .global::<Library>()
        .requests
        .send(Request::Visit(root.to_owned()));
}

/// States of it that did not happen, for pictures.
#[cfg(feature = "snapshots")]
pub fn pretend(what: &str, cx: &mut App) {
    match what {
        "worktrees" => return trees::pretend(false, cx),
        "agreed" => return trees::pretend(true, cx),
        "hour" => return tick(cx),
        _ => {}
    }
    let at = now();
    show(cx, |s| {
        s.ready = true;
        s.card = match what {
            "asks" => Some(Card::Asks(3, 1_840_000_000)),
            "cleaned" => Some(Card::Cleaned(2, 1_210_000_000)),
            _ => None,
        };
        s.gone = vec![
            Arc::new(Record::named(
                home().join("Projects/old-site"),
                "old-site",
                412_000_000,
                at - 3 * 86400,
            )),
            Arc::new(Record::named(
                home().join("Projects/weather-cli"),
                "weather-cli",
                96_000_000,
                at - 12 * 86400,
            )),
        ];
    })
}
