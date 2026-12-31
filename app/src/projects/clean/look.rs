//! What a repository has that would be lost with it. Nothing in here changes
//! the repository, and whatever can't be found out counts as a reason to stay.
use super::*;
use std::{
    ffi::{OsStr, OsString},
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
pub(super) const LOCAL: Duration = Duration::from_secs(90);

/// Why a repository stays.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Skip {
    Never,
    /// When it was used last, and how many days have to pass.
    Recent(u64, u32),
    Open,
    /// Someone put it, or a folder inside of it, in the menu bar.
    Pinned,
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
    /// Only about a worktree: it is the folder the others come from.
    Main,
    /// Somebody locked it, so that it stays.
    Kept,
    HasModule(PathBuf),
    /// A file that Git ignores, and nothing makes again.
    Ignored(PathBuf),
    /// So many commits are in no branch.
    Loose(usize),
    /// Per-worktree Git configuration or sparse/exclude rules.
    OwnConfig,
}
pub(super) type Kept<T> = Result<T, Skip>;
pub(super) fn doubt(e: impl std::fmt::Display) -> Skip {
    Skip::Doubt(e.to_string())
}

/// Run a command for so long at most. Everything it started ends with it.
pub fn run(cmd: &mut Command, limit: Duration) -> Result<Vec<u8>, String> {
    feed(cmd, vec![], limit)
}
fn feed(cmd: &mut Command, input: Vec<u8>, limit: Duration) -> Result<Vec<u8>, String> {
    let has_input = !input.is_empty();
    let mut child = cmd
        .stdin(if has_input {
            Stdio::piped()
        } else {
            Stdio::null()
        })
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
    if has_input {
        let mut stdin = child.stdin.take();
        std::thread::spawn(move || stdin.as_mut().map(|to| to.write_all(&input)));
    }
    let read = |from: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut data = vec![];
            let whole = from.is_some_and(|mut f| f.read_to_end(&mut data).is_ok());
            let _ = tx.send(whole.then_some(data));
        });
        rx
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = done_tx.send(child.wait());
    });
    let status = match done_rx.recv_timeout(limit) {
        Ok(Ok(status)) => status,
        Ok(Err(e)) => {
            end();
            return Err(e.to_string());
        }
        Err(_) => {
            end();
            // Wait briefly for the waiter thread to reap the killed child.
            let _ = done_rx.recv_timeout(Duration::from_secs(2));
            return Err(tr("It took too long to answer."));
        }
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
pub(super) fn calm(mut cmd: Command) -> Command {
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
fn trusted_ssh(root: &Path) -> String {
    let args = ["config", "-z", "--show-scope", "--get-all", "core.sshCommand"];
    let raw = run(quiet(root).args(args), LOCAL);
    trusted(&raw.unwrap_or_default())
}
fn apart_with(dir: &Path, extra: &[&str], ssh: &str) -> Command {
    server(dir, extra, ssh.to_owned())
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
pub(super) fn ask(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    run(quiet(root).args(args), LOCAL)
}
pub fn line(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw)
        .trim_end_matches('\n')
        .to_owned()
}
pub(super) fn place(raw: &[u8]) -> PathBuf {
    OsString::from_vec(raw.strip_suffix(b"\n").unwrap_or(raw).to_vec()).into()
}
/// Exact path from `-z` NUL-delimited Git output, preserving trailing newlines.
pub(super) fn raw_path(raw: &[u8]) -> PathBuf {
    OsString::from_vec(raw.to_vec()).into()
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

const M_TARGET: u16 = 1 << 0;
const M_PACKAGE_JSON: u16 = 1 << 1;
const M_GRADLE: u16 = 1 << 2;
const M_PY: u16 = 1 << 3;
const M_BUILD_OTHER: u16 = 1 << 4;
const M_VENDOR: u16 = 1 << 5;
const M_PODS: u16 = 1 << 6;
const M_SWIFT: u16 = 1 << 7;
const M_MIX: u16 = 1 << 8;
const M_DUNE: u16 = 1 << 9;
const M_ELM: u16 = 1 << 10;
const M_XCODE: u16 = 1 << 11;
const M_DOTNET: u16 = 1 << 12;

fn is_generated_name(name: &[u8]) -> bool {
    matches!(
        name,
        b"node_modules"
            | b"bower_components"
            | b"__pycache__"
            | b".pytest_cache"
            | b".mypy_cache"
            | b".ruff_cache"
            | b".tox"
            | b".nox"
            | b".next"
            | b".nuxt"
            | b".svelte-kit"
            | b".turbo"
            | b".parcel-cache"
            | b".gradle"
            | b".dart_tool"
            | b".sass-cache"
            | b".ipynb_checkpoints"
    )
}
fn marker_bits(dir: &Path, name: &[u8], is_dir: bool, is_symlink: bool) -> u16 {
    let mut bits = 0u16;
    if name.ends_with(b".xcodeproj") || name.ends_with(b".xcworkspace") {
        bits |= M_XCODE;
    }
    if name.ends_with(b".csproj") || name.ends_with(b".fsproj") || name.ends_with(b".vbproj") {
        bits |= M_DOTNET;
    }
    if !is_dir {
        let file_bit = match name {
            b"Cargo.toml" | b"pom.xml" | b"build.sbt" => M_TARGET,
            b"package.json" => M_PACKAGE_JSON,
            b"build.gradle" | b"build.gradle.kts" => M_GRADLE,
            b"setup.py" | b"pyproject.toml" => M_PY,
            b"CMakeLists.txt" | b"pubspec.yaml" | b"meson.build" => M_BUILD_OTHER,
            b"composer.json" | b"go.mod" => M_VENDOR,
            b"Podfile" => M_PODS,
            b"Package.swift" => M_SWIFT,
            b"mix.exs" => M_MIX,
            b"dune-project" => M_DUNE,
            b"elm.json" => M_ELM,
            _ => 0,
        };
        if file_bit != 0 && (!is_symlink || dir.join(OsStr::from_bytes(name)).is_file()) {
            bits |= file_bit;
        }
    }
    bits
}
fn is_built_by_markers(name: &[u8], m: u16) -> bool {
    match name {
        b"target" => m & M_TARGET != 0,
        b"build" => m & (M_PACKAGE_JSON | M_GRADLE | M_PY | M_BUILD_OTHER) != 0,
        b"dist" => m & (M_PACKAGE_JSON | M_PY) != 0,
        b"out" => m & (M_PACKAGE_JSON | M_GRADLE) != 0,
        b"coverage" | b".output" | b".angular" => m & M_PACKAGE_JSON != 0,
        b"vendor" => m & M_VENDOR != 0,
        b"Pods" => m & M_PODS != 0,
        b".build" => m & M_SWIFT != 0,
        b"_build" => m & (M_MIX | M_DUNE) != 0,
        b"deps" => m & M_MIX != 0,
        b"elm-stuff" => m & M_ELM != 0,
        b"DerivedData" => m & (M_XCODE | M_SWIFT) != 0,
        b"bin" | b"obj" => m & M_DOTNET != 0,
        _ => false,
    }
}
fn has_cachedir_signature(file: &Path) -> bool {
    let mut start = [0u8; 43];
    fs::File::open(file)
        .and_then(|mut f| f.read_exact(&mut start))
        .is_ok_and(|()| &start == b"Signature: 8a477f597d28d172789f06886806bc55")
}

/// Whether a folder only has what a tool makes again. Its name alone says it
/// for a few; for the rest there has to be a sign of the tool.
#[cfg(test)]
pub fn is_generated(dir: &Path) -> bool {
    let Some(name) = dir.file_name() else {
        return false;
    };
    if is_generated_name(name.as_bytes()) {
        return true;
    }
    is_marked(dir) || name.to_str().is_some_and(|n| is_built(dir, n))
}
#[cfg(test)]
fn is_marked(dir: &Path) -> bool {
    dir.join("pyvenv.cfg").is_file() || has_cachedir_signature(&dir.join("CACHEDIR.TAG"))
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
#[inline]
fn starts_with_ignore_ascii_case(s: &[u8], prefix: &[u8]) -> bool {
    s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}
#[inline]
fn ends_with_ignore_ascii_case(s: &[u8], suffix: &[u8]) -> bool {
    s.len() >= suffix.len() && s[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}
/// What people put next to what was built, and no tool makes again.
fn is_personal(name: &[u8]) -> bool {
    starts_with_ignore_ascii_case(name, b".env")
        || [
            b".sqlite".as_slice(),
            b".sqlite3",
            b".db",
            b".db3",
            b".pem",
            b".p12",
            b".key",
            b".keystore",
            b".jks",
        ]
        .iter()
        .any(|end| ends_with_ignore_ascii_case(name, end))
}
fn is_litter(name: &[u8]) -> bool {
    matches!(name, b".DS_Store" | b"Thumbs.db") || name.ends_with(b".pyc")
}
/// Files to keep of something Git ignores, one by one.
pub(super) fn gather(root: &Path, inside: &Path, keep: &mut Vec<PathBuf>) -> Kept<()> {
    let path = root.join(inside);
    let meta = path.symlink_metadata().map_err(doubt)?;
    let kind = meta.file_type();
    let name_bytes = path.file_name().unwrap_or_default().as_bytes();
    if kind.is_dir() {
        let dir_is_built = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| is_built(&path, n));
        gather_dir(root, inside, name_bytes, dir_is_built, false, keep)
    } else if (kind.is_file() || kind.is_symlink()) && !is_litter(name_bytes) {
        keep.push(inside.to_owned());
        Ok(())
    } else {
        Ok(())
    }
}
fn gather_dir(
    root: &Path,
    inside: &Path,
    name: &[u8],
    dir_is_built: bool,
    parent_built: bool,
    keep: &mut Vec<PathBuf>,
) -> Kept<()> {
    // What tools fetch has thousands of files for tests with such names.
    if name == b"node_modules" {
        return Ok(());
    }
    let path = root.join(inside);
    let mut any = false;
    let mut marked = false;
    let mut markers = 0u16;
    let mut files = Vec::new();
    let mut subdirs = Vec::new();

    for entry in fs::read_dir(&path).map_err(doubt)? {
        let entry = entry.map_err(doubt)?;
        any = true;
        let kind = entry.file_type().map_err(doubt)?;
        let fname = entry.file_name();
        let bytes = fname.as_bytes();
        let is_dir = kind.is_dir();
        let is_symlink = kind.is_symlink();
        if (bytes == b"pyvenv.cfg"
            && (kind.is_file() || (is_symlink && path.join(&fname).is_file())))
            || (bytes == b"CACHEDIR.TAG"
                && !is_dir
                && has_cachedir_signature(&path.join(&fname)))
        {
            marked = true;
        }
        markers |= marker_bits(&path, bytes, is_dir, is_symlink);
        if is_dir {
            subdirs.push(fname);
        } else if kind.is_file() || is_symlink {
            files.push(fname);
        }
    }

    if marked && !dir_is_built {
        return Ok(());
    }
    let built = parent_built || marked || dir_is_built || is_generated_name(name);
    if !any && !built {
        keep.push(inside.to_owned());
        return Ok(());
    }
    for fname in files {
        let bytes = fname.as_bytes();
        if !is_litter(bytes) && (!built || is_personal(bytes)) {
            keep.push(inside.join(fname));
        }
    }
    for sub in subdirs {
        let sub_bytes = sub.as_bytes();
        let sub_is_built = is_built_by_markers(sub_bytes, markers);
        gather_dir(root, &inside.join(&sub), sub_bytes, sub_is_built, built, keep)?;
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
pub(super) struct Walk {
    pub last: u64,
    pub count: u64,
    /// Folders with a `.git` of their own.
    pub nested: Vec<PathBuf>,
}
/// Everything there is but what is generated, and Git's own.
/// Uses `read_dir_bulk` and single-pass entry inspection so `.git`,
/// `pyvenv.cfg`, `CACHEDIR.TAG`, and sibling build markers need no extra syscalls.
pub(super) fn walk(root: &Path) -> Kept<Walk> {
    let mut all = Walk::default();
    let mut queue = vec![(root.to_owned(), 0u64)];
    let mut subdirs: Vec<(OsString, u64)> = Vec::new();
    while let Some((dir, dir_mtime)) = queue.pop() {
        let is_root = dir == root;
        let mut has_git = false;
        let mut marked = false;
        let mut markers = 0u16;
        let mut local_count = 0u64;
        let mut local_last = 0u64;
        subdirs.clear();

        found_core::sys::read_dir_bulk(&dir, found_core::sys::ScanMode::Search, |item| {
            let name = item.name;
            if name == b".git" {
                has_git = true;
                return true;
            }
            if name == b".DS_Store" {
                return true;
            }
            if !is_root
                && ((name == b"pyvenv.cfg"
                    && !item.is_dir
                    && (!item.is_symlink || dir.join("pyvenv.cfg").is_file()))
                    || (name == b"CACHEDIR.TAG"
                        && !item.is_dir
                        && has_cachedir_signature(&dir.join("CACHEDIR.TAG"))))
            {
                marked = true;
            }
            markers |= marker_bits(&dir, name, item.is_dir, item.is_symlink);
            let mtime = (item.modified.max(0) as u64) / 1000;
            if item.is_dir {
                subdirs.push((OsString::from_vec(name.to_vec()), mtime));
            } else {
                local_count += 1;
                local_last = local_last.max(mtime);
            }
            true
        })
        .map_err(doubt)?;

        if !is_root && marked {
            continue;
        }
        if !is_root {
            all.last = all.last.max(dir_mtime);
            if has_git {
                all.nested.push(dir.clone());
            }
        }
        all.count += local_count;
        all.last = all.last.max(local_last);
        for (sub_name, sub_mtime) in subdirs.drain(..) {
            all.count += 1;
            let bytes = sub_name.as_bytes();
            if is_generated_name(bytes) || is_built_by_markers(bytes, markers) {
                continue;
            }
            queue.push((dir.join(sub_name), sub_mtime));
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
/// When a repository was used last, also returning the tree walk when performed.
/// When `short_circuit_today` is true and non-walk signals are already within
/// the last 24h, skips `walk(root)` since neither `is_due()` nor `"Today"` changes.
pub(super) fn last_use_with_walk(
    root: &Path,
    visits: &[(PathBuf, u64)],
    seen: u64,
    short_circuit_today: bool,
) -> Kept<(u64, Option<Walk>)> {
    last_use_in(root, &root.join(".git"), visits, seen, short_circuit_today)
}
/// The same for a folder that has its part of Git somewhere else.
pub(super) fn last_use_in(
    root: &Path,
    git: &Path,
    visits: &[(PathBuf, u64)],
    seen: u64,
    short_circuit_today: bool,
) -> Kept<(u64, Option<Walk>)> {
    let visited = visits.iter().filter(|(p, _)| p.starts_with(root));
    let visited = visited.map(|(_, at)| *at).max().unwrap_or(0);
    // The folders of pictures were all made a moment ago.
    #[cfg(all(feature = "snapshots", not(test)))]
    let moved = 0;
    #[cfg(any(not(feature = "snapshots"), test))]
    let moved = root.symlink_metadata().map_err(doubt)?.ctime().max(0) as u64;
    let git = git_activity(git);
    let quick = visited.max(seen).max(moved).max(git);
    if short_circuit_today && now().saturating_sub(quick) < 86400 {
        return Ok((quick, None));
    }
    let all = walk(root)?;
    let last = quick.max(all.last);
    Ok((last, Some(all)))
}
/// When a repository was used last: seen in Found, by Git, or by whoever
/// changed a file. Moving the folder counts as well.
#[cfg(test)]
pub fn last_use(root: &Path, visits: &[(PathBuf, u64)], seen: u64) -> Kept<u64> {
    last_use_with_walk(root, visits, seen, false).map(|(last, _)| last)
}

pub(super) type UsingSnapshot = Result<HashMap<PathBuf, Option<String>>, String>;

enum UsingMode<'a> {
    Live,
    Snapshot(&'a UsingSnapshot),
    /// Checks Found's own open tabs/busy state, leaving live `using::steadily()`
    /// to run once right after `same(&root)` before removal.
    SkipUsing,
}

struct Standing {
    files: Vec<(u8, bool, PathBuf)>,
    walk: Walk,
}

/// What makes a folder one that may never go, whatever is in it.
pub(super) fn is_protected(root: &Path, world: &World) -> bool {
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
/// Standing check without `using::steadily()`, used by `keep::take()` right
/// before `same(&root)` + fresh live `free(&root, world)`.
pub fn standing_without_using(root: &Path, id: &Path, world: &World) -> Kept<()> {
    standing_inner(root, id, world, None, UsingMode::SkipUsing).map(drop)
}
fn standing_inner(
    root: &Path,
    id: &Path,
    world: &World,
    pre_walk: Option<Walk>,
    using: UsingMode<'_>,
) -> Kept<Standing> {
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
    let files = tracked(root)?;
    let modules = modules_from(root, &files);
    let walked = match pre_walk {
        Some(w) => w,
        None => walk(root)?,
    };
    for nested in &walked.nested {
        let inside = nested.strip_prefix(root).unwrap_or(nested);
        let known = |all: &[PathBuf]| all.iter().any(|m| m == inside);
        if !known(&modules) && !is_module(root, inside)? {
            return Err(Skip::Nested(inside.to_owned()));
        }
    }
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let lends = |p: &PathBuf| p.starts_with(&canon_root) || p.starts_with(root);
    if let Some(alts) = &world.alternates {
        for (other, targets) in alts.iter().filter(|(o, _)| o != root) {
            if targets.iter().any(lends) {
                return Err(Skip::Lent(other.clone()));
            }
        }
    } else {
        for other in world.others.iter().filter(|o| *o != root) {
            // Not one inside: that was looked for above, and may be a submodule.
            let file = other.join(".git/objects/info/alternates");
            let lent = fs::read(file).unwrap_or_default();
            if parse_alternates(other, &lent).iter().any(lends) {
                return Err(Skip::Lent(other.clone()));
            }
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
    match using {
        UsingMode::Live => free(root, world)?,
        UsingMode::SkipUsing => (world.free)(root)?,
        UsingMode::Snapshot(snap) => {
            (world.free)(root)?;
            match snap {
                Ok(map) => match map.get(root) {
                    Some(Some(name)) => return Err(Skip::Using(name.clone())),
                    Some(None) => {}
                    None => {
                        if let Some(name) = using::steadily(root).map_err(Skip::Doubt)? {
                            return Err(Skip::Using(name));
                        }
                    }
                },
                Err(e) => return Err(Skip::Doubt(e.clone())),
            }
        }
    }
    Ok(Standing {
        files,
        walk: walked,
    })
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
pub(super) fn tracked(root: &Path) -> Kept<Vec<(u8, bool, PathBuf)>> {
    let raw = ask(root, &["ls-files", "-v", "-s", "-z"]).map_err(Skip::Doubt)?;
    raw.split(|&b| b == 0)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let tab = l.iter().position(|&b| b == b'\t');
            let tab = tab.ok_or_else(|| doubt("ls-files"))?;
            Ok((
                l[0],
                l[1..tab].starts_with(b" 160000 "),
                raw_path(&l[tab + 1..]),
            ))
        })
        .collect()
}
/// The submodules that are here, and not only mentioned.
fn modules_from(root: &Path, files: &[(u8, bool, PathBuf)]) -> Vec<PathBuf> {
    files
        .iter()
        .filter(|(_, module, _)| *module)
        .map(|(.., path)| path)
        .filter(|p| root.join(p).join(".git").symlink_metadata().is_ok())
        .cloned()
        .collect()
}
fn modules(root: &Path) -> Kept<Vec<PathBuf>> {
    Ok(modules_from(root, &tracked(root)?))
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

/// Branches, tags, remotes and where it is, plus whether `refs/stash` exists.
fn names(root: &Path) -> Kept<(Look, bool)> {
    let raw_refs = ask(
        root,
        &["for-each-ref", "--format=%(refname)%09%(objectname)"],
    )
    .map_err(Skip::Doubt)?;
    let raw_refs = String::from_utf8(raw_refs).map_err(doubt)?;
    let mut has_stash = false;
    let mut refs = Vec::new();
    for (name, sha) in raw_refs.lines().filter_map(|l| l.split_once('\t')) {
        if name == "refs/stash" {
            has_stash = true;
            continue;
        }
        if name.starts_with("refs/remotes/") || name.starts_with("refs/prefetch/") {
            continue;
        }
        refs.push(Ref {
            name: name.into(),
            sha: sha.into(),
        });
    }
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
    Ok((
        Look {
            branch: one(&["symbolic-ref", "--short", "-q", "HEAD"]),
            head: one(&["rev-parse", "--verify", "-q", "HEAD^{commit}"]),
            remotes,
            refs,
            ..Default::default()
        },
        has_stash,
    ))
}

pub(in crate::projects) fn unfinished(git: &Path) -> Option<&'static str> {
    [
        ("MERGE_HEAD", "Merge"),
        ("rebase-merge", "Rebase"),
        ("rebase-apply", "Rebase"),
        ("REBASE_HEAD", "Rebase"),
        ("CHERRY_PICK_HEAD", "Cherry-pick"),
        ("REVERT_HEAD", "Revert"),
        ("sequencer", "Rebase"),
        ("BISECT_LOG", "Bisect"),
        ("BISECT_START", "Bisect"),
        ("BISECT_HEAD", "Bisect"),
    ]
    .into_iter()
    .find(|(file, _)| git.join(file).symlink_metadata().is_ok())
    .map(|(_, what)| what)
}

/// How many files changed and how many Git does not know, and what it ignores.
pub(super) fn loose(root: &Path) -> Kept<(usize, usize, Vec<PathBuf>)> {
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
            b"!!" => ignored.push(raw_path(&l[3..])),
            b"??" => untracked += 1,
            _ => changed += 1,
        }
    }
    Ok((changed, untracked, ignored))
}
/// What the folder has that no commit has. Finds the files to keep too.
fn whole(root: &Path, pre_files: Option<&[(u8, bool, PathBuf)]>) -> Kept<Look> {
    let git = place(&ask(root, &["rev-parse", "--absolute-git-dir"]).map_err(Skip::Doubt)?);
    if let Some(what) = unfinished(&git) {
        return Err(Skip::Unfinished(what));
    }
    let (changed, untracked, ignored) = loose(root)?;
    let (mut look, has_stash) = names(root)?;
    let owned_files;
    let files = match pre_files {
        Some(f) => f,
        None => {
            owned_files = tracked(root)?;
            &owned_files
        }
    };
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
            Some(raw_path(&l[at + 1..]))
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
        let mut module = whole(&inner, None).map_err(within)?;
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
    for (tag, _, path) in files {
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
    if has_stash {
        let stashes = ask(root, &["stash", "list", "--format=%H"]).map_err(Skip::Doubt)?;
        let stashes = line(&stashes).lines().count();
        if stashes > 0 {
            return Err(Skip::Stashes(stashes));
        }
    }
    for path in &ignored {
        gather(root, path, &mut look.keep)?
    }
    look.keep.sort();
    look.keep.dedup();
    Ok(look)
}
pub(super) fn stored_modules(dir: &Path) -> Vec<PathBuf> {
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
fn print(root: &Path, look: &Look, pre_walk: Option<&Walk>) -> Kept<u64> {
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
    let owned_walk;
    let files = match pre_walk {
        Some(w) => w,
        None => {
            owned_walk = walk(root)?;
            &owned_walk
        }
    };
    (files.count, files.last).hash(&mut all);
    Ok(all.finish())
}
/// Everything about it that this Mac knows.
pub fn local(root: &Path, mode: Mode) -> Kept<Look> {
    local_inner(root, mode, None, None, true)
}
fn local_inner(
    root: &Path,
    mode: Mode,
    pre_files: Option<&[(u8, bool, PathBuf)]>,
    pre_walk: Option<&Walk>,
    need_print: bool,
) -> Kept<Look> {
    let mut look = match (whole(root, pre_files), mode) {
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
            ..names(root).map(|(l, _)| l).unwrap_or_default()
        },
    };
    if need_print {
        look.print = print(root, &look, pre_walk)?;
    }
    Ok(look)
}

/// What a remote has this very moment, using a shared bare repo and trusted ssh.
fn there(aside: &Path, url: &str, ssh: &str, world: &World) -> Result<HashSet<String>, String> {
    let mut cmd = apart_with(aside, world.extra, ssh);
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
fn history_into(
    dir: &Path,
    root: &Path,
    hubs: &[String],
    ssh: &str,
    world: &World,
) -> Result<(), String> {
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
        let mut cmd = apart_with(dir, world.extra, ssh);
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
    Ok(())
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
    let aside = Aside::repository(root).map_err(Skip::Unreachable)?;
    let ssh = trusted_ssh(root);
    let mut has = HashSet::new();
    let mut trouble = None;
    let mut open = vec![];
    let mut first = None;
    for (name, url) in hubs {
        match there(&aside.0, url, &ssh, world) {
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
    let mut cmd = quiet(root);
    cmd.args(["cat-file", "--batch-check=%(objecttype)"]);
    let input: String = rest.iter().map(|r| format!("{}\n", r.sha)).collect();
    let raw = feed(&mut cmd, input.into_bytes(), LOCAL).map_err(Skip::Doubt)?;
    let text = String::from_utf8_lossy(&raw);
    let mut kinds = text.lines();
    for r in &rest {
        let kind = kinds.next().ok_or_else(|| doubt("cat-file"))?;
        if kind.contains(' ') {
            return Err(doubt(kind));
        }
        if kind != "commit" {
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
    history_into(&aside.0, root, &open, &ssh, world).map_err(Skip::Unreachable)?;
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
/// Everything about it, also what GitHub knows (including `print` for deletion).
pub fn whole_look(root: &Path, id: &Path, mode: Mode, world: &World) -> Kept<Look> {
    whole_look_inner(root, id, mode, world, None, UsingMode::Live, true)
}
/// Read-only inspection for `judge()` / `review()`: reuses a prior `Walk` and
/// optional batched `UsingSnapshot`, and skips computing `print()`.
pub(super) fn judge_look(
    root: &Path,
    id: &Path,
    mode: Mode,
    world: &World,
    pre_walk: Option<Walk>,
    using: Option<&UsingSnapshot>,
) -> Kept<Look> {
    let mode_using = match using {
        Some(snap) => UsingMode::Snapshot(snap),
        None => UsingMode::Live,
    };
    whole_look_inner(root, id, mode, world, pre_walk, mode_using, false)
}
fn whole_look_inner(
    root: &Path,
    id: &Path,
    mode: Mode,
    world: &World,
    pre_walk: Option<Walk>,
    using: UsingMode<'_>,
    need_print: bool,
) -> Kept<Look> {
    let st = standing_inner(root, id, world, pre_walk, using)?;
    let mut look = local_inner(root, mode, Some(&st.files), Some(&st.walk), need_print)?;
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
