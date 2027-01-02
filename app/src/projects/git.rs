//! Git is the authority for membership, paths and branches. Never parse the
//! human-readable output, or infer a worktree's branch from its folder name.
use super::*;
use std::{
    borrow::Cow,
    collections::VecDeque,
    ffi::OsString,
    fs,
    io::Read,
    os::unix::ffi::OsStringExt,
    process::{Command, Stdio},
    sync::Mutex,
};

pub type Result<T> = std::result::Result<T, String>;

pub fn command(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GIT_HTTP_LOW_SPEED_LIMIT", "1024")
        .env("GIT_HTTP_LOW_SPEED_TIME", "30")
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "color.ui=false",
        ]);
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        cmd.env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=15 -o ServerAliveCountMax=3",
        );
    }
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

/// For what is only looked at. In a partial clone Git would get what is missing
/// from the remote, with a program that the repository itself can name.
pub fn passive(root: &Path) -> Command {
    let mut cmd = command(root);
    cmd.env("GIT_NO_LAZY_FETCH", "1");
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

/// Discovered untrusted `filter.*` overrides for a checkout, computed once and
/// reusable across multiple `git` invocations (`staged`/`unstaged` diff, or
/// worktrees when `extensions.worktreeconfig` is disabled).
#[derive(Clone, Default)]
pub struct Careful {
    overrides: Vec<(OsString, OsString)>,
    pub worktree_config: bool,
}
impl Careful {
    pub fn load(root: &Path, check_worktree_config: bool) -> Result<Self> {
        let pattern = if check_worktree_config {
            r"^(filter\.|extensions\.worktreeconfig$)"
        } else {
            r"^filter\."
        };
        let args = ["config", "-z", "--show-scope", "--get-regexp", pattern];
        let raw = match output(command(root).args(args)) {
            Ok(raw) => raw,
            // There are none, which Git calls a failure without a word.
            Err(e) if e.is_empty() => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut trusted = HashMap::new();
        let mut named = std::collections::BTreeSet::new();
        let mut worktree_config = false;
        let fields: Vec<_> = raw.split(|&b| b == 0).collect();
        for [scope, setting] in fields.as_chunks().0 {
            let mut halves = setting.splitn(2, |&b| b == b'\n');
            let key = halves.next().unwrap_or_default();
            let val = halves.next().unwrap_or(b"true");
            if check_worktree_config && key.eq_ignore_ascii_case(b"extensions.worktreeconfig") {
                worktree_config = !(val.eq_ignore_ascii_case(b"false")
                    || val.eq_ignore_ascii_case(b"no")
                    || val.eq_ignore_ascii_case(b"off")
                    || val == b"0");
                continue;
            }
            if !key.starts_with(b"filter.") {
                continue;
            }
            if matches!(*scope, b"system" | b"global") {
                trusted.insert(key, val);
            } else {
                named.insert(key);
            }
        }
        let overrides = named
            .into_iter()
            .map(|key| {
                let required = key.ends_with(b".required");
                let none: &[u8] = if required { b"false" } else { b"" };
                let value = trusted.get(key).copied().unwrap_or(none);
                (
                    OsString::from_vec(key.to_vec()),
                    OsString::from_vec(value.to_vec()),
                )
            })
            .collect();
        Ok(Self {
            overrides,
            worktree_config,
        })
    }

    pub fn command(&self, root: &Path) -> Command {
        let mut cmd = passive(root);
        if !self.overrides.is_empty() {
            // Not with -c, where a name with "=" in it would be another one.
            let count = std::env::var("GIT_CONFIG_COUNT").ok();
            let first: usize = count.and_then(|n| n.parse().ok()).unwrap_or(0);
            for (n, (key, value)) in (first..).zip(&self.overrides) {
                cmd.env(format!("GIT_CONFIG_KEY_{n}"), key)
                    .env(format!("GIT_CONFIG_VALUE_{n}"), value);
            }
            cmd.env("GIT_CONFIG_COUNT", (first + self.overrides.len()).to_string());
        }
        cmd
    }
}

/// The same for what happens by itself, just by looking at a folder. A filter
/// is a program that Git runs to compare a file, and its repository can come
/// from anywhere: only those of the person or the Mac count.
pub fn careful(root: &Path) -> Result<Command> {
    Ok(Careful::load(root, false)?.command(root))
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
    pub short_root: SharedString,
    /// Shared by views of this inspection. A refresh gets a fresh measurement.
    pub measurement: std::sync::OnceLock<found_core::size::Checkout>,
    pub branch: String,
    pub head: String,
    pub locked: bool,
    pub missing: bool,
    pub bare: bool,
    pub detached: bool,
    /// Commits that are only here, whether or not the branch follows another.
    pub ahead: usize,
    pub behind: usize,
    follows: bool,
    /// Lines in files Git knows, since the last commit.
    pub added: usize,
    pub removed: usize,
    pub changes: Vec<Change>,
    pub summary: SharedString,
    pub has_staged: bool,
    has_untracked: bool,
    marks: HashMap<PathBuf, Cow<'static, str>>,
    /// By folder. The one of the whole tree has no name.
    tallies: HashMap<PathBuf, Tally>,
    pub error: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub code: Cow<'static, str>,
    pub file: PathBuf,
    pub from: Option<PathBuf>,
}
impl Change {
    /// The last commit has it, but the disk does not.
    pub fn is_gone(&self) -> bool {
        matches!(self.code.as_bytes(), [_, b'D'] | [b'D', b'.'])
    }
    /// Has changes staged in the index.
    pub fn is_staged(&self) -> bool {
        !matches!(self.code.as_bytes().first(), None | Some(b'.' | b'?'))
    }
    /// Has changes in the working tree (or is untracked).
    pub fn is_unstaged(&self) -> bool {
        !matches!(self.code.as_bytes().get(1), None | Some(b'.'))
    }
    pub fn is_untracked(&self) -> bool {
        self.code == "??"
    }
    pub fn staged_mark(&self) -> &'static str {
        match self.code.as_bytes().first().copied().unwrap_or(b'.') {
            b'M' => "M",
            b'A' => "A",
            b'D' => "D",
            b'R' => "R",
            b'C' => "C",
            b'T' => "T",
            b'U' => "U",
            _ => "",
        }
    }
    pub fn unstaged_mark(&self) -> &'static str {
        if self.is_untracked() {
            return "?";
        }
        match self.code.as_bytes().get(1).copied().unwrap_or(b'.') {
            b'M' => "M",
            b'A' => "A",
            b'D' => "D",
            b'R' => "R",
            b'C' => "C",
            b'T' => "T",
            b'U' => "U",
            _ => "",
        }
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
            return Some(mark.as_ref());
        }
        if !self.has_untracked {
            return None;
        }
        let mut above = file.ancestors().skip(1);
        let mark = above.find_map(|folder| self.marks.get(folder))?;
        (mark.as_ref() == "?").then_some("?")
    }
    pub fn tally(&self, folder: &Path) -> Tally {
        let known = folder.strip_prefix(&self.root).ok();
        let known = known.and_then(|folder| self.tallies.get(folder));
        known.copied().unwrap_or_default()
    }
    /// Folders that are there with changes in them.
    pub fn folders(&self) -> impl Iterator<Item = &Path> {
        let folders = self.marks.iter().filter(|(_, mark)| mark.as_ref() == "●");
        folders.map(|(folder, _)| folder.as_path())
    }
    /// What is said about a branch besides its changes.
    pub fn standing(&self) -> String {
        self.sum_up(false)
    }
    pub fn summary(&self) -> &str {
        &self.summary
    }
    fn sum_up(&self, changes: bool) -> String {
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
        if self.ahead > 0 {
            parts.push(format!("↑{}", self.ahead))
        }
        if self.behind > 0 {
            parts.push(format!("↓{}", self.behind))
        }
        if changes && !self.changes.is_empty() {
            parts.push(ui::counted(self.changes.len(), "1 file", "%d files"))
        }
        parts.join("  ")
    }
    pub(super) fn finish(&mut self) {
        self.short_root = paths::short(&self.root).into();
        self.summary = self.sum_up(true).into();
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

fn static_code(raw: &[u8]) -> Cow<'static, str> {
    match raw {
        b"??" => Cow::Borrowed("??"),
        b"M." => Cow::Borrowed("M."),
        b".M" => Cow::Borrowed(".M"),
        b"MM" => Cow::Borrowed("MM"),
        b"A." => Cow::Borrowed("A."),
        b".A" => Cow::Borrowed(".A"),
        b"AM" => Cow::Borrowed("AM"),
        b"AD" => Cow::Borrowed("AD"),
        b"D." => Cow::Borrowed("D."),
        b".D" => Cow::Borrowed(".D"),
        b"R." => Cow::Borrowed("R."),
        b"RM" => Cow::Borrowed("RM"),
        b"RD" => Cow::Borrowed("RD"),
        b"C." => Cow::Borrowed("C."),
        b"CM" => Cow::Borrowed("CM"),
        b"CD" => Cow::Borrowed("CD"),
        b"T." => Cow::Borrowed("T."),
        b".T" => Cow::Borrowed(".T"),
        b"MT" => Cow::Borrowed("MT"),
        b"TM" => Cow::Borrowed("TM"),
        b"UU" => Cow::Borrowed("UU"),
        b"AA" => Cow::Borrowed("AA"),
        b"DD" => Cow::Borrowed("DD"),
        b"AU" => Cow::Borrowed("AU"),
        b"UA" => Cow::Borrowed("UA"),
        b"DU" => Cow::Borrowed("DU"),
        b"UD" => Cow::Borrowed("UD"),
        _ => Cow::Owned(text(raw)),
    }
}

