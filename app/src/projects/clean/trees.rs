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
        self.own.retain(|_, own| *own != Own::default());
        if *self != before {
            self.agreed = false
        }
    }
    /// Whether these rules match another set, ignoring whether someone agreed.
    pub fn same_policy(&self, other: &Self) -> bool {
        self.on == other.on && self.days == other.days && self.own == other.own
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

/// When it was used last, if its time has come, along with any tree walk done.
pub(super) fn due_with_walk(
    case: &Case,
    visits: &[(PathBuf, u64)],
) -> Kept<(u64, Option<look::Walk>)> {
    let days = case.days.ok_or(Skip::Never)?;
    let git = git::own_dir(&case.root);
    let (last, walk) = look::last_use_in(&case.root, &git, visits, case.seen, true)?;
    if last == 0 {
        return Err(Skip::Doubt(tr("Could not tell when it was used last")));
    }
    // A date from the future is no reason to hurry.
    match now().checked_sub(last) {
        Some(past) if past >= u64::from(days) * 86400 => Ok((last, walk)),
        _ => Err(Skip::Recent(last, days)),
    }
}
/// When it was used last, if its time has come.
#[cfg(test)]
pub fn due(case: &Case, visits: &[(PathBuf, u64)]) -> Kept<u64> {
    due_with_walk(case, visits).map(|(last, _)| last)
}
/// Whether there is nothing in it that would be lost, and which branch and
/// commit it is on. Nothing in here changes anything.
fn spare(
    root: &Path,
    id: &Path,
    world: &World,
    pre_walk: Option<&look::Walk>,
) -> Kept<(Option<String>, String)> {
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
    let worktrees_dir = id.join("worktrees");
    if !is(&worktrees_dir, |m| m.is_dir())
        || git.parent() != Some(&*worktrees_dir.canonicalize().map_err(doubt)?)
    {
        return Err(Skip::Odd);
    }
    if git.join("locked").symlink_metadata().is_ok() {
        return Err(Skip::Kept);
    }
    for lock in ["index.lock", "HEAD.lock", "config.worktree.lock"] {
        if git.join(lock).symlink_metadata().is_ok() {
            return Err(Skip::Locked);
        }
    }
    for lock in ["config.lock", "packed-refs.lock", "shallow.lock"] {
        if id.join(lock).symlink_metadata().is_ok() {
            return Err(Skip::Locked);
        }
    }
    for own in ["config.worktree", "info/sparse-checkout", "info/exclude"] {
        if git.join(own).symlink_metadata().is_ok() {
            return Err(Skip::OwnConfig);
        }
    }
    if let Some(what) = look::unfinished(&git) {
        return Err(Skip::Unfinished(what));
    }
    // A submodule initialized earlier keeps its history under this worktree's
    // git dir and would be destroyed with it.
    if let Some(home) = look::stored_modules(&git.join("modules")).into_iter().next() {
        let name = home.strip_prefix(git.join("modules")).unwrap_or(&home);
        return Err(Skip::HasModule(name.to_owned()));
    }
    for (tag, module, path) in look::tracked(root)? {
        if module {
            let sub = root.join(&path);
            if sub.join(".git").symlink_metadata().is_ok() {
                return Err(Skip::HasModule(path));
            }
            // Git ignores files inside an uninitialized submodule folder and
            // `git worktree remove` deletes them without warning.
            if sub.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                let mut entries = fs::read_dir(&sub).map_err(doubt)?;
                if entries.next().is_some() {
                    return Err(Skip::HasModule(path));
                }
            }
        }
        // Git was told not to look at these, so it would not say so either.
        let out = tag.eq_ignore_ascii_case(&b's');
        if tag.is_ascii_lowercase() && !out || out && root.join(&path).symlink_metadata().is_ok() {
            return Err(Skip::Hidden(path));
        }
    }
    let walked;
    let walk = match pre_walk {
        Some(w) => w,
        None => {
            walked = look::walk(root)?;
            &walked
        }
    };
    if let Some(nested) = walk.nested.first() {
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
/// The branch (which stays) and HEAD commit, if every commit is in a branch or
/// on a remote.
fn history(root: &Path) -> Kept<(Option<String>, String)> {
    let head = ask(root, &["rev-parse", "--verify", "-q", "HEAD^{commit}"])
        .map_err(|_| Skip::NoCommits)?;
    let head = line(&head);
    // These belong to the worktree and would go with it.
    let own = ["refs/worktree", "refs/bisect", "refs/rewritten"];
    let own = ask(root, &[&["for-each-ref", "--format=%(refname)"], &own[..]].concat());
    let own = line(&own.map_err(Skip::Doubt)?).lines().count();
    if own > 0 {
        return Err(Skip::Loose(own));
    }
    let on = ask(root, &["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
    if let Some(branch) = line(&on).strip_prefix("refs/heads/") {
        return Ok((Some(branch.to_owned()), head));
    }
    let left = ["rev-list", "--count", "HEAD", "--not", "--branches", "--remotes"];
    let left: usize = line(&ask(root, &left).map_err(Skip::Doubt)?).parse().map_err(doubt)?;
    match left {
        0 => Ok((None, head)),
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
pub(super) fn judge_with_walk(
    case: &Case,
    last: u64,
    pre_walk: Option<&look::Walk>,
    world: &World,
    using: Option<&UsingSnapshot>,
) -> Kept<Fit> {
    free(&case.root, world, using)?;
    let (branch, _) = spare(&case.root, &case.id, world, pre_walk)?;
    Ok(Fit {
        last,
        size: 0,
        branch,
    })
}
/// Take one away, if everything is still so.
pub fn remove(case: &Case, visits: &[(PathBuf, u64)], world: &World) -> Kept<Fit> {
    let (last, walk) = due_with_walk(case, visits)?;
    take(case, last, walk.as_ref(), world, || due_with_walk(case, visits).map(|(_, w)| w))
}
fn take(
    case: &Case,
    last: u64,
    pre_walk: Option<&look::Walk>,
    world: &World,
    still: impl Fn() -> Kept<Option<look::Walk>>,
) -> Kept<Fit> {
    free(&case.root, world, None)?;
    let (branch, head) = spare(&case.root, &case.id, world, pre_walk)?;
    // That took a while. What matters is how it is now.
    let fresh_walk = still()?;
    if spare(&case.root, &case.id, world, fresh_walk.as_ref())? != (branch.clone(), head) {
        return Err(Skip::Moved);
    }
    look::free(&case.root, world)?;
    let mut cmd = look::calm(
        git::Careful::load(&case.root, false)
            .map_err(Skip::Doubt)?
            .command(&case.id),
    );
    look::run(cmd.args(["worktree", "remove", "--"]).arg(&case.root), look::LOCAL)
        .map_err(Skip::Doubt)?;
    Ok(Fit {
        last,
        size: 0,
        branch,
    })
}
/// The folder again, from the branch that stayed.
pub fn restore(gone: &Removed) -> git::Result<()> {
    let branch = gone.branch.as_deref().unwrap_or_default();
    git::add(&gone.id, branch, None, &gone.root)
}

#[cfg(test)]
mod tests;
