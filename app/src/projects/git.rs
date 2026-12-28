//! Git is the authority for membership, paths and branches. Never parse the
//! human-readable output, or infer a worktree's branch from its folder name.
use super::*;
use std::{ffi::OsString, fs, os::unix::ffi::OsStringExt, process::Command};

pub type Result<T> = std::result::Result<T, String>;

pub fn command(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "color.ui=false",
        ]);
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_PREFIX",
        "GIT_OBJECT_DIRECTORY",
    ] {
        cmd.env_remove(key);
    }
    cmd
}

pub fn output(cmd: &mut Command) -> Result<Vec<u8>> {
    let out = cmd.output().map_err(|e| format!("Git • {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let msg = if out.stderr.is_empty() {
            out.stdout
        } else {
            out.stderr
        };
        Err(String::from_utf8_lossy(&msg)
            .trim()
            .chars()
            .take(1600)
            .collect())
    }
}

/// The same for what happens by itself, just by looking at a folder. A filter
/// is a program that Git runs to compare a file, and its repository can come
/// from anywhere: only those of the person or the Mac count.
pub fn careful(root: &Path) -> Result<Command> {
    let mut cmd = command(root);
    cmd.env("GIT_NO_LAZY_FETCH", "1");
    let args = ["config", "-z", "--show-scope", "--get-regexp", r"^filter\."];
    let raw = match output(command(root).args(args)) {
        Ok(raw) => raw,
        // There are none, which Git calls a failure without a word.
        Err(e) if e.is_empty() => return Ok(cmd),
        Err(e) => return Err(e),
    };
    let mut trusted = HashMap::new();
    let mut named = std::collections::BTreeSet::new();
    let fields: Vec<_> = raw.split(|&b| b == 0).collect();
    for [scope, setting] in fields.as_chunks().0 {
        let mut halves = setting.splitn(2, |&b| b == b'\n');
        let key = halves.next().unwrap_or_default();
        if matches!(*scope, b"system" | b"global") {
            trusted.insert(key, halves.next().unwrap_or(b"true"));
        } else {
            named.insert(key);
        }
    }
    // Not with -c, where a name with "=" in it would be another one.
    let count = std::env::var("GIT_CONFIG_COUNT").ok();
    let first: usize = count.and_then(|n| n.parse().ok()).unwrap_or(0);
    for (n, key) in (first..).zip(&named) {
        let required = key.ends_with(b".required");
        let none: &[u8] = if required { b"false" } else { b"" };
        let value = trusted.get(key).copied().unwrap_or(none);
        cmd.env(format!("GIT_CONFIG_KEY_{n}"), path(key))
            .env(format!("GIT_CONFIG_VALUE_{n}"), path(value));
    }
    cmd.env("GIT_CONFIG_COUNT", (first + named.len()).to_string());
    Ok(cmd)
}

fn path(raw: &[u8]) -> PathBuf {
    OsString::from_vec(raw.to_vec()).into()
}
fn text(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).into_owned()
}

/// How many changes there are below a folder, and how many of those are files
/// that are not there anymore.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Tally {
    pub all: usize,
    pub gone: usize,
}
#[derive(Default, Debug)]
pub struct Tree {
    pub root: PathBuf,
    pub branch: String,
    pub head: String,
    pub locked: bool,
    pub missing: bool,
    pub bare: bool,
    pub detached: bool,
    pub ahead: usize,
    pub behind: usize,
    pub changes: Vec<Change>,
    marks: HashMap<PathBuf, String>,
    /// By folder. The one of the whole tree has no name.
    tallies: HashMap<PathBuf, Tally>,
    pub error: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub code: String,
    pub file: PathBuf,
    pub from: Option<PathBuf>,
}
impl Change {
    /// The last commit has it, but the disk does not.
    pub fn is_gone(&self) -> bool {
        matches!(self.code.as_bytes(), [_, b'D'] | [b'D', b'.'])
    }
}
impl Tree {
    /// Git names a folder it does not know once, for all that is in it.
    pub fn mark(&self, file: &Path) -> Option<&str> {
        if self.marks.is_empty() {
            return None;
        }
        let file = file.strip_prefix(&self.root).ok()?;
        if let Some(mark) = self.marks.get(file) {
            return Some(mark);
        }
        let mut above = file.ancestors().skip(1);
        let mark = above.find_map(|folder| self.marks.get(folder))?;
        (mark == "?").then_some(mark)
    }
    pub fn tally(&self, folder: &Path) -> Tally {
        let known = folder.strip_prefix(&self.root).ok();
        let known = known.and_then(|folder| self.tallies.get(folder));
        known.copied().unwrap_or_default()
    }
    /// Folders that are there with changes in them.
    pub fn folders(&self) -> impl Iterator<Item = &Path> {
        let folders = self.marks.iter().filter(|(_, mark)| *mark == "●");
        folders.map(|(folder, _)| folder.as_path())
    }
    /// What is said about a branch besides its changes.
    pub fn standing(&self) -> String {
        let all = self.summary();
        let rest = all.split("  ").filter(|part| !part.starts_with('●'));
        rest.collect::<Vec<_>>().join("  ")
    }
    pub fn summary(&self) -> String {
        if self.missing {
            return tr("Missing");
        }
        if self.bare {
            return tr("Bare repository");
        }
        if self.error.is_some() {
            return tr("Unavailable");
        }
        let mut parts = vec![];
        if self.locked {
            parts.push(tr("Locked"))
        }
        if !self.changes.is_empty() {
            parts.push(format!("● {}", self.changes.len()))
        }
        if self.ahead > 0 {
            parts.push(format!("↑{}", self.ahead))
        }
        if self.behind > 0 {
            parts.push(format!("↓{}", self.behind))
        }
        parts.join("  ")
    }
    pub fn available(&self) -> bool {
        !self.missing && !self.bare && self.error.is_none()
    }
}