fn compact_mark(raw: &[u8]) -> Cow<'static, str> {
    match raw {
        b"??" => Cow::Borrowed("?"),
        b"M." | b".M" => Cow::Borrowed("M"),
        b"A." | b".A" => Cow::Borrowed("A"),
        b"D." | b".D" => Cow::Borrowed("D"),
        b"R." | b".R" => Cow::Borrowed("R"),
        b"C." | b".C" => Cow::Borrowed("C"),
        b"T." | b".T" => Cow::Borrowed("T"),
        b"MM" => Cow::Borrowed("MM"),
        b"AM" => Cow::Borrowed("AM"),
        b"AD" => Cow::Borrowed("AD"),
        b"RM" => Cow::Borrowed("RM"),
        b"RD" => Cow::Borrowed("RD"),
        b"CM" => Cow::Borrowed("CM"),
        b"CD" => Cow::Borrowed("CD"),
        b"MT" => Cow::Borrowed("MT"),
        b"TM" => Cow::Borrowed("TM"),
        b"UU" => Cow::Borrowed("UU"),
        b"AA" => Cow::Borrowed("AA"),
        b"DD" => Cow::Borrowed("DD"),
        b"AU" => Cow::Borrowed("AU"),
        b"UA" => Cow::Borrowed("UA"),
        b"DU" => Cow::Borrowed("DU"),
        b"UD" => Cow::Borrowed("UD"),
        _ => Cow::Owned(text(raw).replace('.', "")),
    }
}

