//! What a repository has that would be lost with it. Nothing in here changes
//! the repository, and whatever can't be found out counts as a reason to stay.
use super::*;
use std::{
    ffi::OsString,
    hash::{Hash, Hasher},
    io::{Read, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
        process::CommandExt,
    },
    process::{Command, Stdio},
};

/// How long Git may take over something on this disk.
const LOCAL: Duration = Duration::from_secs(90);

/// Why a repository stays.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Skip {
    Never,
    /// When it was used last, and how many days have to pass.
    Recent(u64, u32),
    Open,
    Working,
    Using(String),
    Worktrees(usize),
    Nested(PathBuf),
    /// Another repository takes its history from this one.
    Lent(PathBuf),
    Protected,
    /// Not a plain folder with a `.git` in it.
    Odd,
    Locked,
    Unfinished(&'static str),
    Changed(usize),
    Untracked(usize),
    Hidden(PathBuf),
    Stashes(usize),
    NoCommits,
    NoRemote,
    NotGitHub,
    Unreachable(String),
    /// A branch or tag, and how many commits only it has.
    Unsaved(String, usize),
    /// What is on GitHub is not the file itself, or needs a key.
    Filters,
    Module(PathBuf, Box<Skip>),
    /// Something happened to it while it was being looked at.
    Moved,
    Doubt(String),
}
type Kept<T> = Result<T, Skip>;
fn doubt(e: impl std::fmt::Display) -> Skip {
    Skip::Doubt(e.to_string())
}

/// Run a command for so long at most. Everything it started ends with it.
pub fn run(cmd: &mut Command, limit: Duration) -> Result<Vec<u8>, String> {
    feed(cmd, vec![], limit)
}
fn feed(cmd: &mut Command, input: Vec<u8>, limit: Duration) -> Result<Vec<u8>, String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())?;
    let group = child.id() as i32;
    let end = || {
        // SAFETY: the child began a group of its own above.
        unsafe { libc::kill(-group, libc::SIGKILL) };
    };
    let mut stdin = child.stdin.take();
    std::thread::spawn(move || stdin.as_mut().map(|to| to.write_all(&input)));
    let read = |from: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut data = vec![];
            let whole = from.is_some_and(|mut f| f.read_to_end(&mut data).is_ok());
            tx.send(whole.then_some(data))
        });
        rx
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let start = Instant::now();
    let mut pause = Duration::from_millis(1);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < limit => {}
            other => {
                end();
                let _ = child.wait();
                return Err(match other {
                    Err(e) => e.to_string(),
                    _ => tr("It took too long to answer."),
                });
            }
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(40));
    };
    // What it left behind may still hold on to the other end.
    let wait = Duration::from_secs(5);
    let (Ok(Some(out)), Ok(Some(err))) = (out.recv_timeout(wait), err.recv_timeout(wait)) else {
        end();
        return Err(tr("It took too long to answer."));
    };
    if status.success() {
        return Ok(out);
    }
    let said = String::from_utf8_lossy(if err.is_empty() { &out } else { &err })
        .trim()
        .chars()
        .take(1600)
        .collect::<String>();
    Err(if said.is_empty() {
        status.to_string()
    } else {
        said
    })
}
/// Git without anything the repository would like to run along with it, or
/// that would hide something.
pub fn quiet(root: &Path) -> Command {
    calm(git::command(root))
}
fn calm(mut cmd: Command) -> Command {
    for setting in [
        "core.hooksPath=/dev/null",
        "core.untrackedCache=false",
        "gc.auto=0",
        "maintenance.auto=false",
    ] {
        cmd.args(["-c", setting]);
    }
    cmd.env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("LC_ALL", "C");
    cmd
}
/// Git that asks a server, and never a person.
pub fn online(root: &Path, extra: &[&str]) -> Command {
    let ssh = run(quiet(root).args(["config", "core.sshCommand"]), LOCAL);
    server(root, extra, ssh.map(|raw| line(&raw)).unwrap_or_default())
}
/// The same for what happens by itself: `dir` is an empty repository of ours,
/// so nothing the settings inside `root` name is run. Those can come from
/// anywhere, as with a repository that was unpacked and not cloned. How to get
/// in is what the person or the Mac says, also just for the folder `root` is in.
fn apart(dir: &Path, root: &Path, extra: &[&str]) -> Command {
    let args = ["config", "-z", "--show-scope", "--get-all"];
    let raw = run(quiet(root).args(args).arg("core.sshCommand"), LOCAL);
    server(dir, extra, trusted(&raw.unwrap_or_default()))
}
/// The last value that no repository gave, from `config -z --show-scope`.
pub fn trusted(raw: &[u8]) -> String {
    let fields: Vec<_> = raw.split(|&b| b == 0).collect();
    let own = |scope: &[u8]| matches!(scope, b"system" | b"global");
    let mut pairs = fields.as_chunks().0.iter().rev();
    let last = pairs.find(|[scope, _]| own(scope));
    last.map(|[_, value]| line(value)).unwrap_or_default()
}
fn server(root: &Path, extra: &[&str], ssh: String) -> Command {
    let mut cmd = quiet(root);
    for setting in ["http.lowSpeedLimit=1", "http.lowSpeedTime=60"] {
        cmd.args(["-c", setting]);
    }
    for setting in extra {
        cmd.args(["-c", setting]);
    }
    let ssh = std::env::var("GIT_SSH_COMMAND").unwrap_or(ssh);
    let ssh = if ssh.is_empty() { "ssh" } else { &ssh };
    cmd.env(
        "GIT_SSH_COMMAND",
        format!("{ssh} -o BatchMode=yes -o ConnectTimeout=15"),
    )
    .env("GIT_ASKPASS", "/usr/bin/false")
    .env("SSH_ASKPASS", "/usr/bin/false")
    .env("GCM_INTERACTIVE", "never")
    .env_remove("GIT_NO_LAZY_FETCH");
    cmd
}
fn ask(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    run(quiet(root).args(args), LOCAL)
}
pub fn line(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw)
        .trim_end_matches('\n')
        .to_owned()
}
fn place(raw: &[u8]) -> PathBuf {
    OsString::from_vec(raw.strip_suffix(b"\n").unwrap_or(raw).to_vec()).into()
}

