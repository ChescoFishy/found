//! Linked worktrees nobody uses for a while can go too, on their own rules. A
//! branch is never one of the things that go: what is removed is a folder that
//! Git can make again from it. The same caution as for repositories applies,
//! and the last word is `git worktree remove`, which is never forced.
mod flow;
mod sheet;
use super::*;
pub use flow::{QUESTION, Shown, clean_action, review, tick};
#[cfg(feature = "snapshots")]
pub use flow::{pretend, told};
pub use sheet::card;
use look::{Kept, UsingSnapshot, ask, doubt, line};

/// What one project does differently with its worktrees.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub never: bool,
    pub days: Option<u32>,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub on: bool,
    pub days: u32,
    /// Whether someone saw the list these rules lead to, and agreed.
    pub agreed: bool,
    pub own: HashMap<PathBuf, Own>,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            on: false,
            days: 30,
            agreed: false,
            own: HashMap::new(),
        }
    }
}
impl Rules {
    /// After how many days those of a project go. None is never.
    pub fn of(&self, id: &Path) -> Option<u32> {
        let own = self.own.get(id).copied().unwrap_or_default();
        (!own.never).then_some(own.days.unwrap_or(self.days).max(1))
    }
    /// Other rules lead to another list, which someone has to see first.
    pub fn change(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.clone();
        change(self);
        if *self != before {
            self.agreed = false
        }
        self.own.retain(|_, own| *own != Own::default());
    }
}

/// One worktree to look at.
#[derive(Clone, Debug)]
pub struct Case {
    /// The repository it belongs to.
    pub id: PathBuf,
    pub root: PathBuf,
    /// The project and the branch, to talk about it.
    pub title: String,
    pub days: Option<u32>,
    /// When it was seen open last.
    pub seen: u64,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Fit {
    pub last: u64,
    pub size: u64,
    pub branch: Option<String>,
}
#[derive(Clone, PartialEq, Debug)]
pub enum News {
    Fits(Fit),
    Stays(Skip),
}
/// One that was removed, to make it again from its branch.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Removed {
    pub id: PathBuf,
    pub root: PathBuf,
    pub title: String,
    pub branch: Option<String>,
    pub size: u64,
    pub at: u64,
}