pub(super) fn changes(tree: &mut Tree, raw: &[u8]) {
    let mut records = raw.split(|&b| b == 0);
    while let Some(line) = records.next() {
        if let Some(ab) = line.strip_prefix(b"# branch.ab +") {
            if let Some((ahead, behind)) = text(ab).split_once(" -") {
                tree.ahead = ahead.parse().unwrap_or_default();
                tree.behind = behind.parse().unwrap_or_default();
                tree.follows = true;
            }
            continue;
        }
        if let Some(raw) = line.strip_prefix(b"! ") {
            tree.marks.insert(path(raw), Cow::Borrowed("!"));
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
        let code_bytes: &[u8] = if fields == 2 {
            if name.ends_with(b"/") {
                tree.has_untracked = true;
            }
            b"??"
        } else {
            &line[2..4]
        };
        let code = static_code(code_bytes);
        if !matches!(code_bytes[0], b'.' | b'?') {
            tree.has_staged = true;
        }
        let from = (fields == 10).then(|| records.next().map(path)).flatten();
        for entry in std::iter::once(&file).chain(from.as_ref()) {
            for ancestor in entry
                .ancestors()
                .skip(1)
                .take_while(|p| p.parent().is_some())
            {
                if !tree.marks.contains_key(ancestor) {
                    tree.marks.insert(ancestor.into(), Cow::Borrowed("●"));
                }
            }
        }
        tree.marks.insert(file.clone(), compact_mark(code_bytes));
        let change = Change { code, file, from };
        let gone = usize::from(change.is_gone());
        let mut bump = |folder: &Path| {
            if let Some(tally) = tree.tallies.get_mut(folder) {
                tally.all += 1;
                tally.gone += gone;
            } else {
                tree.tallies
                    .insert(folder.to_path_buf(), Tally { all: 1, gone });
            }
        };
        if let Some(from) = &change.from {
            let mut folders: Vec<&Path> = change
                .file
                .ancestors()
                .skip(1)
                .chain(from.ancestors().skip(1))
                .collect();
            folders.sort_unstable();
            folders.dedup();
            for folder in folders {
                bump(folder);
            }
        } else {
            for folder in change.file.ancestors().skip(1) {
                bump(folder);
            }
        }
        tree.changes.push(change);
    }
}

/// Lines that came and went, from `git diff --numstat -z`. Those of a binary
/// file are not counted.
pub(super) fn lines(raw: &[u8]) -> (usize, usize) {
    let mut sum = (0, 0);
    for record in raw.split(|&b| b == 0) {
        let mut parts = record.splitn(3, |&b| b == b'\t');
        let mut number = || text(parts.next().unwrap_or_default()).parse::<usize>();
        if let (Ok(added), Ok(removed)) = (number(), number()) {
            sum.0 += added;
            sum.1 += removed;
        }
    }
    sum
}

pub struct Repo {
    pub id: PathBuf,
    pub icon: Option<PathBuf>,
    pub trees: Vec<Tree>,
    pub branches: Vec<String>,
    /// Another number once any branch, tag or checkout is somewhere else.
    pub refs: u64,
    pub remote: Option<String>,
    pub language: &'static str,
    pub inspected: Instant,
}
impl Repo {
    /// Branches currently checked out here, including the main checkout.
    pub fn active_branches(&self) -> usize {
        self.checkouts()
            .filter(|t| !t.detached && !t.branch.is_empty())
            .map(|t| t.branch.as_str())
            .collect::<HashSet<_>>()
            .len()
    }
    pub fn root(&self) -> &Path {
        &self.trees[0].root
    }
    /// The folders one can go to. The first stands for the project.
    pub fn checkouts(&self) -> impl Iterator<Item = &Tree> {
        self.trees.iter().filter(|t| t.available())
    }
    /// The available checkout that currently has `branch` checked out.
    pub fn checkout_of(&self, branch: &str) -> Option<&Tree> {
        self.checkouts()
            .find(|t| !t.detached && t.branch == branch)
    }
}

pub fn common(root: &Path) -> Result<PathBuf> {
    let raw =
        output(passive(root).args(["rev-parse", "--path-format=absolute", "--git-common-dir"]))?;
    path(raw.strip_suffix(b"\n").unwrap_or(&raw))
        .canonicalize()
        .map_err(|e| e.to_string())
}

pub fn list_worktrees(root: &Path) -> Result<Vec<Tree>> {
    Ok(worktrees(&output(passive(root).args([
        "worktree",
        "list",
        "--porcelain",
        "-z",
    ]))?))
}

pub fn inspect(root: &Path, id: PathBuf) -> Result<Repo> {
    let mut trees = list_worktrees(root)?;
    if trees.is_empty() {
        return Err(tr("No worktrees found"));
    }
    let root_careful = Careful::load(root, true);
    let mut pending: VecDeque<&mut Tree> = VecDeque::new();
    for tree in &mut trees {
        if tree.bare {
            tree.finish();
            continue;
        }
        tree.missing |= !tree.root.join(".git").exists();
        if tree.missing {
            tree.finish();
            continue;
        }
        pending.push_back(tree);
    }
    let count_lines = |tree: &mut Tree, careful: &Careful| {
        if tree.changes.iter().all(|c| c.code == "??") {
            return;
        }
        let mut cmd = careful.command(&tree.root);
        cmd.args(["diff", "HEAD", "--numstat", "-z", "--no-renames"]);
        cmd.args(["--no-ext-diff", "--no-textconv", "--ignore-submodules=dirty"]);
        // There is no last commit in a new repository.
        if let Ok(raw) = output(&mut cmd) {
            (tree.added, tree.removed) = lines(&raw)
        }
    };
    let inspect_tree = |tree: &mut Tree| {
        if tree.root != root && common(&tree.root).as_ref() != Ok(&id) {
            tree.error = Some(tr("Worktree registration changed"));
            tree.finish();
            return;
        }
        let status = match &root_careful {
            Ok(careful) if !careful.worktree_config || tree.root == root => {
                let mut cmd = careful.command(&tree.root);
                output(cmd.args([
                    "status",
                    "--porcelain=v2",
                    "--branch",
                    "-z",
                    "--untracked-files=normal",
                    "--ignored=matching",
                    "--ignore-submodules=dirty",
                ]))
            }
            Ok(_) => Careful::load(&tree.root, false).and_then(|careful| {
                let mut cmd = careful.command(&tree.root);
                output(cmd.args([
                    "status",
                    "--porcelain=v2",
                    "--branch",
                    "-z",
                    "--untracked-files=normal",
                    "--ignored=matching",
                    "--ignore-submodules=dirty",
                ]))
            }),
            Err(e) => Err(e.clone()),
        };
        match status {
            Ok(data) => changes(tree, &data),
            Err(e) => tree.error = Some(e),
        }
        match &root_careful {
            Ok(careful) if !careful.worktree_config || tree.root == root => {
                count_lines(tree, careful)
            }
            Ok(_) => {
                if let Ok(careful) = Careful::load(&tree.root, false) {
                    count_lines(tree, &careful)
                }
            }
            Err(_) => {}
        }
        tree.finish();
    };
    let workers = pending.len().min(4);
    if workers <= 1 {
        while let Some(tree) = pending.pop_front() {
            inspect_tree(tree);
        }
    } else {
        let queue = Mutex::new(pending);
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| {
                    loop {
                        let tree = queue
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .pop_front();
                        let Some(tree) = tree else {
                            return;
                        };
                        inspect_tree(tree);
                    }
                });
            }
        });
    }
    let refs = output(passive(root).args([
        "for-each-ref",
        "--format=%(refname)%09%(objectname)",
        "refs/heads",
        "refs/remotes",
        "refs/tags",
    ]))
    .unwrap_or_default();
    let places: Vec<_> = trees.iter().map(|t| (&t.root, &t.head)).collect();
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&(&refs, places), &mut hasher);
    let numbered = std::hash::Hasher::finish(&hasher);
    let mut branches = vec![];
    for line in text(&refs).lines() {
        if let Some((branch, _)) = line.strip_prefix("refs/heads/").and_then(|s| s.split_once('\t')) {
            branches.push(branch.to_owned());
        }
    }
    // A branch that was never pushed follows nothing, and Git then says nothing
    // about its commits. Without any remote there is nowhere to push them.
    let alone = |t: &Tree| t.available() && !t.follows && !t.head.bytes().all(|b| b == b'0');
    if trees.iter().any(alone)
        && output(passive(root).args(["for-each-ref", "--count=1", "refs/remotes"]))
            .is_ok_and(|refs| !refs.is_empty())
    {
        for tree in trees.iter_mut().filter(|t| alone(t)) {
            let mut cmd = passive(root);
            cmd.args(["rev-list", "--count", &tree.head, "--not", "--remotes"]);
            let count = output(&mut cmd).ok();
            if let Some(n) = count.and_then(|raw| text(&raw).trim().parse().ok()) {
                tree.ahead = n;
                tree.finish()
            }
        }
    }
    let main = trees.iter().find(|t| t.available());
    let icon = main.and_then(|t| icon::find(&t.root));
    let remote = output(passive(root).args(["remote", "get-url", "origin"]))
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
        icon,
        trees,
        branches,
        refs: numbered,
        remote,
        language,
        inspected: Instant::now(),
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

