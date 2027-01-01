//! Bringing another branch into the one that is checked out. What it would do
//! is known before it happens, from a merge that Git makes without touching the
//! files. Nothing here forces anything, throws away work or pushes: when Git
//! could write over something that no commit has, it is not even asked to.
mod sheet;
use super::*;
use git::{Careful, Change, Result, command, output, passive};
use locale::trf;
use std::{collections::BTreeSet, ffi::OsStr, io::Read, os::unix::ffi::OsStrExt};
pub use sheet::{PANEL, State, SYMBOL, Wanted, runs};

/// A branch to take from, on this Mac or as it was at the last fetch.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Source {
    pub name: String,
    pub remote: bool,
}
impl Source {
    fn full(&self) -> String {
        let place = if self.remote { "remotes" } else { "heads" };
        format!("refs/{place}/{}", self.name)
    }
    /// As Git would write it by itself.
    fn message(&self, target: &str) -> String {
        let kind = if self.remote {
            "remote-tracking branch"
        } else {
            "branch"
        };
        let into = match target {
            "main" | "master" => String::new(),
            other => format!(" into {other}"),
        };
        format!("Merge {kind} '{}'{into}", self.name)
    }
}
/// What stands in the way, and in which files.
#[derive(Clone, PartialEq, Debug)]
pub struct Blocked {
    pub why: String,
    pub files: Vec<PathBuf>,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Preview {
    pub source: Source,
    /// The branch that changes, and where both of them are.
    pub target: String,
    pub head: String,
    pub tip: String,
    pub commits: usize,
    pub files: usize,
    /// The branch has nothing of its own and only moves on.
    pub forward: bool,
    /// None where Git is too old to say.
    pub conflicts: Option<Vec<PathBuf>>,
    pub blocked: Option<Blocked>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Outcome {
    Merged,
    Conflicts,
}

fn line(raw: Vec<u8>) -> String {
    String::from_utf8_lossy(&raw).trim().to_owned()
}
fn file(raw: &[u8]) -> PathBuf {
    OsStr::from_bytes(raw).into()
}
fn fields(raw: &[u8]) -> impl Iterator<Item = &[u8]> {
    raw.split(|&b| b == 0).filter(|f| !f.is_empty())
}
/// What someone began in this checkout and did not finish, whoever began it.
/// For a merge also what is being merged.
pub(super) fn under_way(root: &Path) -> (Option<&'static str>, Option<String>) {
    let git = git::own_dir(root);
    let doing = clean::unfinished(&git);
    // Git itself looks for this one first.
    let Ok(heads) = fs::read_to_string(git.join("MERGE_HEAD")) else {
        return (doing, None);
    };
    let said = fs::read_to_string(git.join("MERGE_MSG")).unwrap_or_default();
    (Some("Merge"), Some(named_in(&said, &heads)))
}
/// The branch a message of Git is about, or else the commit.
fn named_in(message: &str, heads: &str) -> String {
    let first = message.lines().next().unwrap_or_default();
    let quoted = first
        .starts_with("Merge ")
        .then(|| first.split('\'').nth(1))
        .flatten()
        .filter(|name| !name.is_empty());
    match quoted {
        Some(name) => name.to_owned(),
        None => heads.trim().chars().take(8).collect(),
    }
}

/// The branches there are to take from, the newest first.
pub fn sources(root: &Path) -> Result<Vec<Source>> {
    let raw = output(passive(root).args([
        "for-each-ref",
        "--sort=-committerdate",
        "--format=%(refname)%00%(symref)%00",
        "refs/heads",
        "refs/remotes",
    ]))?;
    let text = String::from_utf8_lossy(&raw);
    Ok(text
        .lines()
        .filter_map(|line| {
            let (name, link) = line.split_once('\0')?;
            // The remote's own name for its first branch.
            if link != "\0" {
                return None;
            }
            let (name, remote) = match name.strip_prefix("refs/heads/") {
                Some(name) => (name, false),
                None => (name.strip_prefix("refs/remotes/")?, true),
            };
            Some(Source {
                name: name.into(),
                remote,
            })
        })
        .collect())
}

/// The files that are other ones in two commits or trees.
fn between(root: &Path, from: &str, to: &str) -> Result<BTreeSet<PathBuf>> {
    let mut cmd = passive(root);
    cmd.args(["diff-tree", "-r", "-z", "--name-only", "--no-renames", from, to]);
    Ok(fields(&output(&mut cmd)?).map(file).collect())
}
/// The merge as Git would do it, made of objects alone: the tree that comes out,
/// and what is in conflict in it. None where Git can't do that yet.
fn rehearse(root: &Path, head: &str, tip: &str) -> Result<Option<(String, Vec<PathBuf>)>> {
    let mut cmd = Careful::load(root, false)?.command(root);
    cmd.args(["merge-tree", "--write-tree", "-z", "--name-only", "--no-messages"]);
    let out = cmd
        .args([head, tip])
        .output()
        .map_err(|e| format!("Git • {e}"))?;
    // Conflicts are not an error, and end with 1.
    if !matches!(out.status.code(), Some(0 | 1)) {
        return Ok(None);
    }
    let mut all = fields(&out.stdout);
    let tree = String::from_utf8_lossy(all.next().unwrap_or_default()).into_owned();
    if tree.len() < 40 || !tree.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    let files: BTreeSet<_> = all.map(file).collect();
    Ok(Some((tree, files.into_iter().collect())))
}

/// All that Git has in its index, and those it was told not to look at.
fn tracked(root: &Path) -> Result<(HashSet<PathBuf>, HashSet<PathBuf>)> {
    let raw = output(passive(root).args(["ls-files", "-v", "-z"]))?;
    let (mut all, mut unseen) = (HashSet::new(), HashSet::new());
    for entry in fields(&raw) {
        let [flag, b' ', name @ ..] = entry else {
            continue;
        };
        if flag.is_ascii_lowercase() || *flag == b'S' {
            unseen.insert(file(name));
        }
        all.insert(file(name));
    }
    Ok((all, unseen))
}
/// Whether a merge that changes these files would write over what no commit
/// has. Git refuses most of this too, but it takes ignored files for worthless.
fn in_the_way(root: &Path, touched: &BTreeSet<PathBuf>, forward: bool) -> Result<Option<Blocked>> {
    let blocked = |why: &str, files: Vec<PathBuf>| {
        (!files.is_empty()).then(|| Blocked {
            why: tr(why),
            files,
        })
    };
    let mut cmd = git::careful(root)?;
    cmd.args(["status", "--porcelain=v2", "-z", "--untracked-files=no"]);
    let mut now = Tree::default();
    git::changes(&mut now, &output(cmd.arg("--ignore-submodules=dirty"))?);
    if now.changes.iter().any(Change::is_unmerged) {
        return Err(tr("This checkout still has files with conflicts."));
    }
    let names = |c: &Change| std::iter::once(c.file.clone()).chain(c.from.clone());
    let changed = now.changes.iter().flat_map(names);
    let changed: Vec<_> = changed.filter(|f| touched.contains(f)).collect();
    if let Some(blocked) = blocked(
        "Changes that are not committed would be overwritten. Commit them first.",
        changed,
    ) {
        return Ok(Some(blocked));
    }
    let staged = now.changes.iter().filter(|c| !c.code.starts_with('.'));
    let staged: Vec<_> = staged.map(|c| c.file.clone()).collect();
    if !forward
        && let Some(blocked) = blocked(
            "Git can’t merge while there are staged changes. Commit or unstage them first.",
            staged,
        )
    {
        return Ok(Some(blocked));
    }
    let (known, unseen) = tracked(root)?;
    let there = |f: &Path| root.join(f).symlink_metadata().ok();
    let hidden: Vec<_> = touched
        .iter()
        .filter(|f| unseen.contains(*f) && there(f).is_some())
        .cloned()
        .collect();
    if let Some(blocked) = blocked(
        "Git was told not to look at changes in these files, and would overwrite them.",
        hidden,
    ) {
        return Ok(Some(blocked));
    }
    // On a Mac "Readme" and "README" are one file.
    let folded: HashSet<_> = known.iter().map(|f| fold(f)).collect();
    let mut loose = BTreeSet::new();
    for new in touched.iter().filter(|f| !folded.contains(&fold(f))) {
        if there(new).is_some() {
            loose.insert(new.clone());
            continue;
        }
        // A file can also be where a folder has to be.
        for above in new.ancestors().skip(1).filter(|p| p.parent().is_some()) {
            if there(above).is_some_and(|m| !m.is_dir()) && !folded.contains(&fold(above)) {
                loose.insert(above.to_owned());
            }
        }
    }
    Ok(blocked(
        "These files are not in Git here and would be overwritten. Move them first.",
        loose.into_iter().collect(),
    ))
}
fn fold(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// What merging would do, or why it can't be done.
pub fn preview(root: &Path, id: &Path, source: &Source) -> Result<Preview> {
    git::validate(root, id)?;
    let trees = git::list_worktrees(root)?;
    let tree = trees
        .iter()
        .find(|t| t.root == root && !t.bare)
        .ok_or_else(|| tr("Worktree registration changed"))?;
    match under_way(root).0 {
        Some("Merge") => return Err(tr("A merge is already in progress in this checkout.")),
        Some(what) => {
            return Err(trf(
                "A %@ is in progress in this checkout. Finish it or stop it first.",
                &[&tr(what).to_lowercase()],
            ));
        }
        None => {}
    }
    if tree.detached {
        return Err(tr(
            "No branch is checked out here, so there is nothing to merge into. Switch to a branch first.",
        ));
    }
    if !source.remote && source.name == tree.branch {
        return Err(tr("Choose another branch than the one that is checked out."));
    }
    let commit = |name: &str| {
        let mut cmd = passive(root);
        cmd.args(["rev-parse", "--verify", "--quiet", "--end-of-options"]);
        output(cmd.arg(format!("{name}^{{commit}}"))).map(line)
    };
    let head = commit("HEAD").map_err(|_| tr("There are no commits here yet."))?;
    let tip = commit(&source.full())
        .map_err(|_| trf("The branch “%@” is not there anymore.", &[&source.name]))?;
    // Git says "no" to this with an error that has no words.
    let mut cmd = passive(root);
    let base = output(cmd.args(["merge-base", &head, &tip]))
        .map(line)
        .map_err(|e| match e.is_empty() {
            true => trf(
                "“%1$@” and “%2$@” have no commit in common.",
                &[&source.name, &tree.branch],
            ),
            false => e,
        })?;
    if base == tip {
        return Err(trf(
            "“%1$@” already has everything from “%2$@”.",
            &[&tree.branch, &source.name],
        ));
    }
    let forward = base == head;
    let count = output(passive(root).args(["rev-list", "--count", &format!("{head}..{tip}")]))?;
    let rehearsed = if forward {
        Some((tip.clone(), vec![]))
    } else {
        rehearse(root, &head, &tip)?
    };
    let touched = match &rehearsed {
        Some((after, conflicts)) => {
            let mut all = between(root, &head, after)?;
            all.extend(conflicts.iter().cloned());
            all
        }
        None => between(root, &base, &tip)?,
    };
    Ok(Preview {
        source: source.clone(),
        target: tree.branch.clone(),
        commits: line(count).parse().unwrap_or_default(),
        files: touched.len(),
        forward,
        conflicts: rehearsed.map(|(_, files)| files),
        blocked: in_the_way(root, &touched, forward)?,
        head,
        tip,
    })
}

/// Do what was shown, and only that.
pub fn merge(root: &Path, id: &Path, shown: &Preview) -> Result<Outcome> {
    let now = preview(root, id, &shown.source)?;
    if (&now.target, &now.head, &now.tip) != (&shown.target, &shown.head, &shown.tip) {
        return Err(tr("One of the branches changed meanwhile. Look at it again."));
    }
    if let Some(Blocked { why, files }) = now.blocked {
        let files: Vec<_> = files.iter().take(5).map(|f| f.display().to_string()).collect();
        return Err(format!("{why}\n{}", files.join("\n")));
    }
    let mut cmd = command(root);
    // What someone has in their settings must not make another thing of it.
    cmd.args([
        "merge",
        if now.forward { "--ff-only" } else { "--ff" },
        "--no-edit",
        "--commit",
        "--no-squash",
        "--no-autostash",
    ]);
    cmd.args(["--no-overwrite-ignore", "-m", &now.source.message(&now.target)]);
    match output(cmd.args(["--", &now.tip])) {
        Ok(_) => Ok(Outcome::Merged),
        Err(_) if heads(root).is_some() && !unmerged(root)?.is_empty() => Ok(Outcome::Conflicts),
        Err(e) => Err(e),
    }
}

/// What is being merged into this checkout.
fn heads(root: &Path) -> Option<Vec<String>> {
    let all = fs::read_to_string(git::own_dir(root).join("MERGE_HEAD")).ok()?;
    Some(all.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect())
}

/// How far a file with a conflict is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Standing {
    /// So many places still have both versions in them.
    Marked(usize),
    /// Somebody combined it.
    Ready,
    /// Nothing in the file tells whether it is as it should be.
    Asks,
}
/// What each side did to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sides {
    BothChanged,
    BothAdded,
    DeletedThere,
    DeletedHere,
    Moved,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Conflict {
    pub file: PathBuf,
    pub sides: Sides,
    pub standing: Standing,
    /// Whether there is a file to look at.
    pub there: bool,
}
/// By file, what the index has of its base, of here and of there.
type Stages = std::collections::BTreeMap<PathBuf, [Option<String>; 3]>;
fn unmerged(root: &Path) -> Result<Stages> {
    let raw = output(passive(root).args(["ls-files", "-u", "-z"]))?;
    let mut all = Stages::new();
    for entry in fields(&raw) {
        let Some(tab) = entry.iter().position(|&b| b == b'\t') else {
            continue;
        };
        let about = String::from_utf8_lossy(&entry[..tab]).into_owned();
        let mut about = about.split(' ').skip(1);
        if let (Some(hash), Some(Ok(n @ 1..=3))) = (about.next(), about.next().map(str::parse::<usize>)) {
            all.entry(file(&entry[tab + 1..])).or_default()[n - 1] = Some(hash.to_owned());
        }
    }
    Ok(all)
}
/// How many places Git left both versions in. None for what is not text, or too
/// much of it.
fn marks(path: &Path) -> Option<usize> {
    const MOST: u64 = 16 << 20;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MOST {
        return None;
    }
    let mut data = vec![];
    let open = fs::File::open(path).ok()?;
    open.take(MOST).read_to_end(&mut data).ok()?;
    if data.contains(&0) {
        return None;
    }
    let is = |line: &[u8], mark: &[u8]| {
        line.strip_prefix(mark)
            .is_some_and(|rest| matches!(rest.first(), None | Some(b' ' | b'\r')))
    };
    let count = |mark: &[u8]| data.split(|&b| b == b'\n').filter(|l| is(l, mark)).count();
    // Someone may have taken out only one of the markers (including diff3 base).
    Some(count(b"<<<<<<<").max(count(b"|||||||")).max(count(b">>>>>>>")))
}
/// The files with conflicts of a merge, or nothing if there is none going on.
pub fn conflicts(root: &Path) -> Result<Option<Vec<Conflict>>> {
    if heads(root).is_none() {
        return Ok(None);
    }
    let careful = Careful::load(root, false)?;
    let mut all = vec![];
    for (name, stages) in unmerged(root)? {
        let sides = match &stages {
            [Some(_), Some(_), Some(_)] => Sides::BothChanged,
            [None, Some(_), Some(_)] => Sides::BothAdded,
            [Some(_), Some(_), None] => Sides::DeletedThere,
            [Some(_), None, Some(_)] => Sides::DeletedHere,
            _ => Sides::Moved,
        };
        let standing = match marks(&root.join(&name)) {
            Some(n @ 1..) => Standing::Marked(n),
            // Just as it was here: nobody touched it, or that is the answer.
            Some(0) if matches!(sides, Sides::BothChanged | Sides::BothAdded) => {
                let mut cmd = careful.command(root);
                let now = output(cmd.args(["hash-object", "--"]).arg(&name)).map(line).ok();
                match now.is_some() && now != stages[1] {
                    true => Standing::Ready,
                    false => Standing::Asks,
                }
            }
            _ => Standing::Asks,
        };
        all.push(Conflict {
            there: root.join(&name).symlink_metadata().is_ok(),
            file: name,
            sides,
            standing,
        })
    }
    Ok(Some(all))
}
/// Whether `name` (relative to `root`) is covered by `path` (relative or absolute).
fn covers(root: &Path, name: &Path, path: &Path) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path);
    if rel.as_os_str().is_empty() || rel == Path::new(".") {
        return true;
    }
    name.starts_with(rel)
}
/// Whether any of these, or what is in them, still has both versions in it.
fn refuse_marks(root: &Path, files: &[PathBuf]) -> Result<()> {
    for name in unmerged(root)?.into_keys() {
        if files.iter().any(|f| covers(root, &name, f))
            && marks(&root.join(&name)).unwrap_or(0) > 0
        {
            return Err(trf(
                "“%@” still has conflict marks. Edit it first.",
                &[&name.display()],
            ));
        }
    }
    Ok(())
}
/// Staging says to Git that a conflict is resolved, and unstaging forgets that
/// there was one, with what came from the other side.
pub(super) fn refuse_conflicts(root: &Path, files: &[PathBuf], stage: bool) -> Result<()> {
    if stage && heads(root).is_none() {
        return refuse_marks(root, files);
    }
    for name in unmerged(root)?.into_keys() {
        if files.iter().any(|f| covers(root, &name, f)) {
            return Err(trf(
                "“%@” has a conflict. Resolve it in Merge Branch first.",
                &[&name.display()],
            ));
        }
    }
    Ok(())
}
/// Someone says that a file is as it should be, there or not.
pub fn resolve(root: &Path, id: &Path, name: &Path) -> Result<()> {
    git::validate(root, id)?;
    if !unmerged(root)?.contains_key(name) {
        return Ok(());
    }
    let file = [name.to_owned()];
    refuse_marks(root, &file)?;
    git::stage(root, &file, true)
}
/// Commit a merge whose conflicts are gone.
pub fn finish(root: &Path, id: &Path) -> Result<()> {
    git::validate(root, id)?;
    let all = conflicts(root)?.ok_or_else(|| tr("There is no merge to finish here."))?;
    if let Some(left) = all.iter().find(|c| c.standing != Standing::Ready) {
        return Err(match left.standing {
            Standing::Marked(_) => trf(
                "“%@” still has conflict marks. Edit it first.",
                &[&left.file.display()],
            ),
            _ => trf(
                "“%@” has to be marked as resolved first.",
                &[&left.file.display()],
            ),
        });
    }
    let files: Vec<_> = all.into_iter().map(|c| c.file).collect();
    if !files.is_empty() {
        git::stage(root, &files, true)?
    }
    // Without the lines about conflicts that Git put in its message.
    output(command(root).args(["commit", "--no-edit", "--cleanup=strip"]))?;
    Ok(())
}
/// Back to how it was before the merge. Only what the merge itself brought is
/// thrown away, and what was done to combine it.
pub fn abort(root: &Path, id: &Path) -> Result<()> {
    git::validate(root, id)?;
    let heads = heads(root).ok_or_else(|| tr("There is no merge to stop here."))?;
    let mut own = BTreeSet::new();
    for tip in &heads {
        let base = output(passive(root).args(["merge-base", "HEAD", tip]))
            .map(line)
            .unwrap_or_else(|_| "HEAD".into());
        own.extend(between(root, &base, tip)?);
        if let Some((after, files)) = rehearse(root, "HEAD", tip)? {
            own.extend(between(root, "HEAD", &after)?);
            own.extend(files)
        }
    }
    own.extend(unmerged(root)?.into_keys());
    // Git would take these along, although they came later.
    let mut cmd = git::careful(root)?;
    cmd.args(["diff", "--cached", "--name-only", "-z", "--no-renames", "--no-ext-diff", "HEAD"]);
    if let Some(other) = fields(&output(&mut cmd)?).map(file).find(|f| !own.contains(f)) {
        return Err(trf(
            "“%@” was staged and is not part of the merge. It would be lost. Unstage it first.",
            &[&other.display()],
        ));
    }
    output(command(root).args(["merge", "--abort"]))?;
    Ok(())
}

#[cfg(test)]
mod tests;
