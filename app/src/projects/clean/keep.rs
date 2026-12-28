//! Taking a repository away, and bringing it back. What is needed for that is
//! on the disk before the first file goes, so quitting at any moment leaves
//! either the repository or a way back to it.
use super::*;
use look::{Look, Ref, line, online, quiet, run};
use std::{
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
};

const LOCAL: Duration = Duration::from_secs(600);
/// A big repository takes a while. One that says nothing is given up sooner.
const CLONE: Duration = Duration::from_secs(2 * 60 * 60);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Stage {
    /// What has to be kept is being copied. The repository is still whole.
    Keeping,
    /// It is on its way out, in one step.
    Removing,
    /// It is being deleted, file by file.
    Deleting,
    Gone,
    /// It is being cloned again, beside its place.
    Returning,
}
type Identity = (u64, u64);
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    #[serde(skip)]
    dir: PathBuf,
    pub id: PathBuf,
    pub root: PathBuf,
    pub title: String,
    pub stage: Stage,
    pub mode: Mode,
    pub at: u64,
    pub size: u64,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub from: Option<String>,
    remotes: Vec<(String, String)>,
    refs: Vec<Ref>,
    modules: bool,
    format: String,
    pub keep: Vec<PathBuf>,
    /// The folder itself, to tell it from another one at the same place.
    identity: Identity,
    /// Where it waits to be deleted, or where it is put together again.
    beside: Option<PathBuf>,
    returned: Option<Identity>,
    pub trash: Option<PathBuf>,
    /// Cached Trash presence, refreshed off the UI thread so render frames never `lstat`.
    #[serde(skip)]
    pub(super) in_trash: bool,
}

fn identity(path: &Path) -> Option<Identity> {
    let meta = path.symlink_metadata().ok()?;
    Some((meta.dev(), meta.ino()))
}
fn is_there(path: &Path) -> bool {
    // Whatever can't be told counts as something.
    !matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}
fn private(dir: &Path) -> std::io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}
fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Record {
    /// On the disk for sure when this returns.
    fn write(&self) -> Result<(), String> {
        let tmp = self.dir.join("record.tmp");
        let save = || -> std::io::Result<()> {
            let mut file = fs::File::options()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)?;
            file.write_all(&serde_json::to_vec_pretty(self)?)?;
            file.sync_all()?;
            fs::rename(&tmp, self.dir.join("record.json"))?;
            fs::File::open(&self.dir)?.sync_all()
        };
        save().map_err(text)
    }
    fn read(dir: PathBuf) -> Option<Self> {
        let raw = fs::read(dir.join("record.json")).ok()?;
        let mut record: Self = serde_json::from_slice(&raw).ok()?;
        record.dir = dir;
        Some(record)
    }
    fn forget(&self) {
        let _ = remove(&self.dir);
    }
    /// Its files, for someone who wants to look at them.
    pub fn files(&self) -> PathBuf {
        self.dir.join("files")
    }
    pub fn matches(&self, words: &str) -> bool {
        let all = format!("{} {}", self.title, self.root.display()).to_lowercase();
        words.split_whitespace().all(|w| all.contains(w))
    }
    /// Whether there is somewhere to clone it from.
    pub fn is_cloneable(&self) -> bool {
        self.source().is_some()
    }
    fn source(&self) -> Option<&(String, String)> {
        let named = |name: &str| self.remotes.iter().find(|(n, _)| n == name);
        self.from
            .as_deref()
            .and_then(named)
            .or_else(|| named("origin"))
            .or(self.remotes.first())
    }
    /// Whether the folder can come back out of the Trash.
    pub fn is_in_trash(&self) -> bool {
        self.trash
            .as_deref()
            .is_some_and(|p| identity(p) == Some(self.identity))
    }
    #[cfg(feature = "snapshots")]
    pub fn named(root: PathBuf, title: &str, size: u64, at: u64) -> Self {
        Self {
            dir: PathBuf::new(),
            id: root.join(".git"),
            root,
            title: title.into(),
            stage: Stage::Gone,
            mode: Mode::BackedUp,
            at,
            size,
            branch: Some("main".into()),
            head: None,
            from: Some("origin".into()),
            remotes: vec![("origin".into(), "https://github.com/x/y".into())],
            refs: vec![],
            modules: false,
            format: "sha1".into(),
            keep: vec![],
            identity: (0, 0),
            beside: None,
            returned: None,
            trash: None,
            in_trash: false,
        }
    }
}