/// Whether an address is one of GitHub, also by a name from `~/.ssh/config`.
#[cfg_attr(feature = "snapshots", allow(dead_code))]
pub fn is_github(root: &Path, url: &str) -> bool {
    let (host, ssh) = match url.split_once("://") {
        Some((scheme, _)) => {
            let Some(host) = url::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
            else {
                return false;
            };
            match scheme {
                "https" | "http" => (host, false),
                "ssh" | "git+ssh" => (host, true),
                _ => return false,
            }
        }
        None => match url.split_once(':') {
            Some((host, _)) if !host.contains('/') && !host.is_empty() => {
                (host.rsplit('@').next().unwrap_or(host).to_owned(), true)
            }
            _ => return false,
        },
    };
    let known = |host: &str| {
        let host = host.to_lowercase();
        matches!(&*host, "github.com" | "www.github.com" | "ssh.github.com")
            // GitHub Enterprise, as companies name theirs.
            || host.starts_with("github.")
                && !host.starts_with("github.com.")
                && host.matches('.').count() >= 2
    };
    if known(&host) {
        return true;
    }
    if !ssh || host.starts_with('-') {
        return false;
    }
    let mut cmd = Command::new("ssh");
    cmd.current_dir(root).args(["-G", "--", &host]);
    let said = run(&mut cmd, Duration::from_secs(5)).unwrap_or_default();
    String::from_utf8_lossy(&said)
        .lines()
        .filter_map(|l| l.strip_prefix("hostname "))
        .any(known)
}