/// When it was used last, if its time has come.
pub fn due(case: &Case, visits: &[(PathBuf, u64)]) -> Kept<u64> {
    let days = case.days.ok_or(Skip::Never)?;
    let git = merge::own_dir(&case.root);
    let (last, _) = look::last_use_in(&case.root, &git, visits, case.seen, true)?;
    // A date from the future is no reason to hurry.
    match now().checked_sub(last) {
        Some(past) if past >= u64::from(days) * 86400 => Ok(last),
        _ => Err(Skip::Recent(last, days)),
    }
}
/// Whether there is nothing in it that would be lost, and which branch it is
/// on. Nothing in here changes anything.
pub fn spare(root: &Path, id: &Path, world: &World) -> Kept<Option<String>> {
    if look::is_protected(root, world) {
        return Err(Skip::Protected);
    }
    let is = |path: &Path, kind: fn(&fs::Metadata) -> bool| {
        path.symlink_metadata().is_ok_and(|m| kind(&m))
    };
    if is(&root.join(".git"), |m| m.is_dir()) {
        return Err(Skip::Main);
    }
    if !is(root, |m| m.is_dir()) || !is(&root.join(".git"), |m| m.is_file()) {
        return Err(Skip::Odd);
    }
    git::validate(root, id).map_err(|_| Skip::Odd)?;
    let trees = ask(id, &["worktree", "list", "--porcelain", "-z"]).map_err(Skip::Doubt)?;
    let trees = git::worktrees(&trees);
    match trees.iter().position(|t| t.root == root) {
        None => return Err(Skip::Odd),
        // The first one is where the others come from.
        Some(0) => return Err(Skip::Main),
        Some(n) if trees[n].locked => return Err(Skip::Kept),
        Some(n) if trees[n].missing || trees[n].bare => return Err(Skip::Odd),
        Some(_) => {}
    }
    let git = ask(root, &["rev-parse", "--absolute-git-dir"]).map_err(Skip::Doubt)?;
    let git = look::place(&git).canonicalize().map_err(doubt)?;
    if git.parent() != Some(&*id.join("worktrees")) {
        return Err(Skip::Odd);
    }
    for lock in ["index.lock", "HEAD.lock", "config.worktree.lock"] {
        if git.join(lock).symlink_metadata().is_ok() {
            return Err(Skip::Locked);
        }
    }
    if let Some(what) = look::unfinished(&git) {
        return Err(Skip::Unfinished(what));
    }
    for (tag, module, path) in look::tracked(root)? {
        if module && root.join(&path).join(".git").symlink_metadata().is_ok() {
            return Err(Skip::HasModule(path));
        }
        // Git was told not to look at these, so it would not say so either.
        let out = tag.eq_ignore_ascii_case(&b's');
        if tag.is_ascii_lowercase() && !out || out && root.join(&path).symlink_metadata().is_ok() {
            return Err(Skip::Hidden(path));
        }
    }
    if let Some(nested) = look::walk(root)?.nested.first() {
        let inside = nested.strip_prefix(root).unwrap_or(nested);
        return Err(Skip::Nested(inside.to_owned()));
    }
    let (changed, untracked, ignored) = look::loose(root)?;
    if changed > 0 {
        return Err(Skip::Changed(changed));
    }
    if untracked > 0 {
        return Err(Skip::Untracked(untracked));
    }
    // Git removes ignored files without a word. Only what a tool makes again
    // may go like that.
    let mut keep = vec![];
    for path in &ignored {
        look::gather(root, path, &mut keep)?;
        if let Some(first) = keep.pop() {
            return Err(Skip::Ignored(first));
        }
    }
    history(root)
}
/// The branch, which stays, if every commit is in one or on a remote.
fn history(root: &Path) -> Kept<Option<String>> {
    if ask(root, &["rev-parse", "--verify", "-q", "HEAD^{commit}"]).is_err() {
        return Err(Skip::NoCommits);
    }
    // These belong to the worktree and would go with it.
    let own = ["refs/worktree", "refs/bisect", "refs/rewritten"];
    let own = ask(root, &[&["for-each-ref", "--format=%(refname)"], &own[..]].concat());
    let own = line(&own.map_err(Skip::Doubt)?).lines().count();
    if own > 0 {
        return Err(Skip::Loose(own));
    }
    let on = ask(root, &["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
    if let Some(branch) = line(&on).strip_prefix("refs/heads/") {
        return Ok(Some(branch.to_owned()));
    }
    let left = ["rev-list", "--count", "HEAD", "--not", "--branches", "--remotes"];
    let left: usize = line(&ask(root, &left).map_err(Skip::Doubt)?).parse().map_err(doubt)?;
    match left {
        0 => Ok(None),
        n => Err(Skip::Loose(n)),
    }
}
/// Whether nobody is in it right now.
fn free(root: &Path, world: &World, using: Option<&UsingSnapshot>) -> Kept<()> {
    let Some(using) = using else {
        return look::free(root, world);
    };
    (world.free)(root)?;
    match using {
        Ok(all) => match all.get(root) {
            Some(Some(app)) => Err(Skip::Using(app.clone())),
            Some(None) => Ok(()),
            None => look::free(root, world),
        },
        Err(e) => Err(Skip::Doubt(e.clone())),
    }
}
/// What would happen to one whose time has come. Says nothing of its size.
pub fn judge(case: &Case, last: u64, world: &World, using: Option<&UsingSnapshot>) -> Kept<Fit> {
    free(&case.root, world, using)?;
    let branch = spare(&case.root, &case.id, world)?;
    Ok(Fit {
        last,
        size: 0,
        branch,
    })
}
/// Take one away, if everything is still so.
pub fn remove(case: &Case, visits: &[(PathBuf, u64)], world: &World) -> Kept<Fit> {
    let last = due(case, visits)?;
    take(case, last, world, || due(case, visits).map(drop))
}
fn take(case: &Case, last: u64, world: &World, still: impl Fn() -> Kept<()>) -> Kept<Fit> {
    let fit = judge(case, last, world, None)?;
    // That took a while. What matters is how it is now.
    still()?;
    if spare(&case.root, &case.id, world)? != fit.branch {
        return Err(Skip::Moved);
    }
    look::free(&case.root, world)?;
    git::take_away(&case.root, &case.id).map_err(Skip::Doubt)?;
    Ok(fit)
}
/// The folder again, from the branch that stayed.
pub fn restore(gone: &Removed) -> git::Result<()> {
    let branch = gone.branch.as_deref().unwrap_or_default();
    git::add(&gone.id, branch, None, &gone.root)
}

#[cfg(test)]
mod tests;