const CLONE_NOFOLLOW: u32 = 0x0001;
unsafe extern "C" {
    fn clonefile(src: *const libc::c_char, dst: *const libc::c_char, flags: u32) -> libc::c_int;
}
fn c_path(path: &Path) -> std::io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| std::io::ErrorKind::InvalidInput.into())
}

/// One file or link with its dates and rights. Never over another one.
pub(super) fn copy_one(
    from: &Path,
    to: &Path,
    bufs: &mut Option<(Vec<u8>, Vec<u8>)>,
) -> std::io::Result<()> {
    let meta = from.symlink_metadata()?;
    if meta.is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    if !meta.is_file() {
        return Err(std::io::Error::other("copy"));
    }
    let (c_from, c_to) = (c_path(from)?, c_path(to)?);
    // On the same APFS volume this clones data and metadata atomically in one
    // syscall, failing with EEXIST if `to` already exists and never following links.
    // SAFETY: both pointers are valid NUL-terminated C strings for the call.
    if unsafe { clonefile(c_from.as_ptr(), c_to.as_ptr(), CLONE_NOFOLLOW) } == 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    if !matches!(
        err.raw_os_error(),
        Some(libc::EXDEV | libc::ENOTSUP | libc::ENOTTY | libc::EINVAL)
    ) {
        return Err(err);
    }
    copy_verified(from, to, &meta, bufs)
}
pub(super) fn copy_verified(
    from: &Path,
    to: &Path,
    meta: &fs::Metadata,
    bufs: &mut Option<(Vec<u8>, Vec<u8>)>,
) -> std::io::Result<()> {
    if is_there(to) {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    fs::copy(from, to)?;
    let (mut a, mut b) = (fs::File::open(from)?, fs::File::open(to)?);
    let (x, y) = bufs.get_or_insert_with(|| (vec![0u8; 1 << 16], vec![0u8; 1 << 16]));
    loop {
        let n = a.read(x)?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Err(std::io::Error::other("copy"));
        }
        if n == 0 {
            break;
        }
    }
    if b.read(y)? != 0 {
        return Err(std::io::Error::other("copy"));
    }
    // A file nobody may write to can't be opened for its dates.
    if let Ok(file) = fs::File::options().write(true).open(to) {
        let times = fs::FileTimes::new()
            .set_modified(meta.modified()?)
            .set_accessed(meta.accessed()?);
        file.set_times(times)?;
    }
    Ok(())
}
/// Copy these with the folders they are in.
fn copy_all(from: &Path, to: &Path, files: &[PathBuf]) -> Result<(), String> {
    let mut made = vec![];
    let mut bufs = None;
    let result = files.iter().try_for_each(|file| {
        let (a, b) = (from.join(file), to.join(file));
        let dir = a.symlink_metadata().map_err(text)?.is_dir();
        let parts = file.ancestors().skip(usize::from(!dir));
        let mut parts: Vec<_> = parts.filter(|p| !p.as_os_str().is_empty()).collect();
        parts.reverse();
        for part in parts {
            if !is_there(&to.join(part)) {
                fs::create_dir(to.join(part)).map_err(text)?;
                made.push(part.to_owned())
            }
        }
        if dir {
            return Ok(());
        }
        copy_one(&a, &b, &mut bufs).map_err(|e| format!("{} • {e}", file.display()))
    });
    // Sync the destination directories once rather than fsyncing every small file.
    let result = result.and_then(|()| {
        for part in &made {
            fs::File::open(to.join(part))
                .and_then(|d| d.sync_all())
                .map_err(text)?;
        }
        fs::File::open(to)
            .and_then(|d| d.sync_all())
            .map_err(text)
    });
    // At the end, or nothing could be put into one that is read-only.
    for part in made.iter().rev() {
        if let Ok(meta) = from.join(part).metadata() {
            let mode = fs::Permissions::from_mode(meta.mode() & 0o7777);
            let _ = fs::set_permissions(to.join(part), mode);
        }
    }
    result
}
/// What someone changed in `.git` itself, which no clone brings.
fn git_files(git: &Path) -> Vec<PathBuf> {
    let mut all = vec!["config".into()];
    for dir in ["info", "hooks"] {
        for entry in fs::read_dir(git.join(dir)).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let kind = entry.file_type();
            if kind.is_ok_and(|t| !t.is_dir()) && !name.to_string_lossy().ends_with(".sample") {
                all.push(Path::new(dir).join(name))
            }
        }
    }
    all.retain(|p| git.join(p).symlink_metadata().is_ok());
    all
}
fn aside_name(root: &Path, kind: &str, key: &str) -> PathBuf {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    root.with_file_name(format!(".{name}.found-{kind}-{key}"))
}
fn remove(dir: &Path) -> std::io::Result<()> {
    // Go keeps its modules read-only, and so may others.
    fn open(dir: &Path) {
        let Ok(meta) = dir.symlink_metadata() else {
            return;
        };
        if !meta.is_dir() {
            return;
        }
        if meta.mode() & 0o700 != 0o700 {
            let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        }
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            open(&entry.path())
        }
    }
    fs::remove_dir_all(dir).or_else(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            return Ok(());
        }
        open(dir);
        fs::remove_dir_all(dir)
    })
}