/// Web URL for viewing a commit on common Git hosts (GitHub, GitLab, Bitbucket, Codeberg).
pub fn commit_url(remote: &str, hash: &str) -> Option<String> {
    if !(4..=64).contains(&hash.len()) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let url = url::Url::parse(remote).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let base = remote.trim_end_matches('/');
    let segment = if host == "bitbucket.org" {
        "commits"
    } else if host == "gitlab.com" || host.contains("gitlab") {
        "-/commit"
    } else {
        "commit"
    };
    Some(format!("{base}/{segment}/{hash}"))
}

pub fn validate(root: &Path, id: &Path) -> Result<()> {
    if !root.join(".git").exists() {
        return Err(tr("Worktree registration changed"));
    }
    let raw = output(command(root).args([
        "rev-parse",
        "--path-format=absolute",
        "--git-common-dir",
        "--show-toplevel",
    ]))?;
    let body = raw.strip_suffix(b"\n").unwrap_or(&raw);
    let root_bytes = root.as_os_str().as_encoded_bytes();
    let Some(common_raw) = body
        .strip_suffix(root_bytes)
        .and_then(|prefix| prefix.strip_suffix(b"\n"))
    else {
        return Err(tr("Worktree registration changed"));
    };
    let actual_id = path(common_raw)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if actual_id != id {
        return Err(tr("Worktree registration changed"));
    }
    Ok(())
}