/// Whether a folder only has what a tool makes again. Its name alone says it
/// for a few; for the rest there has to be a sign of the tool.
pub fn is_generated(dir: &Path) -> bool {
    let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if matches!(
        name,
        "node_modules"
            | "bower_components"
            | "__pycache__"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | ".tox"
            | ".nox"
            | ".next"
            | ".nuxt"
            | ".svelte-kit"
            | ".turbo"
            | ".parcel-cache"
            | ".gradle"
            | ".dart_tool"
            | ".sass-cache"
            | ".ipynb_checkpoints"
    ) {
        return true;
    }
    is_marked(dir) || is_built(dir, name)
}
fn is_marked(dir: &Path) -> bool {
    if dir.join("pyvenv.cfg").is_file() {
        return true;
    }
    let mut start = [0u8; 43];
    fs::File::open(dir.join("CACHEDIR.TAG"))
        .and_then(|mut f| f.read_exact(&mut start))
        .is_ok_and(|()| &start == b"Signature: 8a477f597d28d172789f06886806bc55")
}
fn is_built(dir: &Path, name: &str) -> bool {
    let Some(parent) = dir.parent() else {
        return false;
    };
    let beside: &[&str] = match name {
        "target" => &["Cargo.toml", "pom.xml", "build.sbt"],
        "build" => &[
            "package.json",
            "build.gradle",
            "build.gradle.kts",
            "CMakeLists.txt",
            "setup.py",
            "pyproject.toml",
            "pubspec.yaml",
            "meson.build",
        ],
        "dist" => &["package.json", "setup.py", "pyproject.toml"],
        "out" => &["package.json", "build.gradle", "build.gradle.kts"],
        "coverage" | ".output" | ".angular" => &["package.json"],
        "vendor" => &["composer.json", "go.mod"],
        "Pods" => &["Podfile"],
        ".build" => &["Package.swift"],
        "_build" => &["mix.exs", "dune-project"],
        "deps" => &["mix.exs"],
        "elm-stuff" => &["elm.json"],
        "DerivedData" => {
            return has_beside(parent, &[".xcodeproj", ".xcworkspace"])
                || parent.join("Package.swift").is_file();
        }
        "bin" | "obj" => return has_beside(parent, &[".csproj", ".fsproj", ".vbproj"]),
        _ => return false,
    };
    beside.iter().any(|file| parent.join(file).is_file())
}
fn has_beside(dir: &Path, endings: &[&str]) -> bool {
    fs::read_dir(dir).is_ok_and(|mut all| {
        all.any(|e| {
            e.is_ok_and(|e| {
                let name = e.file_name();
                endings
                    .iter()
                    .any(|end| name.as_bytes().ends_with(end.as_bytes()))
            })
        })
    })
}
/// What people put next to what was built, and no tool makes again.
fn is_personal(name: &str) -> bool {
    let name = name.to_lowercase();
    name.starts_with(".env")
        || [
            ".sqlite",
            ".sqlite3",
            ".db",
            ".db3",
            ".pem",
            ".p12",
            ".key",
            ".keystore",
            ".jks",
        ]
        .iter()
        .any(|end| name.ends_with(end))
}
fn is_litter(name: &str) -> bool {
    matches!(name, ".DS_Store" | "Thumbs.db") || name.ends_with(".pyc")
}
/// Files to keep of something Git ignores, one by one.
fn gather(root: &Path, inside: &Path, built: bool, keep: &mut Vec<PathBuf>) -> Kept<()> {
    let path = root.join(inside);
    let meta = path.symlink_metadata().map_err(doubt)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let kind = meta.file_type();
    if kind.is_dir() {
        // What tools fetch has thousands of files for tests with such names.
        if name == "node_modules" || is_marked(&path) && !is_built(&path, &name) {
            return Ok(());
        }
        let built = built || is_generated(&path);
        let mut any = false;
        for entry in fs::read_dir(&path).map_err(doubt)? {
            any = true;
            let name = entry.map_err(doubt)?.file_name();
            gather(root, &inside.join(name), built, keep)?
        }
        if !any && !built {
            keep.push(inside.to_owned())
        }
    } else if (kind.is_file() || kind.is_symlink())
        && !is_litter(&name)
        && (!built || is_personal(&name))
    {
        keep.push(inside.to_owned())
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ref {
    pub name: String,
    pub sha: String,
}
/// What there is to know about a repository before it goes.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub branch: Option<String>,
    pub head: Option<String>,
    /// As Git asks them, with what `insteadOf` makes of them.
    pub remotes: Vec<(String, String)>,
    /// Every branch, tag and note; not what was fetched.
    pub refs: Vec<Ref>,
    /// Files that are only here, from the root.
    pub keep: Vec<PathBuf>,
    pub modules: Vec<(PathBuf, Look)>,
    /// The remote to clone from.
    pub from: Option<String>,
    /// Differs when anything in it does.
    pub print: u64,
    /// What would be lost, where that is not a reason to stay.
    pub risk: Option<Skip>,
}

fn seconds(meta: &fs::Metadata) -> u64 {
    meta.mtime().max(0) as u64
}
#[derive(Default)]
struct Walk {
    last: u64,
    count: u64,
    /// Folders with a `.git` of their own.
    nested: Vec<PathBuf>,
}
/// Everything there is but what is generated, and Git's own.
fn walk(root: &Path) -> Kept<Walk> {
    let mut all = Walk::default();
    let mut queue = vec![root.to_owned()];
    while let Some(dir) = queue.pop() {
        if dir != root && dir.join(".git").symlink_metadata().is_ok() {
            all.nested.push(dir.clone())
        }
        for entry in fs::read_dir(&dir).map_err(doubt)? {
            let entry = entry.map_err(doubt)?;
            let name = entry.file_name();
            if name == ".git" || name == ".DS_Store" {
                continue;
            }
            let path = entry.path();
            let meta = path.symlink_metadata().map_err(doubt)?;
            all.count += 1;
            if meta.is_dir() {
                if is_generated(&path) {
                    continue;
                }
                queue.push(path)
            }
            all.last = all.last.max(seconds(&meta))
        }
    }
    Ok(all)
}
/// The last time Git did something here: commits, switches, fetches, adds.
fn git_activity(git: &Path) -> u64 {
    let newest = |dir: &Path| {
        let files = fs::read_dir(dir).into_iter().flatten().flatten();
        files
            .filter_map(|e| e.metadata().ok().filter(|m| m.is_file()))
            .map(|m| seconds(&m))
            .max()
            .unwrap_or(0)
    };
    ["", "logs", "logs/refs/heads", "refs/heads", "refs/tags"]
        .iter()
        .map(|part| newest(&git.join(part)))
        .max()
        .unwrap_or(0)
}
/// When a repository was used last: seen in Found, by Git, or by whoever
/// changed a file. Moving the folder counts as well.
pub fn last_use(root: &Path, visits: &[(PathBuf, u64)], seen: u64) -> Kept<u64> {
    let visited = visits.iter().filter(|(p, _)| p.starts_with(root));
    let visited = visited.map(|(_, at)| *at).max().unwrap_or(0);
    // The folders of pictures were all made a moment ago.
    #[cfg(all(feature = "snapshots", not(test)))]
    let moved = 0;
    #[cfg(any(not(feature = "snapshots"), test))]
    let moved = root.symlink_metadata().map_err(doubt)?.ctime().max(0) as u64;
    let git = git_activity(&root.join(".git"));
    let all = walk(root)?;
    Ok(visited.max(seen).max(moved).max(git).max(all.last))
}

/// What makes a folder one that may never go, whatever is in it.
fn is_protected(root: &Path, world: &World) -> bool {
    let inside = |p: &Path| p.starts_with(root);
    root.components().count() < 4
        || inside(home_dir())
        || inside(&world.store)
        || std::env::current_exe().is_ok_and(|p| inside(&p))
        || root.components().any(|c| {
            let c = c.as_os_str();
            c == ".Trash" || c == ".Trashes"
        })
        || world.places.iter().any(|p| p != root && inside(p))
}
/// Whether the folder is one that can go at all: a whole repository that
/// nobody else needs, and that nobody is using.
pub fn standing(root: &Path, id: &Path, world: &World) -> Kept<()> {
    if is_protected(root, world) {
        return Err(Skip::Protected);
    }
    let own = root.join(".git");
    if !own.symlink_metadata().is_ok_and(|m| m.is_dir())
        || !root.symlink_metadata().is_ok_and(|m| m.is_dir())
        || own.canonicalize().ok().as_deref() != Some(id)
    {
        return Err(Skip::Odd);
    }
    git::validate(root, id).map_err(|_| Skip::Odd)?;
    let trees = git::worktrees(
        &ask(root, &["worktree", "list", "--porcelain", "-z"]).map_err(Skip::Doubt)?,
    );
    if trees.len() > 1 {
        return Err(Skip::Worktrees(trees.len() - 1));
    }
    // One whose disk is not connected is not on that list for long.
    let known = fs::read_dir(own.join("worktrees")).map_or(0, |all| all.count());
    if known > 0 {
        return Err(Skip::Worktrees(known));
    }
    if trees.first().is_none_or(|t| t.bare || t.root != root) {
        return Err(Skip::Odd);
    }
    let modules = modules(root)?;
    for nested in walk(root)?.nested {
        let inside = nested.strip_prefix(root).unwrap_or(&nested);
        let known = |all: &[PathBuf]| all.iter().any(|m| m == inside);
        if !known(&modules) && !is_module(root, inside)? {
            return Err(Skip::Nested(inside.to_owned()));
        }
    }
    for other in world.others.iter().filter(|o| *o != root) {
        // Not one inside: that was looked for above, and may be a submodule.
        let file = other.join(".git/objects/info/alternates");
        let lent = fs::read(file).unwrap_or_default();
        let from = |l: &[u8]| {
            let at = other.join(".git/objects").join(place(l));
            at.canonicalize().is_ok_and(|p| p.starts_with(root))
        };
        if lent
            .split(|&b| b == b'\n')
            .any(|l| !l.is_empty() && from(l))
        {
            return Err(Skip::Lent(other.clone()));
        }
    }
    for lock in [
        "index.lock",
        "HEAD.lock",
        "config.lock",
        "packed-refs.lock",
        "shallow.lock",
    ] {
        if own.join(lock).symlink_metadata().is_ok() {
            return Err(Skip::Locked);
        }
    }
    free(root, world)
}
/// Whether nobody is using it, right now.
pub fn free(root: &Path, world: &World) -> Kept<()> {
    (world.free)(root)?;
    match using::steadily(root).map_err(Skip::Doubt)? {
        Some(name) => Err(Skip::Using(name)),
        None => Ok(()),
    }
}

/// One line of `git ls-files -v -s -z`: its letter, mode and path.
fn tracked(root: &Path) -> Kept<Vec<(u8, bool, PathBuf)>> {
    let raw = ask(root, &["ls-files", "-v", "-s", "-z"]).map_err(Skip::Doubt)?;
    raw.split(|&b| b == 0)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let tab = l.iter().position(|&b| b == b'\t');
            let tab = tab.ok_or_else(|| doubt("ls-files"))?;
            Ok((
                l[0],
                l[1..tab].starts_with(b" 160000 "),
                place(&l[tab + 1..]),
            ))
        })
        .collect()
}
/// The submodules that are here, and not only mentioned.
fn modules(root: &Path) -> Kept<Vec<PathBuf>> {
    let all = tracked(root)?.into_iter().filter(|(_, module, _)| *module);
    Ok(all
        .map(|(.., path)| path)
        .filter(|p| root.join(p).join(".git").symlink_metadata().is_ok())
        .collect())
}
/// Whether a folder with a `.git` is a submodule of a submodule.
fn is_module(root: &Path, inside: &Path) -> Kept<bool> {
    for around in inside.ancestors().skip(1) {
        if around.as_os_str().is_empty() {
            break;
        }
        let dir = root.join(around);
        if dir.join(".git").symlink_metadata().is_ok() {
            let rest = inside.strip_prefix(around).map_err(doubt)?;
            return Ok(modules(&dir)?.iter().any(|m| m == rest));
        }
    }
    Ok(false)
}