/// Take a repository away if there is still nothing against it.
pub fn clean(
    root: &Path,
    id: &Path,
    title: String,
    size: u64,
    rule: Rule,
    world: &World,
) -> Result<Record, Skip> {
    let look = look::whole_look(root, id, rule.mode, world)?;
    let identity = identity(root).ok_or(Skip::Moved)?;
    let at = now();
    let mut hash = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(root, &mut hash);
    let key = format!("{at:x}-{:x}", std::hash::Hasher::finish(&hash));
    let dir = world.store.join(&key);
    if is_there(&dir) {
        return Err(Skip::Working);
    }
    let format = run(
        quiet(root).args(["rev-parse", "--show-object-format"]),
        LOCAL,
    );
    let mut record = Record {
        dir,
        id: id.into(),
        root: root.into(),
        title,
        stage: Stage::Keeping,
        mode: rule.mode,
        at,
        size,
        branch: look.branch.clone(),
        head: look.head.clone(),
        from: look.from.clone(),
        remotes: look.remotes.clone(),
        refs: look.refs.clone(),
        modules: !look.modules.is_empty(),
        format: format.map_or("sha1".into(), |raw| line(&raw)),
        keep: look.keep.clone(),
        identity,
        beside: None,
        returned: None,
        trash: None,
        in_trash: false,
    };
    let result = take(&mut record, &look, rule, &key, world);
    if let Err(why) = result {
        // Nothing went, so there is nothing to bring back.
        if self::identity(root) == Some(identity) {
            record.forget()
        }
        return Err(why);
    }
    record.in_trash = record.is_in_trash();
    Ok(record)
}
fn take(
    record: &mut Record,
    look: &Look,
    rule: Rule,
    key: &str,
    world: &World,
) -> Result<(), Skip> {
    let root = record.root.clone();
    private(&record.files()).map_err(|e| Skip::Doubt(text(e)))?;
    record.write().map_err(Skip::Doubt)?;
    copy_all(&root, &record.files(), &record.keep).map_err(Skip::Doubt)?;
    let git = root.join(".git");
    private(&record.dir.join("git")).map_err(|e| Skip::Doubt(text(e)))?;
    copy_all(&git, &record.dir.join("git"), &git_files(&git)).map_err(Skip::Doubt)?;
    if rule.direct {
        record.beside = Some(aside_name(&root, "cleaning", key))
    }
    record.stage = Stage::Removing;
    record.write().map_err(Skip::Doubt)?;
    // All of that took time. What was true before has to be true now.
    let same = |at: &Path| -> Result<(), Skip> {
        if look::local(at, rule.mode)?.print != look.print {
            return Err(Skip::Moved);
        }
        Ok(())
    };
    look::standing_without_using(&root, &record.id, world)?;
    same(&root)?;
    look::free(&root, world)?;
    if identity(&root) != Some(record.identity) {
        return Err(Skip::Moved);
    }
    let Some(beside) = record.beside.clone() else {
        match (world.trash)(&root) {
            Ok(to) => record.trash = to,
            Err(e) if identity(&root) == Some(record.identity) => return Err(Skip::Doubt(e)),
            // It went all the same.
            Err(_) => {}
        }
        record.stage = Stage::Gone;
        // Without this, the next start finds out by itself.
        let _ = record.write();
        return Ok(());
    };
    // Out of everybody's way in one step, and then a last look: from there on
    // nobody finds it by its path, and there is no Trash behind this.
    found_core::sys::rename_exclusive(&root, &beside).map_err(|e| Skip::Doubt(text(e)))?;
    let back = |why: Skip| match found_core::sys::rename_exclusive(&beside, &root) {
        Ok(()) => why,
        Err(e) => Skip::Doubt(format!("{} • {e}", paths::short(&beside))),
    };
    if let Err(why) = same(&beside).and_then(|()| match using::steadily(&beside) {
        Ok(None) => Ok(()),
        Ok(Some(name)) => Err(Skip::Using(name)),
        Err(e) => Err(Skip::Doubt(e)),
    }) {
        return Err(back(why));
    }
    record.stage = Stage::Deleting;
    if let Err(e) = record.write() {
        record.stage = Stage::Removing;
        return Err(back(Skip::Doubt(e)));
    }
    if remove(&beside).is_ok() {
        record.beside = None;
        record.stage = Stage::Gone;
        let _ = record.write();
    }
    Ok(())
}