pub fn worktrees(data: &[u8]) -> Vec<Tree> {
    let mut result = Vec::new();
    let mut tree = Tree::default();
    for field in data.split(|&b| b == 0) {
        if field.is_empty() {
            if !tree.root.as_os_str().is_empty() {
                if tree.branch.is_empty() {
                    tree.branch = if tree.bare {
                        tr("Bare repository")
                    } else {
                        format!(
                            "{} {}",
                            tr("Detached"),
                            tree.head.chars().take(8).collect::<String>()
                        )
                    };
                }
                result.push(std::mem::take(&mut tree));
            }
        } else if let Some(raw) = field.strip_prefix(b"worktree ") {
            tree.root = path(raw);
        } else if let Some(raw) = field.strip_prefix(b"HEAD ") {
            tree.head = text(raw);
        } else if let Some(raw) = field.strip_prefix(b"branch refs/heads/") {
            tree.branch = text(raw);
        } else if field.starts_with(b"locked") {
            tree.locked = true
        } else if field == b"bare" {
            tree.bare = true
        } else if field == b"detached" {
            tree.detached = true
        } else if field.starts_with(b"prunable") {
            tree.missing = true
        }
    }
    result
}

pub(super) fn changes(tree: &mut Tree, raw: &[u8]) {
    let mut records = raw.split(|&b| b == 0);
    while let Some(line) = records.next() {
        if let Some(ab) = line.strip_prefix(b"# branch.ab +") {
            if let Some((ahead, behind)) = text(ab).split_once(" -") {
                tree.ahead = ahead.parse().unwrap_or_default();
                tree.behind = behind.parse().unwrap_or_default();
            }
            continue;
        }
        if let Some(raw) = line.strip_prefix(b"! ") {
            tree.marks.insert(path(raw), "!".to_owned());
            continue;
        }
        let fields = match line.first() {
            Some(b'1') => 9,
            Some(b'2') => 10,
            Some(b'u') => 11,
            Some(b'?') => 2,
            _ => continue,
        };
        let Some(name) = line.splitn(fields, |&b| b == b' ').nth(fields - 1) else {
            continue;
        };
        let file = path(name);
        let code = if fields == 2 {
            "??".into()
        } else {
            text(&line[2..4])
        };
        let from = (fields == 10).then(|| records.next().map(path)).flatten();
        for entry in std::iter::once(&file).chain(from.as_ref()) {
            for ancestor in entry
                .ancestors()
                .skip(1)
                .take_while(|p| p.parent().is_some())
            {
                if !tree.marks.contains_key(ancestor) {
                    tree.marks.insert(ancestor.into(), "●".into());
                }
            }
        }
        tree.marks.insert(
            file.clone(),
            if code == "??" {
                "?".into()
            } else {
                code.replace('.', "")
            },
        );
        let change = Change { code, file, from };
        let mut folders: Vec<&Path> = vec![];
        for entry in std::iter::once(&change.file).chain(&change.from) {
            folders.extend(entry.ancestors().skip(1))
        }
        folders.sort_unstable();
        folders.dedup();
        for folder in folders {
            if !tree.tallies.contains_key(folder) {
                tree.tallies.insert(folder.into(), Tally::default());
            }
            if let Some(tally) = tree.tallies.get_mut(folder) {
                tally.all += 1;
                tally.gone += usize::from(change.is_gone())
            }
        }
        tree.changes.push(change);
    }
}