/// Branches, tags, remotes and where it is.
fn names(root: &Path) -> Kept<Look> {
    let refs = ask(
        root,
        &["for-each-ref", "--format=%(refname)%09%(objectname)"],
    )
    .map_err(Skip::Doubt)?;
    let refs = String::from_utf8(refs).map_err(doubt)?;
    let fetched = |name: &str| {
        ["refs/remotes/", "refs/prefetch/"]
            .iter()
            .any(|p| name.starts_with(p))
            || name == "refs/stash"
    };
    let refs = refs
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(name, _)| !fetched(name))
        .map(|(name, sha)| Ref {
            name: name.into(),
            sha: sha.into(),
        })
        .collect();
    let one = |args: &[&str]| {
        ask(root, args)
            .ok()
            .map(|raw| line(&raw))
            .filter(|l| !l.is_empty())
    };
    let mut remotes = vec![];
    let all = line(&ask(root, &["remote"]).map_err(Skip::Doubt)?);
    for name in all.lines() {
        if let Some(url) = one(&["remote", "get-url", "--", name]) {
            remotes.push((name.to_owned(), url))
        }
    }
    Ok(Look {
        branch: one(&["symbolic-ref", "--short", "-q", "HEAD"]),
        head: one(&["rev-parse", "--verify", "-q", "HEAD^{commit}"]),
        remotes,
        refs,
        ..Default::default()
    })
}