/// Finish or undo what was interrupted, and tell what is gone.
pub fn recover(store: &Path) -> Vec<Record> {
    let mut all: Vec<Record> = fs::read_dir(store)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Record::read(e.path()))
        .filter_map(settle)
        .map(|mut r| {
            r.in_trash = r.is_in_trash();
            r
        })
        .collect();
    all.sort_by_key(|r| std::cmp::Reverse(r.at));
    all
}
fn settle(mut record: Record) -> Option<Record> {
    let is_here = identity(&record.root) == Some(record.identity);
    let was = record.stage;
    match record.stage {
        Stage::Gone => return Some(record),
        // It never left, or it was put back.
        Stage::Keeping | Stage::Removing if is_here => {
            record.forget();
            return None;
        }
        Stage::Keeping => record.stage = Stage::Gone,
        Stage::Removing => {
            let aside = record.beside.take();
            match aside.filter(|p| identity(p) == Some(record.identity)) {
                // Whole, but nobody looked at it one last time.
                Some(whole) => {
                    if found_core::sys::rename_exclusive(&whole, &record.root).is_ok() {
                        record.forget();
                        return None;
                    }
                    record.trash = Some(whole)
                }
                None => record.trash = found_in_trash(&record),
            }
            record.stage = Stage::Gone
        }
        Stage::Deleting => {
            let left = record.beside.clone();
            let left = left.filter(|p| identity(p) == Some(record.identity));
            if left.is_some_and(|p| remove(&p).is_err()) {
                return Some(record);
            }
            record.beside = None;
            record.stage = Stage::Gone
        }
        Stage::Returning => {
            // The last step is one rename, and after it there is nothing to do.
            if record.returned.is_some() && identity(&record.root) == record.returned {
                record.forget();
                return None;
            }
            if let Some(half) = record.beside.take() {
                let made = aside_name(&record.root, "returning", &record.key());
                if half == made {
                    let _ = remove(&half);
                }
            }
            record.returned = None;
            record.stage = Stage::Gone
        }
    }
    if record.stage != was {
        let _ = record.write();
    }
    Some(record)
}
fn found_in_trash(record: &Record) -> Option<PathBuf> {
    let all = fs::read_dir(home().join(".Trash")).ok()?.flatten();
    all.map(|e| e.path())
        .find(|p| identity(p) == Some(record.identity))
}

