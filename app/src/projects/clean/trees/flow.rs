//! When worktrees are looked at and who has to agree, as for repositories.
use super::*;
use flow::{ROUND, SIZE_GATE, show};
use locale::trf;
use super::super::flow;

/// The question before anything goes, as `panel` calls it.
pub const QUESTION: &str = "Remove Worktrees";
/// So many of those that were removed stay on the list.
const REMEMBERED: usize = 40;

/// What the windows show of it.
#[derive(Clone, Default)]
pub struct Shown {
    pub news: HashMap<PathBuf, News>,
    pub looking: bool,
    pub card: Option<Card>,
    turn: u64,
    cancel: Arc<found_core::job::State>,
}
impl Shown {
    /// The next look is another one, and the last one ends.
    fn begin(&mut self, looking: bool) -> (u64, Arc<found_core::job::State>) {
        self.stop();
        self.turn += 1;
        self.looking = looking;
        (self.turn, self.cancel.clone())
    }
    fn stop(&mut self) {
        self.cancel.cancelled.store(true, Ordering::Relaxed);
        self.cancel = Default::default();
    }
}
/// The worktrees of the projects that people see.
pub fn cases(index: &Index) -> Vec<Case> {
    let rules = &index.prefs.cleaning.trees;
    let mut all = vec![];
    for repo in index.listed() {
        let days = rules.of(&repo.id);
        let linked = repo.trees.iter().skip(1).filter(|t| t.available());
        all.extend(linked.map(|tree| Case {
            id: repo.id.clone(),
            root: tree.root.clone(),
            title: format!("{}  /  {}", index.prefs.title(repo), tree.branch),
            days,
            seen: index.clean.saved.used.get(&tree.root).copied().unwrap_or(0),
        }))
    }
    all
}
/// Once an hour. The looking itself happens once a day.
pub fn tick(cx: &mut App) {
    let index = cx.global::<Library>().index.clone();
    let round = index.clean.saved.trees_round;
    let now = now();
    let due = round > now || now - round >= ROUND;
    let free = !index.scanning && !is_busy(cx) && !index.clean.looking && !index.clean.trees.looking;
    if index.prefs.cleaning.trees.on && due && free && !cx.global::<jobs::Jobs>().is_busy() {
        review(true, cx)
    }
}
/// Look at every worktree. On its own it goes on to remove them, once someone
/// has agreed to that.
pub fn review(alone: bool, cx: &mut App) {
    let index = cx.global::<Library>().index.clone();
    if !index.clean.ready || index.clean.trees.looking || is_busy(cx) {
        return;
    }
    let (turn, cancel) = show(cx, |s| s.trees.begin(true));
    let (cases, world) = (cases(&index), flow::world(&index, cx));
    let all: HashSet<PathBuf> = cases.iter().map(|c| c.root.clone()).collect();
    let (tx, rx) = async_channel::unbounded::<Vec<(PathBuf, News)>>();
    std::thread::spawn(move || {
        let visits = flow::visits();
        let mut early = vec![];
        let mut ready = vec![];
        for case in &cases {
            if cancel.is_cancelled() {
                return;
            }
            match due_with_walk(case, &visits) {
                Ok((last, walk)) => ready.push((case, last, walk)),
                Err(why) => early.push((case.root.clone(), News::Stays(why))),
            }
        }
        if !early.is_empty() {
            let _ = tx.send_blocking(early);
        }
        if ready.is_empty() || cancel.is_cancelled() {
            return;
        }
        let roots: Vec<&Path> = ready.iter().map(|(case, _, _)| &*case.root).collect();
        let using = using::snapshot(&roots);
        for (case, last, walk) in ready {
            if cancel.is_cancelled() {
                return;
            }
            let news = match judge_with_walk(case, last, walk.as_ref(), &world, Some(&using)) {
                Ok(mut fit) => {
                    let _one = SIZE_GATE.lock().unwrap_or_else(|e| e.into_inner());
                    if cancel.is_cancelled() {
                        return;
                    }
                    let Some(size) = found_core::size::measure(&case.root, &cancel) else {
                        return;
                    };
                    fit.size = size;
                    News::Fits(fit)
                }
                Err(why) => News::Stays(why),
            };
            let _ = tx.send_blocking(vec![(case.root.clone(), news)]);
        }
    });
    cx.spawn(async move |cx| {
        let mut fits = vec![];
        while let Ok(batch) = rx.recv().await {
            for (root, news) in &batch {
                if let News::Fits(fit) = news {
                    fits.push((root.clone(), fit.size))
                }
            }
            let ours = cx.update(|cx| {
                show(cx, |s| {
                    let ours = s.trees.turn == turn;
                    if ours {
                        s.trees.news.extend(batch);
                    }
                    ours
                })
            });
            if !ours {
                return;
            }
        }
        cx.update(|cx| {
            let ours = show(cx, |s| {
                if s.trees.turn != turn {
                    return false;
                }
                s.trees.looking = false;
                s.trees.news.retain(|root, _| all.contains(root));
                if alone {
                    s.saved.trees_round = now();
                    s.saved.save()
                }
                true
            });
            if !ours || !alone || fits.is_empty() {
                return;
            }
            // They may have been changed since this began (including Never Remove).
            let index = cx.global::<Library>().index.clone();
            let rules = &index.prefs.cleaning.trees;
            let allowed: HashSet<PathBuf> = self::cases(&index)
                .into_iter()
                .filter(|c| c.days.is_some())
                .map(|c| c.root)
                .collect();
            fits.retain(|(root, _)| allowed.contains(root));
            if fits.is_empty() {
                return;
            }
            if rules.on && rules.agreed {
                clean(fits, None, cx)
            } else if rules.on {
                let size = fits.iter().map(|(_, size)| size).sum();
                show(cx, |s| s.trees.card = Some(Card::Asks(fits.len(), size)))
            }
        })
    })
    .detach()
}
/// Stop believing what was found out under other rules.
pub fn start_over(seen: bool, cx: &mut App) {
    let on = seen || cx.global::<Library>().index.prefs.cleaning.trees.on;
    show(cx, |s| {
        s.trees.begin(false);
        s.trees.news.clear();
        s.trees.card = None;
        s.saved.trees_round = 0;
        s.saved.save()
    });
    if on {
        review(false, cx)
    }
}
/// Take these away, one after the other. Whoever was asked wants an answer.
fn clean(these: Vec<(PathBuf, u64)>, who: Option<WeakEntity<Browser>>, cx: &mut App) {
    let index = cx.global::<Library>().index.clone();
    if is_busy(cx) || !index.clean.ready {
        return;
    }
    let mut cases = cases(&index);
    cases.retain(|c| these.iter().any(|(root, _)| *root == c.root));
    if cases.is_empty() {
        return;
    }
    let world = flow::world(&index, cx);
    Arc::make_mut(&mut cx.global_mut::<Library>().index).busy = true;
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let visits = flow::visits();
        for case in cases {
            let done = remove(&case, &visits, &world);
            let _ = tx.send_blocking((case, done));
        }
    });
    cx.spawn(async move |cx| {
        let (mut count, mut freed) = (0, 0);
        let (mut trouble, mut repos) = (vec![], HashSet::new());
        while let Ok((case, done)) = rx.recv().await {
            cx.update(|cx| match done {
                Ok(fit) => {
                    let known = these.iter().find(|(root, _)| *root == case.root);
                    let size = known.map_or(0, |(_, size)| *size);
                    count += 1;
                    freed += size;
                    if let Some(who) = &who {
                        use platform::sound::{Sound, play};
                        if count == 1 {
                            play(Sound::Empty)
                        }
                        who.update(cx, |app, cx| app.project_left(&case.root, false, cx)).ok();
                    }
                    show(cx, |s| {
                        s.trees.news.remove(&case.root);
                        s.saved.used.remove(&case.root);
                        s.saved.removed.retain(|r| r.root != case.root);
                        s.saved.removed.insert(
                            0,
                            Removed {
                                id: case.id.clone(),
                                root: case.root,
                                title: case.title,
                                branch: fit.branch,
                                size,
                                at: now(),
                            },
                        );
                        s.saved.removed.truncate(REMEMBERED);
                        s.saved.save()
                    });
                    repos.insert(case.id);
                }
                Err(why) => {
                    trouble.push(format!("{} • {}", case.title, sheet::why(&why)));
                    show(cx, |s| s.trees.news.insert(case.root, News::Stays(why)));
                }
            })
        }
        cx.update(|cx| {
            let index = Arc::make_mut(&mut cx.global_mut::<Library>().index);
            index.busy = false;
            let main = |r: &&Arc<Repo>| repos.contains(&r.id);
            let mains: Vec<_> = index.repos.iter().filter(main).map(|r| r.root().to_owned()).collect();
            for root in mains {
                let _ = cx.global::<Library>().requests.send(Request::Visit(root));
            }
            show(cx, |s| {
                s.trees.card = match count {
                    0 => None,
                    _ => Some(Card::Cleaned(count, freed)),
                }
            });
            if let Some(who) = who.filter(|_| !trouble.is_empty()) {
                let title = tr("Some worktrees were not removed");
                let _ = who.update(cx, |app, cx| {
                    app.fail(title, trouble.join("\n"));
                    cx.notify()
                });
            }
        })
    })
    .detach()
}
/// The commands of the question.
pub fn clean_action(app: &mut Browser, cmd: &'static str, w: &mut Window, cx: &mut Cx) -> bool {
    match cmd {
        "See Worktrees" => {
            app.projects.sees_trees = true;
            app.run(PANEL, w, cx)
        }
        "Hide Worktrees" => show(cx, |s| s.trees.card = None),
        QUESTION => {
            let index = &app.projects.index;
            let fits = cases(index).into_iter().filter_map(|case| {
                match index.clean.trees.news.get(&case.root) {
                    Some(News::Fits(fit)) => Some((case, fit.clone())),
                    _ => None,
                }
            });
            app.projects.asked_trees = fits.collect();
            app.projects.asked_trees_rules = Some(index.prefs.cleaning.trees.clone());
            app.panel = QUESTION;
            w.focus(&app.focus, cx)
        }
        "Remove Now" => app.remove_asked(w, cx),
        _ => return false,
    }
    cx.notify();
    true
}
impl Browser {
    fn remove_asked(&mut self, w: &mut Window, cx: &mut Cx) {
        if is_busy(cx) || self.panel != QUESTION {
            return;
        }
        let these = std::mem::take(&mut self.projects.asked_trees);
        let asked_rules = self.projects.asked_trees_rules.take();
        let these: Vec<_> = these.into_iter().map(|(case, fit)| (case.root, fit.size)).collect();
        self.dismiss(w, cx);
        if these.is_empty() {
            return;
        }
        let current = &self.projects.index.prefs.cleaning.trees;
        if asked_rules.as_ref().is_some_and(|shown| !shown.same_policy(current)) {
            self.announce(
                tr("The rules changed. Look at the list again."),
                "exclamationmark.triangle",
                cx,
            );
            return;
        }
        // This was the list the rules lead to. From now on they are enough.
        if current.on {
            self.configure(cx, |p| p.cleaning.trees.agreed = true)
        }
        self.announce(tr("Removing worktrees…"), "sparkles", cx);
        clean(these, Some(cx.weak_entity()), cx)
    }
    pub(super) fn tree_rules(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Rules)) {
        self.configure(cx, |p| p.cleaning.trees.change(change));
        start_over(self.panel == PANEL, cx)
    }
    /// Leave those of a project alone from now on. The others stay as they were
    /// agreed on.
    pub(super) fn never_remove(&mut self, id: PathBuf, cx: &mut Cx) {
        self.configure(cx, |p| {
            p.cleaning.trees.own.entry(id.clone()).or_default().never = true
        });
        if let Some(rules) = &mut self.projects.asked_trees_rules {
            rules.own.entry(id.clone()).or_default().never = true;
        }
        self.projects.asked_trees.retain(|(case, _)| case.id != id);
        let these = cases(&self.projects.index).into_iter().filter(|c| c.id == id);
        let these: Vec<_> = these.map(|c| (c.root, News::Stays(Skip::Never))).collect();
        show(cx, |s| s.trees.news.extend(these));
        cx.notify()
    }
    pub(super) fn restore_tree(&mut self, gone: Removed, cx: &mut Cx) {
        if is_busy(cx) {
            return;
        }
        cx.global_mut::<Library>().busy = true;
        let what = gone.clone();
        let task = cx.background_executor().spawn(async move { restore(&what) });
        cx.spawn(async move |this, cx| {
            let done = task.await;
            cx.update(|cx| {
                cx.global_mut::<Library>().busy = false;
                if done.is_ok() {
                    let requests = &cx.global::<Library>().requests;
                    let _ = requests.send(Request::Visit(gone.root.clone()));
                    show(cx, |s| {
                        s.saved.removed.retain(|r| r.root != gone.root);
                        s.saved.used.insert(gone.root.clone(), now());
                        s.saved.save()
                    })
                }
            });
            this.update(cx, |app, cx| {
                match done {
                    Ok(()) => app.announce(trf("“%@” is back", &[&gone.title]), "checkmark", cx),
                    Err(why) => app.fail(tr("The worktree could not be made again"), why),
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    pub(super) fn forget_trees(&mut self, cx: &mut Cx) {
        show(cx, |s| {
            s.saved.removed.clear();
            s.saved.save()
        })
    }
}
/// States of it that did not happen, for pictures.
#[cfg(feature = "snapshots")]
pub fn pretend(agreed: bool, cx: &mut App) {
    if agreed {
        let index = Arc::make_mut(&mut cx.global_mut::<Library>().index);
        let rules = &mut Arc::make_mut(&mut index.prefs).cleaning.trees;
        (rules.on, rules.agreed) = (true, true);
        return;
    }
    show(cx, |s| {
        s.ready = true;
        s.trees.card = Some(Card::Asks(2, 940_000_000));
    })
}
/// The rules and what they lead to, for the steps of a picture.
#[cfg(feature = "snapshots")]
pub fn told(cx: &App) -> String {
    let index = &cx.global::<Library>().index;
    let rules = &index.prefs.cleaning.trees;
    let news = index.clean.trees.news.values();
    let fits = news.filter(|n| matches!(n, News::Fits(_))).count();
    let own: Vec<_> = rules.own.values().map(|o| (o.never, o.days)).collect();
    format!(
        "worktrees on {} after {} agreed {} own {own:?} fit {fits} removed {}",
        rules.on,
        rules.days,
        rules.agreed,
        index.clean.saved.removed.len()
    )
}