fn unfinished(git: &Path) -> Option<&'static str> {
    [
        ("MERGE_HEAD", "Merge"),
        ("rebase-merge", "Rebase"),
        ("rebase-apply", "Rebase"),
        ("REBASE_HEAD", "Rebase"),
        ("CHERRY_PICK_HEAD", "Cherry-pick"),
        ("REVERT_HEAD", "Revert"),
        ("sequencer", "Rebase"),
        ("BISECT_LOG", "Bisect"),
    ]
    .into_iter()
    .find(|(file, _)| git.join(file).symlink_metadata().is_ok())
    .map(|(_, what)| what)
}

/// What the folder has that no commit has. Finds the files to keep too.
fn whole(root: &Path) -> Kept<Look> {
    let git = place(&ask(root, &["rev-parse", "--absolute-git-dir"]).map_err(Skip::Doubt)?);
    if let Some(what) = unfinished(&git) {
        return Err(Skip::Unfinished(what));
    }
    let mut cmd = calm(git::careful(root).map_err(Skip::Doubt)?);
    cmd.args([
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignored=matching",
        // Each of them is looked at below, as carefully as this one.
        "--ignore-submodules=dirty",
        "--no-renames",
    ]);
    let status = run(&mut cmd, LOCAL).map_err(Skip::Doubt)?;
    let (mut changed, mut untracked, mut ignored) = (0, 0, vec![]);
    for l in status.split(|&b| b == 0).filter(|l| l.len() > 3) {
        match &l[..2] {
            b"!!" => ignored.push(place(&l[3..])),
            b"??" => untracked += 1,
            _ => changed += 1,
        }
    }
    let mut look = names(root)?;
    let files = tracked(root)?;
    let mut declared = HashSet::new();
    if files.iter().any(|(_, module, _)| *module) {
        let paths = ask(
            root,
            &[
                "config",
                "-z",
                "--file",
                ".gitmodules",
                "--get-regexp",
                r"^submodule\..*\.path$",
            ],
        )
        .unwrap_or_default();
        let paths = paths.split(|&b| b == 0);
        declared.extend(paths.filter_map(|l| {
            let at = l.iter().position(|&b| b == b'\n')?;
            Some(place(&l[at + 1..]))
        }));
    }
    let mut homes = HashSet::new();
    for (_, _, path) in files.iter().filter(|(_, module, _)| *module) {
        let inner = root.join(path);
        if inner.join(".git").symlink_metadata().is_err() {
            continue;
        }
        let within = |s: Skip| Skip::Module(path.clone(), Box::new(s));
        if !declared.contains(path) {
            // GitHub knows its name but not where it comes from.
            return Err(within(Skip::NoRemote));
        }
        let mut module = whole(&inner).map_err(within)?;
        look.keep
            .extend(module.keep.drain(..).map(|p| path.join(p)));
        let git = ask(&inner, &["rev-parse", "--absolute-git-dir"]).map_err(Skip::Doubt)?;
        homes.insert(place(&git).canonicalize().map_err(doubt)?);
        look.modules.push((path.clone(), module))
    }
    if changed > 0 {
        return Err(Skip::Changed(changed));
    }
    if untracked > 0 {
        return Err(Skip::Untracked(untracked));
    }
    // One that was taken out keeps its history here, maybe the only one.
    for home in stored_modules(&git.join("modules")) {
        if !home.canonicalize().is_ok_and(|p| homes.contains(&p)) {
            let name = home.strip_prefix(git.join("modules")).unwrap_or(&home);
            return Err(Skip::Module(name.to_owned(), Box::new(Skip::Odd)));
        }
    }
    for (tag, _, path) in &files {
        // Git was told not to look at these, so it would not say so either.
        // Those that a sparse checkout leaves out are not here.
        let out = tag.eq_ignore_ascii_case(&b's');
        if tag.is_ascii_lowercase() && !out || out && root.join(path).symlink_metadata().is_ok() {
            return Err(Skip::Hidden(path.clone()));
        }
    }
    let filters = |file: &Path| {
        let raw = fs::read(file).unwrap_or_default();
        String::from_utf8_lossy(&raw)
            .lines()
            .any(|l| !l.trim_start().starts_with('#') && l.contains("filter="))
    };
    let attributes = files.iter().map(|(.., p)| p);
    let attributes = attributes.filter(|p| p.file_name().is_some_and(|n| n == ".gitattributes"));
    if attributes.map(|p| root.join(p)).any(|p| filters(&p))
        || filters(&git.join("info/attributes"))
    {
        return Err(Skip::Filters);
    }
    let stashes = ask(root, &["stash", "list", "--format=%H"]).map_err(Skip::Doubt)?;
    let stashes = line(&stashes).lines().count();
    if stashes > 0 {
        return Err(Skip::Stashes(stashes));
    }
    for path in &ignored {
        gather(root, path, false, &mut look.keep)?
    }
    look.keep.sort();
    look.keep.dedup();
    Ok(look)
}
fn stored_modules(dir: &Path) -> Vec<PathBuf> {
    let mut all = vec![];
    let mut queue = vec![dir.to_owned()];
    while let Some(dir) = queue.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            if path.join("HEAD").is_file() {
                queue.push(path.join("modules"));
                all.push(path)
            } else {
                queue.push(path)
            }
        }
    }
    all
}
/// A number for how everything is. Not for how long: the same another day.
fn print(root: &Path, look: &Look) -> Kept<u64> {
    let mut all = std::hash::DefaultHasher::new();
    let mut add = |look: &Look| {
        (&look.branch, &look.head, &look.remotes, &look.keep).hash(&mut all);
        for r in &look.refs {
            (&r.name, &r.sha).hash(&mut all)
        }
        for path in &look.keep {
            if let Ok(m) = root.join(path).symlink_metadata() {
                (m.len(), m.mtime(), m.mtime_nsec()).hash(&mut all)
            }
        }
    };
    add(look);
    look.modules.iter().for_each(|(_, m)| add(m));
    let files = walk(root)?;
    (files.count, files.last).hash(&mut all);
    Ok(all.finish())
}
/// Everything about it that this Mac knows.
pub fn local(root: &Path, mode: Mode) -> Kept<Look> {
    let mut look = match (whole(root), mode) {
        (Ok(mut look), mode) => {
            if mode == Mode::Everything {
                look.keep.clear()
            }
            look
        }
        (Err(why), Mode::BackedUp) => return Err(why),
        // It may even be broken. That is one more reason to let it go.
        (Err(why), Mode::Everything) => Look {
            risk: Some(why),
            ..names(root).unwrap_or_default()
        },
    };
    look.print = print(root, &look)?;
    Ok(look)
}