impl Record {
    fn key(&self) -> String {
        name(&self.dir)
    }
    /// Clone it again to where it was. Says what could not be brought back.
    pub fn restore(&mut self, world: &World) -> Result<Vec<String>, String> {
        let taken = || trf_taken(&self.root);
        if is_there(&self.root) {
            return Err(taken());
        }
        if self.stage == Stage::Deleting
            && let Some(left) = self
                .beside
                .clone()
                .filter(|p| identity(p) == Some(self.identity))
        {
            remove(&left).map_err(text)?;
            self.beside = None;
            self.stage = Stage::Gone;
            let _ = self.write();
        }
        let Some((source, _)) = self.source().cloned() else {
            return Err(tr("There is no address to clone it from."));
        };
        let around = self.root.parent().ok_or_else(taken)?;
        fs::create_dir_all(around).map_err(text)?;
        let half = aside_name(&self.root, "returning", &self.key());
        if is_there(&half) {
            return Err(trf_taken(&half));
        }
        self.stage = Stage::Returning;
        self.beside = Some(half.clone());
        self.write()?;
        let result = self.rebuild(&half, &source, world).and_then(|lost| {
            self.returned = identity(&half);
            self.write()?;
            found_core::sys::rename_exclusive(&half, &self.root).map_err(|e| {
                if is_there(&self.root) {
                    trf_taken(&self.root)
                } else {
                    text(e)
                }
            })?;
            Ok(lost)
        });
        match result {
            Ok(lost) => {
                self.forget();
                Ok(lost)
            }
            Err(e) => {
                let _ = remove(&half);
                self.stage = Stage::Gone;
                self.beside = None;
                self.returned = None;
                let _ = self.write();
                Err(e)
            }
        }
    }
    fn rebuild(&self, to: &Path, source: &str, world: &World) -> Result<Vec<String>, String> {
        fs::create_dir(to).map_err(text)?;
        let local = |args: &[&str]| run(quiet(to).args(args), LOCAL).map(|raw| line(&raw));
        let ask = |args: &[&str]| run(online(to, world.extra).args(args), CLONE);
        let format = ["init", "-q", "--object-format", &self.format, "."];
        local(&format)?;
        self.settle_config(to)?;
        let mut lost = vec![];
        ask(&[
            "fetch",
            "--quiet",
            "--tags",
            "--no-recurse-submodules",
            "--",
            source,
        ])?;
        for (name, _) in self.remotes.iter().filter(|(n, _)| n != source) {
            if ask(&["fetch", "--quiet", "--no-recurse-submodules", "--", name]).is_err() {
                lost.push(name.clone())
            }
        }
        let _ = ask(&["remote", "set-head", "--auto", "--", source]);
        let is_here = |sha: &str| local(&["cat-file", "-e", sha]).is_ok();
        let fetch = |sha: &str| {
            is_here(sha)
                || self.remotes.iter().any(|(name, _)| {
                    ask(&["fetch", "--quiet", "--no-tags", "--", name, sha]).is_ok() && is_here(sha)
                })
        };
        let mut branch = self.branch.clone();
        for r in &self.refs {
            if fetch(&r.sha) {
                local(&["update-ref", &r.name, &r.sha])?;
                continue;
            }
            let short = r.name.strip_prefix("refs/heads/");
            lost.push(short.unwrap_or(&r.name).to_owned());
            if let Some(name) = short.filter(|n| Some(*n) == self.branch.as_deref()) {
                // What GitHub has of it is closer than nothing.
                let there = format!("refs/remotes/{source}/{name}");
                if local(&["update-ref", &r.name, &there]).is_err() {
                    branch = None
                }
            }
        }
        match (&branch, &self.head) {
            (Some(branch), Some(_)) => local(&["checkout", "--quiet", "--force", branch, "--"])?,
            (None, Some(head)) if self.branch.is_none() && fetch(head) => {
                local(&["checkout", "--quiet", "--force", "--detach", head, "--"])?
            }
            (_, None) if self.refs.is_empty() => String::new(),
            _ => {
                if self.branch.is_none() {
                    lost.push("HEAD".into())
                }
                let there = local(&[
                    "symbolic-ref",
                    "--short",
                    &format!("refs/remotes/{source}/HEAD"),
                ])?;
                let name = there.strip_prefix(&format!("{source}/")).unwrap_or(&there);
                local(&["checkout", "--quiet", "--force", "-B", name, &there, "--"])?
            }
        };
        if self.modules {
            let mut cmd = online(to, world.extra);
            // A submodule that went away should not take the rest with it.
            if run(
                cmd.args([
                    "submodule",
                    "--quiet",
                    "update",
                    "--checkout",
                    "--init",
                    "--recursive",
                ]),
                CLONE,
            )
            .is_err()
            {
                lost.push(tr("Submodules"))
            }
        }
        // Copy non-clashing kept items in one batch so read-only parent
        // directories have their permissions restored only after all children
        // are copied; a file already present came from GitHub and stays.
        let mut missing = Vec::new();
        let mut clashing = Vec::new();
        for file in &self.keep {
            if !is_there(&to.join(file)) {
                missing.push(file.clone());
            } else {
                clashing.push(file);
            }
        }
        if !missing.is_empty() {
            copy_all(&self.files(), to, &missing)?;
        }
        for file in clashing {
            let from = self.files().join(file);
            if !from.is_dir() || from.is_symlink() {
                let mut other = to.join(file).into_os_string();
                other.push(".kept");
                let mut bufs = None;
                copy_one(&from, Path::new(&other), &mut bufs).map_err(text)?;
                lost.push(file.display().to_string())
            }
        }
        Ok(lost)
    }
    /// Its own settings, but for how this new copy is stored.
    fn settle_config(&self, to: &Path) -> Result<(), String> {
        let (own, git) = (self.dir.join("git"), to.join(".git"));
        let config = git.join("config");
        let set = |args: &[&str]| {
            let mut cmd = quiet(to);
            cmd.args(["config", "--file"]).arg(&config).args(args);
            run(&mut cmd, LOCAL).map(|raw| line(&raw))
        };
        if own.join("config").is_file() {
            let storage = [
                "core.repositoryformatversion",
                "extensions.objectformat",
                "extensions.refstorage",
            ]
            .map(|key| (key, set(&["--get", key]).ok()));
            fs::copy(own.join("config"), &config).map_err(text)?;
            let _ = set(&["--remove-section", "extensions"]);
            let _ = set(&["--unset-all", "core.worktree"]);
            set(&["core.bare", "false"])?;
            for (key, value) in storage {
                if let Some(value) = value {
                    set(&[key, &value])?;
                }
            }
        } else {
            for (name, url) in &self.remotes {
                run(quiet(to).args(["remote", "add", "--", name, url]), LOCAL)?;
            }
        }
        for file in git_files(&own)
            .iter()
            .filter(|f| **f != Path::new("config"))
        {
            // Git may have put one of its own there.
            let _ = fs::remove_file(git.join(file));
            copy_all(&own, &git, std::slice::from_ref(file))?
        }
        Ok(())
    }
    /// Take the folder itself back out of the Trash, with all it had.
    pub fn put_back(&self) -> Result<(), String> {
        if is_there(&self.root) {
            return Err(trf_taken(&self.root));
        }
        let Some(trash) = self.trash.as_deref().filter(|_| self.is_in_trash()) else {
            return Err(tr("It is no longer in the Trash."));
        };
        if let Some(around) = self.root.parent() {
            fs::create_dir_all(around).map_err(text)?
        }
        found_core::sys::rename_exclusive(trash, &self.root).map_err(text)?;
        self.forget();
        Ok(())
    }
    /// Take it off the list. Files that are only here go to the Trash.
    pub fn drop_it(&self, world: &World) -> Result<(), String> {
        if !self.keep.is_empty() && self.files().is_dir() {
            let named = self
                .dir
                .join(format!("{} (.env)", self.title.replace('/', ":")));
            fs::rename(self.files(), &named).map_err(text)?;
            if let Err(e) = (world.trash)(&named) {
                let _ = fs::rename(&named, self.files());
                return Err(e);
            }
        }
        self.forget();
        Ok(())
    }
}
fn trf_taken(path: &Path) -> String {
    locale::trf(
        "There is already something at %@. Nothing was changed.",
        &[&paths::short(path)],
    )
}