// A terminal or another window may have switched branches while a
// confirmation sheet was open. Do not apply its action to the new branch.
pub fn check_branch_in(trees: &[Tree], root: &Path, expected: &str) -> Result<()> {
    if trees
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

#[allow(dead_code)]
pub fn check_branch(root: &Path, expected: &str) -> Result<()> {
    check_branch_in(&list_worktrees(root)?, root, expected)
}

pub fn remove_checked(root: &Path, id: &Path, trees: &[Tree]) -> Result<()> {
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
    let mut status_cmd = careful(root)?;
    let files = output(status_cmd.args([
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

#[allow(dead_code)]
pub fn remove(root: &Path, id: &Path) -> Result<()> {
    validate(root, id)?;
    let trees = list_worktrees(root)?;
    remove_checked(root, id, &trees)
}

pub fn move_worktree(id: &Path, root: &Path, dest: &Path) -> Result<()> {
    if fs::symlink_metadata(dest).is_ok() {
        return Err(tr("Choose a new folder that does not exist yet."));
    }
    output(
        command(id)
            .args(["worktree", "move", "--"])
            .arg(root)
            .arg(dest),
    )?;
    Ok(())
}

/// Capture the index and working tree together without cleaning the source or
/// changing refs/stash. Git's stash create excludes untracked files.
pub fn fork_worktree(root: &Path, branch: &str, dest: &Path) -> Result<()> {
    let head = text(&output(command(root).args([
        "rev-parse",
        "--verify",
        "HEAD",
    ]))?);
    let snapshot = text(&output(command(root).args(["stash", "create"]))?);
    let others = output(command(root).args(["ls-files", "-z", "--others", "--exclude-standard"]))?;
    let mut files = Vec::new();
    for raw in others.split(|&c| c == 0).filter(|raw| !raw.is_empty()) {
        let rel = path(raw);
        let meta = root
            .join(&rel)
            .symlink_metadata()
            .map_err(|e| e.to_string())?;
        if !meta.is_file() && !meta.is_symlink() {
            return Err(format!(
                "{} • {}",
                tr("Cannot copy this untracked item"),
                rel.display()
            ));
        }
        files.push(rel);
    }
    add(root, branch, Some(head.trim()), dest)?;
    let copy = || -> Result<()> {
        if !snapshot.trim().is_empty() {
            output(command(dest).args(["stash", "apply", "--index", snapshot.trim()]))?;
        }
        for rel in files {
            // Never follow a directory symlink created by checkout or a hook.
            let mut parent = dest.to_owned();
            for part in rel.parent().unwrap_or(Path::new("")).iter() {
                parent.push(part);
                if let Err(e) = fs::create_dir(&parent)
                    && !parent.symlink_metadata().is_ok_and(|m| m.is_dir())
                {
                    return Err(format!("{} • {e}", parent.display()));
                }
            }
            found_core::sys::copy_file(&root.join(&rel), &dest.join(&rel), &mut |_| true)
                .map_err(|e| format!("{} • {e}", rel.display()))?;
        }
        Ok(())
    };
    copy().map_err(|e| {
        let msg = crate::locale::trf(
            "Created the worktree at %@, but could not copy all changes.",
            &[&dest.display()],
        );
        format!("{msg}\n{e}")
    })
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

pub fn stage_all(root: &Path, stage: bool) -> Result<()> {
    let mut cmd = command(root);
    if stage {
        cmd.args(["add", "-A"]);
    } else if output(command(root).args(["rev-parse", "--verify", "HEAD"])).is_ok() {
        cmd.args(["restore", "--staged", "--", "."]);
    } else {
        cmd.args(["rm", "--cached", "-r", "--", "."]);
    }
    output(&mut cmd)?;
    Ok(())
}

pub fn create_branch(root: &Path, branch: &str, base: &str) -> Result<()> {
    if branch.starts_with('-') || branch.is_empty() || branch.starts_with("@{") {
        return Err(tr("Enter a branch name."));
    }
    output(command(root).args(["check-ref-format", &format!("refs/heads/{branch}")]))
        .map_err(|_| tr("Enter a valid branch name."))?;
    let commit = output(command(root).args([
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{base}^{{commit}}"),
    ]))?;
    output(command(root).args(["switch", "-c", branch, "--", text(&commit).trim()]))?;
    Ok(())
}

pub fn checkout_remote(root: &Path, remote_ref: &str) -> Result<String> {
    output(command(root).args([
        "show-ref",
        "--verify",
        "--quiet",
        &format!("refs/remotes/{remote_ref}"),
    ]))
    .map_err(|_| tr("Remote branch not found."))?;
    let local = remote_ref
        .split_once('/')
        .map_or(remote_ref, |(_, branch)| branch);
    if local.is_empty() || local.starts_with('-') || local.starts_with("@{") {
        return Err(tr("Enter a valid branch name."));
    }
    output(command(root).args(["check-ref-format", &format!("refs/heads/{local}")]))
        .map_err(|_| tr("Enter a valid branch name."))?;
    let exists = output(command(root).args([
        "show-ref",
        "--verify",
        "--quiet",
        &format!("refs/heads/{local}"),
    ]))
    .is_ok();
    if exists {
        output(command(root).args(["switch", "--", local]))?;
    } else {
        output(command(root).args(["switch", "-c", local, "--track", "--", remote_ref]))?;
    }
    Ok(local.to_owned())
}

pub fn rename_branch(root: &Path, old: &str, new: &str) -> Result<()> {
    if new.starts_with('-') || new.is_empty() || new.starts_with("@{") {
        return Err(tr("Enter a branch name."));
    }
    output(command(root).args(["check-ref-format", &format!("refs/heads/{new}")]))
        .map_err(|_| tr("Enter a valid branch name."))?;
    output(command(root).args(["branch", "-m", "--", old, new]))?;
    Ok(())
}

pub fn delete_branch(root: &Path, branch: &str) -> Result<()> {
    output(command(root).args([
        "show-ref",
        "--verify",
        "--quiet",
        &format!("refs/heads/{branch}"),
    ]))
    .map_err(|_| tr("Choose an existing local branch."))?;
    output(command(root).args(["branch", "-d", "--", branch]))?;
    Ok(())
}

pub fn discard_file(root: &Path, change: &Change) -> Result<()> {
    if change.is_untracked() {
        return Err(tr("Untracked files cannot be discarded here."));
    }
    let mut cmd = command(root);
    cmd.args(["restore", "--worktree", "--"]).arg(&change.file);
    output(&mut cmd)?;
    Ok(())
}

fn truncate_utf8(bytes: &[u8]) -> &[u8] {
    match std::str::from_utf8(bytes) {
        Ok(_) => bytes,
        Err(e) if e.error_len().is_none() => &bytes[..e.valid_up_to()],
        Err(_) => {
            // Only strip an incomplete trailing UTF-8 sequence (at most 3 bytes)
            // without discarding text after an earlier non-UTF-8 byte.
            let mut end = bytes.len();
            while end > 0 && (bytes[end - 1] & 0b1100_0000) == 0b1000_0000 {
                end -= 1;
            }
            if end > 0 && bytes.len() - end < 4 {
                let lead = bytes[end - 1];
                let expected = if lead & 0b1110_0000 == 0b1100_0000 {
                    2
                } else if lead & 0b1111_0000 == 0b1110_0000 {
                    3
                } else if lead & 0b1111_1000 == 0b1111_0000 {
                    4
                } else {
                    1
                };
                if bytes.len() - (end - 1) < expected {
                    return &bytes[..end - 1];
                }
            }
            bytes
        }
    }
}

fn stream_output(
    cmd: &mut Command,
    limit: usize,
    stop: &archive::Stop,
) -> Result<(Vec<u8>, bool)> {
    if stop.is_asked() {
        return Err(String::new());
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Git • {e}"))?;
    let mut stdout = child.stdout.take().ok_or_else(|| "Git • no stdout".to_owned())?;
    let stderr = child.stderr.take();
    let mut buf = Vec::new();
    let max_read = limit.saturating_add(1);
    let mut chunk = [0u8; 8192];
    let mut err_buf = Vec::new();
    let mut hit_cap = false;
    let mut read_err: Option<String> = None;
    let mut stopped = false;

    // Drain stderr concurrently so a verbose error stream (>64 KiB pipe buffer)
    // can never deadlock stdout reads.
    std::thread::scope(|s| {
        let err_handle = s.spawn(|| {
            let mut captured = Vec::new();
            if let Some(mut err_pipe) = stderr {
                let mut tmp = [0u8; 4096];
                loop {
                    match err_pipe.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if captured.len() < 4096 {
                                let take = (4096 - captured.len()).min(n);
                                captured.extend_from_slice(&tmp[..take]);
                            }
                        }
                    }
                }
            }
            captured
        });
        loop {
            if stop.is_asked() {
                stopped = true;
                break;
            }
            let want = (max_read - buf.len()).min(chunk.len());
            if want == 0 {
                hit_cap = true;
                break;
            }
            match stdout.read(&mut chunk[..want]) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.len() > limit {
                        hit_cap = true;
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    read_err = Some(format!("Git • {e}"));
                    break;
                }
            }
        }
        drop(stdout);
        if stopped || hit_cap || read_err.is_some() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Ok(captured) = err_handle.join() {
            err_buf = captured;
        }
    });

    if stopped {
        return Err(String::new());
    }
    if let Some(err) = read_err {
        return Err(err);
    }
    if hit_cap {
        buf.truncate(limit);
        return Ok((buf, true));
    }
    let status = child.wait().map_err(|e| format!("Git • {e}"))?;
    if status.success() {
        Ok((buf, false))
    } else {
        let msg = if err_buf.is_empty() { buf } else { err_buf };
        Err(String::from_utf8_lossy(&msg)
            .trim()
            .chars()
            .take(1600)
            .collect())
    }
}

#[allow(dead_code)]
pub fn diff(root: &Path, change: &Change) -> Result<String> {
    diff_with_stop(root, change, &archive::Stop::default())
}

pub fn diff_with_stop(root: &Path, change: &Change, stop: &archive::Stop) -> Result<String> {
    const CAP: usize = 256 * 1024;
    if stop.is_asked() {
        return Err(String::new());
    }
    let mut data = vec![];
    let mut truncated = false;
    if change.code == "??" {
        let file = root.join(&change.file);
        if !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Ok(paths::short(&file));
        }
        fs::File::open(file)
            .and_then(|f| f.take(CAP as u64 + 1).read_to_end(&mut data))
            .map_err(|e| e.to_string())?;
        if data.len() > CAP {
            truncated = true;
            data.truncate(CAP);
        }
        if data.contains(&0) {
            return Ok(tr("Binary file"));
        }
    } else {
        let careful = Careful::load(root, false)?;
        for staged in [true, false] {
            if stop.is_asked() {
                return Err(String::new());
            }
            if truncated || data.len() >= CAP {
                break;
            }
            let mut cmd = careful.command(root);
            cmd.args(["diff", "--no-ext-diff", "--no-textconv", "--no-color"]);
            // As a line about its commit. A diff of its files would be made by
            // another Git, with the settings of the submodule.
            cmd.args(["--submodule=short", "--ignore-submodules=dirty"]);
            if staged {
                cmd.arg("--cached");
            }
            cmd.arg("--").arg(&change.file).args(&change.from);
            let remaining = CAP.saturating_sub(data.len());
            let (raw, hit_cap) = stream_output(&mut cmd, remaining, stop)?;
            if !raw.is_empty() {
                data.extend_from_slice(tr(if staged { "Staged" } else { "Changes" }).as_bytes());
                data.push(b'\n');
                data.extend_from_slice(&raw);
                if data.len() > CAP {
                    data.truncate(CAP);
                    truncated = true;
                }
            }
            truncated |= hit_cap;
        }
    }
    let slice = if truncated {
        truncate_utf8(&data[..data.len().min(CAP)])
    } else {
        &data
    };
    let mut value = text(slice);
    if truncated {
        value.push_str(&format!("\n{}", tr("Preview truncated")))
    }
    Ok(value)
}

/// Read only the staged or only the unstaged diff for a single changed file.
pub fn diff_part_with_stop(
    root: &Path,
    change: &Change,
    staged: bool,
    stop: &archive::Stop,
) -> Result<String> {
    const CAP: usize = 256 * 1024;
    if stop.is_asked() {
        return Err(String::new());
    }
    if change.is_untracked() {
        return diff_with_stop(root, change, stop);
    }
    let careful = Careful::load(root, false)?;
    let mut cmd = careful.command(root);
    cmd.args(["diff", "--no-ext-diff", "--no-textconv", "--no-color"]);
    cmd.args(["--submodule=short", "--ignore-submodules=dirty"]);
    if staged {
        cmd.arg("--cached");
    }
    cmd.arg("--").arg(&change.file).args(&change.from);
    let (raw, hit_cap) = stream_output(&mut cmd, CAP, stop)?;
    let slice = if hit_cap {
        truncate_utf8(&raw[..raw.len().min(CAP)])
    } else {
        &raw
    };
    let mut value = text(slice);
    if hit_cap {
        value.push_str(&format!("\n{}", tr("Preview truncated")));
    }
    Ok(value)
}

/// Paths are kept byte for byte, including tabs, newlines and both sides of
/// a rename. Git reports no line counts for binary files.
#[derive(Clone, Debug)]
pub struct CommittedFile {
    pub file: PathBuf,
    pub from: Option<PathBuf>,
    pub counts: Option<(usize, usize)>,
}

fn commit_command(root: &Path, hash: &str) -> Result<Command> {
    let mut cmd = careful(root)?;
    cmd.args([
        "diff-tree",
        "--root",
        "--diff-merges=first-parent",
        "--no-commit-id",
        "-r",
        "-M",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--submodule=short",
        "--ignore-submodules=none",
        hash,
    ]);
    Ok(cmd)
}

pub fn commit_files(root: &Path, hash: &str, stop: &archive::Stop) -> Result<Vec<CommittedFile>> {
    let mut cmd = commit_command(root, hash)?;
    let (bytes, cut) = stream_output(cmd.args(["--numstat", "-z", "--"]), 16 << 20, stop)?;
    if cut {
        return Err(tr("Preview truncated"));
    }
    let mut fields = bytes.split(|b| *b == 0);
    let mut files = vec![];
    while let Some(row) = fields.next().filter(|r| !r.is_empty()) {
        let mut parts = row.splitn(3, |b| *b == b'\t');
        let mut number = || text(parts.next()?).parse::<usize>().ok();
        let counts = number().zip(number());
        let Some(mut file) = parts.next() else { break };
        let mut from = None;
        if file.is_empty() {
            let (Some(a), Some(b)) = (fields.next(), fields.next()) else {
                break;
            };
            from = Some(path(a));
            file = b;
        }
        files.push(CommittedFile {
            file: path(file),
            from,
            counts,
        });
    }
    Ok(files)
}

pub fn commit_patch(
    root: &Path,
    hash: &str,
    file: &CommittedFile,
    stop: &archive::Stop,
) -> Result<String> {
    let mut cmd = commit_command(root, hash)?;
    cmd.args(["-p", "--"]).arg(&file.file).args(&file.from);
    let (bytes, cut) = stream_output(&mut cmd, 256 << 10, stop)?;
    if cut {
        Ok(format!(
            "{}\n{}",
            text(truncate_utf8(&bytes)),
            tr("Preview truncated")
        ))
    } else {
        Ok(text(&bytes))
    }
}