/// What a remote has this very moment.
fn there(root: &Path, url: &str, world: &World) -> Result<HashSet<String>, String> {
    let aside = Aside::repository(root)?;
    let mut cmd = apart(&aside.0, root, world.extra);
    let raw = run(cmd.args(["ls-remote", "--", url]), world.patience)?;
    let text = String::from_utf8_lossy(&raw);
    let shas = text.lines().filter_map(|l| l.split_once('\t'));
    Ok(shas.map(|(sha, _)| sha.to_owned()).collect())
}
/// A folder that goes with what holds it.
struct Aside(PathBuf);
impl Drop for Aside {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Aside {
    fn new() -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("found-look-{}-{n}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Self(dir))
    }
    /// An empty repository whose objects are named as those of `root`.
    fn repository(root: &Path) -> Result<Self, String> {
        let aside = Self::new().map_err(|e| e.to_string())?;
        let format = line(&ask(root, &["rev-parse", "--show-object-format"])?);
        let init = ["init", "-q", "--bare", "--template=", "--object-format"];
        run(quiet(&aside.0).args(init).args([&format, "."]), LOCAL)?;
        Ok(aside)
    }
}
/// Commits that can be reached from these but not from those.
fn only_in(root: &Path, these: &[&str], than: &[String]) -> Result<Vec<String>, String> {
    let mut input = these.join("\n") + "\n";
    than.iter().for_each(|sha| input += &format!("^{sha}\n"));
    let mut cmd = quiet(root);
    cmd.args(["rev-list", "--stdin"]);
    let raw = feed(&mut cmd, input.into_bytes(), LOCAL)?;
    Ok(line(&raw).lines().map(str::to_owned).collect())
}
/// Which of these objects are here.
fn present(root: &Path, shas: &HashSet<String>) -> Result<Vec<String>, String> {
    let mut cmd = quiet(root);
    cmd.args(["cat-file", "--batch-check=%(objectname) %(objecttype)"]);
    let input = shas.iter().map(|s| format!("{s}\n")).collect::<String>();
    let raw = feed(&mut cmd, input.into_bytes(), LOCAL)?;
    let text = String::from_utf8_lossy(&raw);
    let commits = text.lines().filter_map(|l| l.split_once(' '));
    let commits = commits.filter(|(_, kind)| matches!(*kind, "commit" | "tag"));
    Ok(commits.map(|(sha, _)| sha.to_owned()).collect())
}
/// The history GitHub has now, beside the one that is here. Only commits, and
/// in a folder of its own, so that nothing changes in the repository.
fn history(root: &Path, hubs: &[String], world: &World) -> Result<Aside, String> {
    let own = |what: &str| -> Result<PathBuf, String> {
        let raw = ask(
            root,
            &["rev-parse", "--path-format=absolute", "--git-path", what],
        )?;
        Ok(place(&raw))
    };
    let objects = own("objects")?;
    let quoted = |p: &Path| -> Result<String, String> {
        let text = p.to_str().filter(|t| !t.contains('\n'));
        let text = text.ok_or_else(|| tr("Something unexpected went wrong."))?;
        Ok(format!(
            "\"{}\"",
            text.replace('\\', "\\\\").replace('"', "\\\"")
        ))
    };
    let io = |e: std::io::Error| e.to_string();
    let aside = Aside::repository(root)?;
    let dir = &aside.0;
    fs::write(
        dir.join("objects/info/alternates"),
        quoted(&objects)? + "\n",
    )
    .map_err(io)?;
    let shallow = own("shallow")?;
    if shallow.is_file() {
        fs::copy(shallow, dir.join("shallow")).map_err(io)?;
    }
    for (n, hub) in hubs.iter().enumerate() {
        let mut cmd = apart(dir, root, world.extra);
        cmd.args([
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--filter=tree:0",
            "--",
            hub,
        ]);
        for kind in ["heads", "tags"] {
            cmd.arg(format!("+refs/{kind}/*:refs/there/{n}/{kind}/*"));
        }
        run(&mut cmd, world.patience * 3)?;
    }
    Ok(aside)
}
/// Whether GitHub has every commit, asked now. Says which remote to clone from.
fn backed(root: &Path, look: &Look, world: &World) -> Kept<String> {
    let Some(head) = &look.head else {
        return Err(Skip::NoCommits);
    };
    if look.remotes.is_empty() {
        return Err(Skip::NoRemote);
    }
    let mut hubs: Vec<_> = look
        .remotes
        .iter()
        .filter(|(_, url)| (world.github)(root, url))
        .collect();
    if hubs.is_empty() {
        return Err(Skip::NotGitHub);
    }
    hubs.sort_by_key(|(name, _)| name != "origin");
    let mut has = HashSet::new();
    let mut trouble = None;
    let mut open = vec![];
    let mut first = None;
    for (name, url) in hubs {
        match there(root, url, world) {
            Ok(shas) => {
                has.extend(shas);
                open.push(url.clone());
                first.get_or_insert(name.clone());
            }
            Err(e) => trouble = trouble.or(Some(e)),
        }
    }
    let Some(first) = first else {
        return Err(Skip::Unreachable(trouble.unwrap_or_default()));
    };
    let here = Ref {
        name: "HEAD".into(),
        sha: head.clone(),
    };
    let tips: Vec<&Ref> = look.refs.iter().chain([&here]).collect();
    let rest: Vec<&Ref> = tips.into_iter().filter(|r| !has.contains(&r.sha)).collect();
    if rest.is_empty() {
        return Ok(first);
    }
    // A tag with words of its own is more than the commit it is on, and so is
    // whatever is no commit at all. Only the same one will do.
    let kinds = |sha: &str| ask(root, &["cat-file", "-t", sha]).map(|raw| line(&raw));
    for r in &rest {
        if kinds(&r.sha).map_err(Skip::Doubt)? != "commit" {
            return Err(match trouble {
                Some(e) => Skip::Unreachable(e),
                None => Skip::Unsaved(short(&r.name), 1),
            });
        }
    }
    let shas: Vec<&str> = rest.iter().map(|r| &*r.sha).collect();
    let known = present(root, &has).map_err(Skip::Doubt)?;
    if only_in(root, &shas, &known).is_ok_and(|left| left.is_empty()) {
        return Ok(first);
    }
    // GitHub has commits that were never fetched. These may be among them.
    let aside = history(root, &open, world).map_err(Skip::Unreachable)?;
    for r in rest {
        let left = [
            "rev-list",
            "--count",
            &r.sha,
            "--not",
            "--glob=refs/there/*",
        ];
        let left = line(&ask(&aside.0, &left).map_err(Skip::Doubt)?);
        let left: usize = left.parse().map_err(doubt)?;
        if left > 0 {
            return Err(match trouble {
                Some(e) => Skip::Unreachable(e),
                None => Skip::Unsaved(short(&r.name), left),
            });
        }
    }
    Ok(first)
}
fn short(name: &str) -> String {
    let cut = ["refs/heads/", "refs/tags/", "refs/"];
    let cut = cut.iter().find_map(|p| name.strip_prefix(p));
    cut.unwrap_or(name).to_owned()
}
/// Everything about it, also what GitHub knows.
pub fn whole_look(root: &Path, id: &Path, mode: Mode, world: &World) -> Kept<Look> {
    standing(root, id, world)?;
    let mut look = local(root, mode)?;
    if look.risk.is_some() {
        return Ok(look);
    }
    fn deep(root: &Path, look: &Look, world: &World) -> Kept<String> {
        let from = backed(root, look, world)?;
        for (path, module) in &look.modules {
            deep(&root.join(path), module, world)
                .map_err(|s| Skip::Module(path.clone(), Box::new(s)))?;
        }
        Ok(from)
    }
    match deep(root, &look, world) {
        Ok(from) => look.from = Some(from),
        Err(why) if mode == Mode::BackedUp => return Err(why),
        Err(why) => look.risk = Some(why),
    }
    Ok(look)
}
