//! Git where the files are: how many of them changed, only those, and what
//! changed in the chosen one. Everything comes from the index that is there
//! anyway, so a folder without Git pays nothing for it.
use super::*;
use found_core::search::Among;
use locale::trf;
use platform::watch::Watch;
use std::time::Duration;
use theme::look;
use view::*;

/// The command that turns it on and off.
pub const ONLY: &str = "Show Only Changes";
/// A list opens the folders that have changes, up to this many.
const OPENED: usize = 200;

/// A pane that only shows what changed in one checkout.
#[derive(Default)]
pub struct Only {
    root: PathBuf,
    /// The folder on show, those that were opened in it by themselves, so that
    /// one that is closed stays closed, and the open ones from before.
    at: PathBuf,
    opened: HashSet<PathBuf>,
    before: HashSet<PathBuf>,
}
/// Which files changed, to ask from any thread.
#[derive(Clone)]
pub struct Changed {
    index: Arc<Index>,
    /// Checkouts with changes, and the folders that lead to them.
    ways: HashSet<PathBuf>,
}
impl Changed {
    /// Whether it changed. A folder that only has such files in it says no,
    /// and one without any says nothing.
    fn says(&self, path: &Path) -> Option<bool> {
        if self.ways.contains(path) {
            return Some(false);
        }
        match self.index.at(path)?.1.mark(path)? {
            "!" => None,
            mark => Some(mark != "●"),
        }
    }
    pub fn keep(&self, rows: &mut Vec<Entry>) {
        let Some(dir) = rows.first().and_then(|e| e.path.parent()).map(Path::to_owned) else {
            return;
        };
        let dir_tree = self.index.at(&dir).map(|(_, t)| t);
        rows.retain(|e| {
            if self.ways.contains(&e.path) {
                return true;
            }
            let tree = if !e.is_dir && !e.is_symlink && e.path.parent() == Some(dir.as_path()) {
                dir_tree
            } else {
                self.index.at(&e.path).map(|(_, t)| t)
            };
            let Some(tree) = tree else {
                return false;
            };
            !matches!(tree.mark(&e.path), None | Some("!"))
        });
    }
    pub fn among(self) -> Among {
        Arc::new(move |path| self.says(path))
    }
}
/// What Git has to say about one file, to be read on another thread.
pub struct Edit {
    root: PathBuf,
    change: git::Change,
}
impl Edit {
    #[cfg(test)]
    pub fn read(&self) -> Option<String> {
        self.read_with_stop(&archive::Stop::default())
    }
    pub fn read_with_stop(&self, stop: &archive::Stop) -> Option<String> {
        git::diff_with_stop(&self.root, &self.change, stop).ok()
    }
}
impl Index {
    pub fn changed(self: &Arc<Self>) -> Changed {
        let trees = self.repos.iter().flat_map(|r| &r.trees);
        let trees = trees.filter(|t| !t.changes.is_empty());
        Changed {
            ways: trees
                .flat_map(|t| t.root.ancestors().map(Path::to_owned))
                .collect(),
            index: self.clone(),
        }
    }
    /// A file that is new has no other version to compare it with.
    pub fn edit(&self, file: &Path) -> Option<Edit> {
        let (_, tree) = self.at(file)?;
        // Most files did not change, which this knows without a look at all.
        tree.mark(file).filter(|mark| !matches!(*mark, "?" | "!"))?;
        let below = file.strip_prefix(&tree.root).ok()?;
        let change = tree.changes.iter().find(|c| c.file == below)?;
        Some(Edit {
            root: tree.root.clone(),
            change: change.clone(),
        })
    }
    /// How Git calls the change of a file, to know when that is another.
    pub fn code(&self, file: &Path) -> Option<&str> {
        self.at(file)?.1.mark(file)
    }
    pub fn reads_contents(&self) -> bool {
        self.prefs.contents
    }
    /// Whether two indexes know of the same changes below a folder.
    fn agrees(&self, other: &Self, folder: &Path) -> bool {
        let here = |index: &Self| -> Vec<(PathBuf, usize, usize)> {
            let mut all = vec![];
            for (ri, repo) in index.repos.iter().enumerate() {
                for (ti, tree) in repo.trees.iter().enumerate() {
                    let near = tree.root.starts_with(folder) || folder.starts_with(&tree.root);
                    if near && !tree.changes.is_empty() {
                        all.push((tree.root.clone(), ri, ti))
                    }
                }
            }
            all.sort();
            all
        };
        let (a, b) = (here(self), here(other));
        a.len() == b.len()
            && a.iter()
                .zip(&b)
                .all(|((root, r, t), (other_root, or, ot))| {
                    root == other_root
                        && self.repos[*r].trees[*t].changes == other.repos[*or].trees[*ot].changes
                })
    }
}
/// Where Git writes when something is committed, staged, fetched or pushed, or
/// when the branch is another one.
fn written(root: &Path, branch: &str) -> Vec<PathBuf> {
    let dot = root.join(".git");
    // A linked checkout has a file that says where its own part is.
    let own = fs::read_to_string(&dot).ok();
    let own = own.and_then(|text| Some(root.join(text.strip_prefix("gitdir:")?.trim())));
    let own = own.unwrap_or(dot);
    let common = fs::read_to_string(own.join("commondir")).ok();
    let common = common.map_or(own.clone(), |text| own.join(text.trim()));
    // The folder of a branch such as "feature/one" is a deeper one.
    let below = Path::new(branch).parent().unwrap_or(Path::new(""));
    let mut all = vec![own, common.join("refs/heads").join(below)];
    if let Ok(remotes) = fs::read_dir(common.join("refs/remotes")) {
        all.extend(remotes.flatten().take(8).map(|e| e.path().join(below)))
    }
    all.retain(|p| p.is_dir());
    all
}
/// What is watched to know that Git did something, for the panes of a window.
#[derive(Default)]
pub struct Watched {
    trees: Vec<(PathBuf, String)>,
    /// Ends when it goes.
    _task: Option<Task<()>>,
}
/// The folders with changes in them below this one, the nearest first.
fn leading(tree: &Tree, folder: &Path) -> Vec<PathBuf> {
    let mut all: Vec<_> = tree
        .folders()
        .map(|below| tree.root.join(below))
        .filter(|path| path != folder && path.starts_with(folder))
        .collect();
    all.sort_by_cached_key(|path| (path.components().count(), path.clone()));
    all.truncate(OPENED);
    all
}
impl Pane {
    /// Whether only what changed is on show. A search looks through everything.
    pub fn only_changes(&self) -> bool {
        !self.searching()
            && self
                .only
                .as_ref()
                .is_some_and(|o| self.path().starts_with(&o.root))
    }
    /// Before the folder is read: what to keep of it, if not everything.
    pub fn changes_to_keep(&mut self, index: &Arc<Index>, list: bool) -> Option<Changed> {
        let here = self.history.path.clone();
        let only = self.only.as_mut()?;
        // Elsewhere there is nothing to compare with, and it ends.
        let Some((_, tree)) = index.at(&here).filter(|_| here.starts_with(&only.root)) else {
            self.only = None;
            return None;
        };
        if only.at != here {
            only.at = here.clone();
            only.before.clear();
            only.opened.clear()
        }
        if list {
            for folder in leading(tree, &here) {
                if only.opened.insert(folder.clone()) {
                    self.expanded.insert(folder);
                }
            }
        }
        Some(index.changed())
    }
    /// Everything again, with the same folders open as before.
    pub fn show_all(&mut self) {
        if let Some(only) = self.only.take()
            && only.at == self.path()
        {
            self.expanded = only.before
        }
    }
}
impl Browser {
    pub fn only_action(&mut self, cx: &mut Cx) {
        let i = self.active;
        let root = self.projects.index.at(self.panes[i].path());
        let root = root.map(|(_, tree)| tree.root.clone());
        let p = &mut self.panes[i];
        if p.only_changes() {
            p.show_all()
        } else if let Some(root) = root.filter(|_| !p.searching()) {
            p.only = Some(Only {
                root,
                at: p.path().to_owned(),
                before: p.expanded.clone(),
                ..Default::default()
            })
        } else {
            return;
        }
        p.reveal = true;
        self.load(i, cx);
        cx.notify()
    }
    /// Git answered again. What only shows changes may have others now.
    pub fn changes_came(&mut self, index: Arc<Index>, cx: &mut Cx) {
        if Arc::ptr_eq(&self.projects.index, &index) {
            cx.notify();
            return;
        }
        let old = std::mem::replace(&mut self.projects.index, index);
        if self.page.is_some() {
            return cx.notify();
        }
        for i in 0..self.panes.len() {
            let p = &self.panes[i];
            if p.find.projects {
                if old.version != self.projects.index.version {
                    self.refresh_search(i, cx);
                }
                continue;
            }
            if !(p.only_changes() || p.find.changed && p.searching()) {
                continue;
            }
            let folder = if !p.searching() {
                p.path().to_owned()
            } else {
                p.search_root()
            };
            // The same answer again must not lead to another question.
            if !old.agrees(&self.projects.index, &folder) {
                self.load(i, cx)
            }
        }
        self.watch_git(cx);
        cx.notify()
    }
    /// A commit in a terminal changes nothing in the folder on show.
    pub fn watch_git(&mut self, cx: &mut Cx) {
        /// Git writes several files, and some programs ask it all the time.
        const PAUSE: Duration = Duration::from_millis(700);
        let index = &self.projects.index;
        let trees = self.panes.iter().filter_map(|p| index.at(p.path()));
        let mut trees: Vec<_> = trees
            .map(|(_, t)| (t.root.clone(), t.branch.clone()))
            .collect();
        trees.sort();
        trees.dedup();
        if trees == self.projects.watched.trees {
            return;
        }
        let these = trees.clone();
        let task = cx.spawn(async move |_, cx| {
            for n in 0.. {
                let from = these.clone();
                let watch = cx.background_executor().spawn(async move {
                    let all = from.iter().flat_map(|(root, b)| written(root, b));
                    let all: Vec<_> = all.collect();
                    let (first, rest) = all.split_first()?;
                    Watch::new(first, rest.to_vec()).ok()
                });
                let Some((watch, _stop)) = watch.await else {
                    return;
                };
                // Only now, or what came in between would be missed.
                if n > 0 {
                    cx.update(|cx| these.iter().for_each(|(root, _)| visit(root, cx)))
                }
                if watch.wait().recv().await.is_err() {
                    return;
                }
                cx.background_executor().timer(PAUSE).await
            }
        });
        self.projects.watched = Watched {
            trees,
            _task: Some(task),
        }
    }
    /// The branch and how many files changed, as far as there is room, with
    /// the room it takes.
    pub fn git_strip(
        &self,
        i: usize,
        spare: f32,
        size: f32,
        w: &Window,
        cx: &mut Cx,
    ) -> Option<(Div, f32)> {
        const ICON: f32 = 24.;
        const LEAST: f32 = 66.;
        let p = &self.panes[i];
        if p.find.projects {
            return None;
        }
        let (_, tree) = self.projects.index.at(p.path())?;
        let t = look();
        let wide = |text: &str| bar::text_width(text, size, FontWeight::NORMAL, &t, w).ceil();
        let count = count(tree, p.path());
        let chip = count.as_ref().map_or(0., |c| wide(c) + 30.);
        let title = title(tree);
        let whole = wide(&title) + 36.;
        let room = if chip > 0. { spare - chip - 2. } else { spare };
        let branch = if room >= LEAST.min(whole) {
            whole.min(room).min(150.)
        } else {
            ICON
        };
        // The number says more than the sign of a branch, which it can open too.
        let alone = chip > 0. && branch + 2. + chip > spare;
        if alone && chip > spare {
            return Some((row().child(self.branch_button(i, ICON, cx)?), ICON));
        }
        let mut strip = row().flex_shrink_0().gap(px(2.));
        let mut width = 0.;
        if !alone {
            strip = strip.child(self.branch_button(i, branch, cx)?);
            width = branch
        }
        if let Some(count) = count {
            strip = strip.child(self.count_button(i, count, tree, cx));
            width += chip + if alone { 0. } else { 2. }
        }
        Some((strip, width))
    }
    fn count_button(&self, i: usize, count: String, tree: &Tree, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let p = &self.panes[i];
        let on = p.only_changes();
        let ink = if on { t.on_accent } else { t.accent_text };
        let (hover, says) = (t.hover, told(tree, p.path()));
        let root = tree.root.clone();
        let has_staged = tree.has_staged;
        let has_unstaged = tree.changes.iter().any(|c| c.is_unstaged());
        row()
            .id(("changes", i))
            .role(Role::Button)
            .aria_label(format!("{says}. {}", tr(ONLY)))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .h(px(18.))
            .px(px(6.))
            .gap(px(4.))
            .flex_shrink_0()
            .whitespace_nowrap()
            .rounded(theme::pill())
            .text_color(ink)
            .when(on, |d| d.bg(t.accent_fill))
            .when(!on, |d| d.hover(move |s| s.bg(hover)))
            .child(symbol(ui::UNCOMMITTED, 10., ink))
            .child(count)
            .tooltip(tip(format!(
                "{says}\n{}",
                tr(if on { "Show Everything" } else { ONLY })
            )))
            .on_click(cx.listener(move |app, _, w, cx| {
                app.activate(i, cx);
                app.run(ONLY, w, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.activate(i, cx);
                    let mut m = context::Choices::default();
                    m.line(
                        tr(ONLY),
                        true,
                        Some(on),
                        None,
                        |a, w, cx| a.run(ONLY, w, cx),
                    );
                    let r = root.clone();
                    m.add(tr("View Changes in Inspector"), move |a, w, cx| {
                        a.open_inspector_tab(i, r, ProjectTab::Changes, w, cx);
                    });
                    m.rule();
                    if has_unstaged {
                        let r = root.clone();
                        m.add(tr("Stage All"), move |a, w, cx| a.stage_all_now(r, true, w, cx));
                    }
                    if has_staged {
                        let r = root.clone();
                        m.add(tr("Unstage All"), move |a, w, cx| {
                            a.stage_all_now(r, false, w, cx)
                        });
                        let r = root.clone();
                        m.add(tr("Commit Staged…"), move |a, w, cx| {
                            a.target_tree(&r);
                            a.tree_action("Commit Staged", w, cx);
                        });
                    }
                    m.open(w, cx);
                }),
            )
    }
    /// Files that are gone have no row to say so.
    pub fn gone_from(&self, i: usize, folder: &Path) -> Option<String> {
        if !self.panes[i].only_changes() {
            return None;
        }
        match self.projects.index.at(folder)?.1.tally(folder).gone {
            0 => None,
            1 => Some(tr("1 deleted")),
            n => Some(trf("%d deleted", &[&n])),
        }
    }
    pub fn read_contents(&mut self, on: bool, cx: &mut Cx) {
        self.configure(cx, |p| p.contents = on)
    }
}
/// The branch, and how far it is from the one on the server.
pub fn title(tree: &Tree) -> String {
    format!("{}  {}", tree.branch, tree.standing())
        .trim_end()
        .to_owned()
}
/// "3", or "1/3" where only some of them are in this folder.
fn count(tree: &Tree, folder: &Path) -> Option<String> {
    let all = tree.changes.len();
    // In a folder that Git does not know everything is one change.
    let here = match tree.tally(folder).all {
        0 if tree.mark(folder) == Some("?") => 1,
        n => n,
    };
    match all {
        0 => None,
        _ if here == all => Some(all.to_string()),
        _ => Some(format!("{here}/{all}")),
    }
}
fn told(tree: &Tree, folder: &Path) -> String {
    let all = tree.changes.len();
    let whole = match all {
        1 => tr("1 change without a commit"),
        n => trf("%d changes without a commit", &[&n]),
    };
    match tree.tally(folder).all {
        here if here == all || tree.mark(folder) == Some("?") => whole,
        here => format!("{whole}\n{}", trf("%d in this folder", &[&here])),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Fixture, inspect, run};
    use super::*;
    use found_core::listing::{self, Hidden};

    fn index(root: &Path) -> Arc<Index> {
        let mut index = Index {
            repos: vec![Arc::new(inspect(root))],
            ..Default::default()
        };
        index.reindex();
        Arc::new(index)
    }
    /// Two folders with changes of every sort, and one without any.
    fn busy(f: &Fixture) -> PathBuf {
        let root = f.init();
        for file in [
            "src/ui/a.rs",
            "src/b.rs",
            "docs/c.md",
            "docs/d.md",
            "calm/e",
        ] {
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::write(root.join(file), "one\ntwo\n").unwrap()
        }
        run(&root, &["add", "."]);
        run(&root, &["commit", "-q", "-m", "more"]);
        fs::write(root.join("src/ui/a.rs"), "one\n2\n").unwrap();
        fs::remove_file(root.join("docs/c.md")).unwrap();
        fs::create_dir_all(root.join("new/deep")).unwrap();
        fs::write(root.join("new/deep/f"), "x").unwrap();
        fs::write(root.join(".env"), "x").unwrap();
        root
    }
    fn rows(index: &Arc<Index>, folder: &Path) -> Vec<String> {
        let order = settings::Options::default().order();
        let mut rows = listing::list_with_hidden(folder, Hidden::All, order).unwrap();
        index.changed().keep(&mut rows);
        rows.into_iter().map(|e| e.name.to_string()).collect()
    }

    #[::core::prelude::v1::test]
    fn only_changes_and_what_leads_to_them_are_kept() {
        let f = Fixture::new();
        let root = busy(&f);
        let index = index(&root);
        assert_eq!(rows(&index, &root), ["docs", "new", "src"]);
        assert_eq!(rows(&index, &root.join("src")), ["ui"]);
        assert_eq!(rows(&index, &root.join("src/ui")), ["a.rs"]);
        assert!(rows(&index, &root.join("docs")).is_empty());
        assert!(rows(&index, &root.join("calm")).is_empty());
        // Git names the folder and not what is in it.
        assert_eq!(rows(&index, &root.join("new")), ["deep"]);
        assert_eq!(rows(&index, &root.join("new/deep")), ["f"]);
        // From outside, the way to a checkout with changes.
        assert_eq!(rows(&index, &f.0), ["checkout"]);
    }
    #[::core::prelude::v1::test]
    fn folders_know_how_much_changed_in_them() {
        let f = Fixture::new();
        let root = busy(&f);
        let index = index(&root);
        let tree = index.at(&root).unwrap().1;
        let tally = |folder: &str| {
            let tally = tree.tally(&root.join(folder));
            (tally.all, tally.gone)
        };
        assert_eq!(tally(""), (3, 1));
        assert_eq!((tally("src"), tally("src/ui")), ((1, 0), (1, 0)));
        assert_eq!((tally("docs"), tally("calm")), ((1, 1), (0, 0)));
        let shown = |folder: &str| count(tree, &root.join(folder)).unwrap();
        assert_eq!((shown(""), shown("src")), ("3".into(), "1/3".into()));
        assert_eq!(
            (shown("calm"), shown("new/deep")),
            ("0/3".into(), "1/3".into())
        );
        let mark = |file: &str| tree.mark(&root.join(file));
        assert_eq!((mark("src"), mark("src/b.rs")), (Some("●"), None));
        assert_eq!((mark("new"), mark("new/deep/f")), (Some("?"), Some("?")));
        assert_eq!((mark(".env"), mark("calm")), (Some("!"), None));
        // The checkout itself, seen from the folder it is in.
        let entry = Entry::read(root.clone()).unwrap();
        assert_eq!(index.row_decoration(&entry, &f.0), (false, Some("●")));
        run(&root, &["add", "-A"]);
        run(&root, &["commit", "-q", "-m", "all"]);
        let index = self::index(&root);
        assert_eq!(index.row_decoration(&entry, &f.0), (false, None));
        assert_eq!(count(index.at(&root).unwrap().1, &root), None);
    }
    #[::core::prelude::v1::test]
    fn a_rename_counts_once_where_both_names_are() {
        let f = Fixture::new();
        let root = busy(&f);
        run(&root, &["add", "-A"]);
        run(&root, &["commit", "-q", "-m", "all"]);
        run(&root, &["mv", "src/b.rs", "calm/b.rs"]);
        let index = index(&root);
        let tree = index.at(&root).unwrap().1;
        let all = |folder: &str| tree.tally(&root.join(folder));
        let one = git::Tally { all: 1, gone: 0 };
        assert_eq!([all(""), all("src"), all("calm")], [one; 3]);
    }
    #[::core::prelude::v1::test]
    fn lists_open_what_has_changes_and_leave_closed_what_was_closed() {
        let f = Fixture::new();
        let root = busy(&f);
        let index = index(&root);
        let mut p = Pane::new(root.clone());
        p.expanded.insert(root.join("calm"));
        p.only = Some(Only {
            root: root.clone(),
            at: root.clone(),
            before: p.expanded.clone(),
            ..Default::default()
        });
        assert!(p.only_changes() && !p.is_whole());
        p.changes_to_keep(&index, true).unwrap();
        for folder in ["src", "src/ui", "docs"] {
            assert!(p.expanded.contains(&root.join(folder)), "{folder}")
        }
        p.expanded.remove(&root.join("src"));
        p.changes_to_keep(&index, true).unwrap();
        assert!(!p.expanded.contains(&root.join("src")));
        p.show_all();
        assert_eq!(p.expanded, HashSet::from([root.join("calm")]));
        // Out of the checkout it ends by itself.
        p.only = Some(Only {
            root: root.clone(),
            ..Default::default()
        });
        p.history.path = f.0.clone();
        assert!(!p.only_changes());
        assert!(p.changes_to_keep(&index, true).is_none() && p.only.is_none());
    }
    #[::core::prelude::v1::test]
    fn the_same_answer_again_changes_nothing() {
        let f = Fixture::new();
        let root = busy(&f);
        let (a, b) = (index(&root), index(&root));
        assert!(a.agrees(&b, &root) && a.agrees(&b, &f.0));
        fs::write(root.join("calm/e"), "other\n").unwrap();
        let c = index(&root);
        assert!(!a.agrees(&c, &root) && !c.agrees(&a, &f.0));
        assert!(a.agrees(&c, Path::new("/elsewhere")));
    }
    #[::core::prelude::v1::test]
    fn what_git_does_elsewhere_is_noticed() {
        let f = Fixture::new();
        let root = busy(&f);
        run(&root, &["switch", "-q", "-c", "work/one"]);
        let linked = f.0.join("linked");
        git::add(&root, "work/two", Some("HEAD"), &linked).unwrap();
        for (tree, branch) in [(&root, "work/one"), (&linked, "work/two")] {
            fs::write(tree.join("calm/e"), branch).unwrap();
            for step in [&["add", "calm/e"][..], &["commit", "-q", "-m", "x"]] {
                let all = written(tree, branch);
                let (watch, _stop) = Watch::new(&all[0], all[1..].to_vec()).unwrap();
                run(tree, step);
                let (tx, rx) = mpsc::channel();
                let news = watch.wait();
                std::thread::spawn(move || tx.send(news.recv_blocking().is_ok()));
                assert_eq!(
                    rx.recv_timeout(Duration::from_secs(5)),
                    Ok(true),
                    "{step:?}"
                );
            }
            // Asking how things are must not count, or it would never end.
            std::thread::sleep(Duration::from_millis(50));
            let all = written(tree, branch);
            let (watch, _stop) = Watch::new(&all[0], all[1..].to_vec()).unwrap();
            inspect(tree);
            let news = watch.wait();
            std::thread::sleep(Duration::from_millis(300));
            assert!(news.try_recv().is_err());
        }
    }
    #[::core::prelude::v1::test]
    fn only_files_with_another_version_have_a_diff() {
        let f = Fixture::new();
        let root = busy(&f);
        let index = index(&root);
        let read = |file: &str| index.edit(&root.join(file)).and_then(|e| e.read());
        let diff = read("src/ui/a.rs").unwrap();
        assert!(diff.contains("-two\n+2\n"), "{diff}");
        for file in ["src/b.rs", "new/deep/f", ".env", "src", "new"] {
            assert!(read(file).is_none(), "{file}")
        }
    }
    #[::core::prelude::v1::test]
    fn a_look_runs_no_filter_of_the_repository() {
        let f = Fixture::new();
        let root = busy(&f);
        let ran = f.0.join("ran");
        let tool = format!("touch '{}'; cat", ran.display());
        for name in ["one", "a=b"] {
            run(&root, &["config", &format!("filter.{name}.clean"), &tool]);
            run(
                &root,
                &["config", &format!("filter.{name}.required"), "true"],
            );
        }
        let rules = "src/** filter=one\ncalm/** filter=a=b\n";
        fs::write(root.join(".git/info/attributes"), rules).unwrap();
        fs::write(root.join("calm/e"), "one\n2\n").unwrap();
        let index = index(&root);
        for file in ["src/ui/a.rs", "calm/e"] {
            let diff = index.edit(&root.join(file)).unwrap().read().unwrap();
            assert!(diff.contains("-two\n+2\n"), "{diff}")
        }
        assert!(!ran.exists());
        // It would have been, without care.
        run(&root, &["diff", "--", "src/ui/a.rs"]);
        assert!(ran.exists());
    }
    #[::core::prelude::v1::test]
    fn a_submodule_is_told_about_without_running_its_tools() {
        let f = Fixture::new();
        let root = f.init();
        let inner = f.0.join("inner");
        run(&f.0, &["clone", "-q", "checkout", "inner"]);
        let local = "protocol.file.allow=always";
        let add = ["-c", local, "submodule", "--quiet", "add"];
        run(
            &root,
            &[&add[..], &[inner.to_str().unwrap(), "part"]].concat(),
        );
        run(&root, &["commit", "-q", "-m", "part"]);
        let part = root.join("part");
        for pair in [
            ["user.email", "test@example.invalid"],
            ["user.name", "Test"],
        ] {
            run(&part, &["config", pair[0], pair[1]]);
        }
        fs::write(part.join("hello world"), "after\n").unwrap();
        run(&part, &["commit", "-q", "-a", "-m", "on", "--no-gpg-sign"]);
        let ran = f.0.join("ran");
        let tool = format!("touch '{}'; true", ran.display());
        run(&part, &["config", "diff.external", &tool]);
        run(&root, &["config", "diff.submodule", "diff"]);
        let index = index(&root);
        let diff = index.edit(&part).unwrap().read().unwrap();
        assert!(diff.contains("+Subproject commit"), "{diff}");
        assert!(!ran.exists());
    }
    /// A folder with very many files and a checkout with very many changes.
    #[::core::prelude::v1::test]
    fn large_folders_stay_quick() {
        let mut raw = vec![];
        for n in 0..5_000 {
            let line = format!(
                "1 .M N... 100644 100644 100644 a b src/d{}/f{n}.rs\0",
                n % 50
            );
            raw.extend(line.into_bytes())
        }
        let mut tree = Tree::default();
        tree.root = "/repo".into();
        git::changes(&mut tree, &raw);
        let repo = Repo {
            id: "/repo/.git".into(),
            icon: None,
            refs: 0,
            trees: vec![tree],
            branches: vec![],
            remote: None,
            language: "",
            inspected: Instant::now(),
        };
        let mut index = Index {
            repos: vec![Arc::new(repo)],
            ..Default::default()
        };
        index.reindex();
        let index = Arc::new(index);
        let changed = index.changed();
        let start = Instant::now();
        let ask = |folder: &str| {
            let files = (0..100_000).map(|n| format!("{folder}/d1/f{n}.rs"));
            files
                .filter(|f| changed.says(Path::new(f)).is_some())
                .count()
        };
        assert_eq!((ask("/repo/src"), ask("/other/src")), (100, 0));
        // Far more than it takes, also without optimizations.
        let took = start.elapsed();
        assert!(took.as_secs() < 5, "{took:?}");
        assert_eq!(
            index.repos[0].trees[0].tally(Path::new("/repo/src")).all,
            5_000
        );
    }
}