pub struct Repo {
    pub id: PathBuf,
    pub trees: Vec<Tree>,
    pub branches: Vec<String>,
    pub remote: Option<String>,
    pub language: &'static str,
    pub last: Option<u64>,
}
impl Repo {
    pub fn root(&self) -> &Path {
        &self.trees[0].root
    }
}

pub fn common(root: &Path) -> Result<PathBuf> {
    let raw =
        output(command(root).args(["rev-parse", "--path-format=absolute", "--git-common-dir"]))?;
    path(raw.strip_suffix(b"\n").unwrap_or(&raw))
        .canonicalize()
        .map_err(|e| e.to_string())
}

pub fn inspect(root: &Path, id: PathBuf) -> Result<Repo> {
    let mut trees = worktrees(&output(command(root).args([
        "worktree",
        "list",
        "--porcelain",
        "-z",
    ]))?);
    if trees.is_empty() {
        return Err(tr("No worktrees found"));
    }
    for tree in &mut trees {
        if tree.bare {
            continue;
        }
        tree.missing |= !tree.root.join(".git").exists();
        if tree.missing {
            continue;
        }
        if tree.root != root && common(&tree.root).as_ref() != Ok(&id) {
            tree.error = Some(tr("Worktree registration changed"));
            continue;
        }
        let status = careful(&tree.root).and_then(|mut cmd| {
            output(cmd.args([
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "--untracked-files=normal",
                "--ignored=matching",
                "--ignore-submodules=dirty",
            ]))
        });
        match status {
            Ok(data) => changes(tree, &data),
            Err(e) => tree.error = Some(e),
        }
    }
    let refs = output(command(root).args([
        "for-each-ref",
        "--format=%(refname:lstrip=2)%09%(committerdate:unix)",
        "refs/heads",
    ]))
    .unwrap_or_default();
    let mut branches = vec![];
    let mut last = None;
    for line in text(&refs).lines() {
        if let Some((branch, when)) = line.split_once('\t') {
            branches.push(branch.to_owned());
            last = last.max(when.parse().ok());
        }
    }
    let remote = output(command(root).args(["remote", "get-url", "origin"]))
        .ok()
        .and_then(|r| web_url(text(&r).trim()));
    let language = [
        ("Cargo.toml", "Rust"),
        ("tsconfig.json", "TypeScript"),
        ("package.json", "JavaScript"),
        ("pyproject.toml", "Python"),
        ("requirements.txt", "Python"),
        ("go.mod", "Go"),
        ("Package.swift", "Swift"),
        ("Gemfile", "Ruby"),
        ("pom.xml", "Java"),
        ("CMakeLists.txt", "C++"),
    ]
    .into_iter()
    .find(|(file, _)| root.join(file).is_file())
    .map_or("", |(_, lang)| lang);
    Ok(Repo {
        id,
        trees,
        branches,
        remote,
        language,
        last,
    })
}

// Do not expose credentials or launch arbitrary URL schemes from .git/config.
pub(super) fn web_url(raw: &str) -> Option<String> {
    let mut url =
        if let Some((host, repo)) = raw.strip_prefix("git@").and_then(|s| s.split_once(':')) {
            url::Url::parse(&format!("https://{host}/{repo}")).ok()?
        } else {
            url::Url::parse(raw).ok()?
        };
    if !matches!(url.scheme(), "ssh" | "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_owned();
    let path = url
        .path()
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .to_owned();
    url.set_password(None).ok()?;
    url.set_username("").ok()?;
    url.set_query(None);
    url.set_fragment(None);
    if url.scheme() == "ssh" {
        return Some(format!("https://{host}{path}"));
    }
    url.set_path(&path);
    Some(url.into())
}

pub fn validate(root: &Path, id: &Path) -> Result<()> {
    if !root.join(".git").exists() || common(root)? != id {
        return Err(tr("Worktree registration changed"));
    }
    let raw = output(command(root).args(["rev-parse", "--show-toplevel"]))?;
    if path(raw.strip_suffix(b"\n").unwrap_or(&raw)) != root {
        return Err(tr("Worktree registration changed"));
    }
    Ok(())
}

// A terminal or another window may have switched branches while a
// confirmation sheet was open. Do not apply its action to the new branch.
pub fn check_branch(root: &Path, expected: &str) -> Result<()> {
    let raw = output(command(root).args(["worktree", "list", "--porcelain", "-z"]))?;
    if worktrees(&raw)
        .iter()
        .any(|t| t.root == root && t.branch == expected)
    {
        Ok(())
    } else {
        Err(tr(
            "The checked-out branch changed. Refresh Projects and try again.",
        ))
    }
}

pub fn remove(root: &Path, id: &Path) -> Result<()> {
    validate(root, id)?;
    let trees = worktrees(&output(command(root).args([
        "worktree",
        "list",
        "--porcelain",
        "-z",
    ]))?);
    if !trees
        .iter()
        .skip(1)
        .any(|t| t.root == root && !t.locked && !t.missing && !t.detached)
    {
        return Err(tr(
            "Only an unlocked, linked worktree on a branch can be removed.",
        ));
    }
    // Git normally deletes ignored files too. Check them explicitly, including
    // ignored local secrets and generated folders, immediately before removal.
    let files = output(command(root).args([
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignored=matching",
        "--ignore-submodules=none",
    ]))?;
    if !files.is_empty() {
        return Err(tr(
            "This worktree contains changes, untracked or ignored files. Move or save them before removing it.",
        ));
    }
    output(command(id).args(["worktree", "remove", "--"]).arg(root))?;
    Ok(())
}

pub fn add(root: &Path, branch: &str, base: Option<&str>, dest: &Path) -> Result<()> {
    if branch.starts_with('-') || branch.is_empty() || branch.starts_with("@{") {
        return Err(tr("Enter a branch name."));
    }
    output(command(root).args(["check-ref-format", &format!("refs/heads/{branch}")]))
        .map_err(|_| tr("Enter a valid branch name."))?;
    if fs::symlink_metadata(dest).is_ok() {
        return Err(tr("Choose a new folder that does not exist yet."));
    }
    let mut cmd = command(root);
    cmd.args(["worktree", "add"]);
    if let Some(base) = base {
        let commit = output(command(root).args([
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{base}^{{commit}}"),
        ]))?;
        cmd.args(["-b", branch, "--"])
            .arg(dest)
            .arg(text(&commit).trim());
    } else {
        output(command(root).args([
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ]))
        .map_err(|_| tr("Choose an existing local branch."))?;
        cmd.arg("--").arg(dest).arg(branch);
    }
    output(&mut cmd)?;
    Ok(())
}

pub fn stage(root: &Path, files: &[PathBuf], stage: bool) -> Result<()> {
    if files.is_empty() {
        return Err(tr("Select files first."));
    }
    let mut cmd = command(root);
    if stage {
        cmd.args(["add", "-A"]);
    } else if output(command(root).args(["rev-parse", "--verify", "HEAD"])).is_ok() {
        cmd.args(["restore", "--staged"]);
    } else {
        cmd.args(["rm", "--cached", "-r"]);
    }
    output(cmd.arg("--").args(files))?;
    Ok(())
}

pub fn diff(root: &Path, change: &Change) -> Result<String> {
    use std::io::Read;
    const CAP: u64 = 256 * 1024;
    let mut data = vec![];
    if change.code == "??" {
        let file = root.join(&change.file);
        if !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Ok(paths::short(&file));
        }
        fs::File::open(file)
            .and_then(|f| f.take(CAP).read_to_end(&mut data))
            .map_err(|e| e.to_string())?;
        if data.contains(&0) {
            return Ok(tr("Binary file"));
        }
    } else {
        for staged in [true, false] {
            let mut cmd = careful(root)?;
            cmd.args(["diff", "--no-ext-diff", "--no-textconv", "--no-color"]);
            // As a line about its commit. A diff of its files would be made by
            // another Git, with the settings of the submodule.
            cmd.args(["--submodule=short", "--ignore-submodules=dirty"]);
            if staged {
                cmd.arg("--cached");
            }
            let raw = output(cmd.arg("--").arg(&change.file).args(&change.from))?;
            if !raw.is_empty() {
                data.extend_from_slice(tr(if staged { "Staged" } else { "Unstaged" }).as_bytes());
                data.push(b'\n');
                data.extend_from_slice(&raw);
            }
        }
    }
    let mut value = text(&data[..data.len().min(CAP as usize)]);
    if data.len() >= CAP as usize {
        value.push_str(&format!("\n{}", tr("Preview truncated")))
    }
    Ok(value)
}
