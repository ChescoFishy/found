//! Archives as folders. What is in one has a path like everything else: the
//! path of the archive and then the way inside it. So tabs, history, sessions
//! and the path bar need not know. Nothing in here writes to an archive.
//!
//! `covers` and `is_inside` can be asked while drawing: they go by names and by
//! what was found out before. Everything else reads the disk.
use super::*;
use found_core::{job, sys::Identity};
use std::{
    fs::File,
    io::{self, Read},
    os::unix::fs::OpenOptionsExt,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

mod extract;
mod rar;
mod search;
mod tar;
#[cfg(test)]
mod tests;
mod tree;
mod zip;
pub use extract::{bring_out, cached as brought_out, clean_up, tidy_up, unpack_all, unpack_some};
pub use search::search;
use tree::{Data, Kind, NO_DATE, Node, Tree};

/// Why something in an archive can't be had, besides what macOS may say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Broken,
    Encrypted,
    Unsupported,
    TooMany,
    TooLarge,
    /// Its name or what it stands for is not in the archive.
    Outside,
    /// It is still in iCloud.
    Away,
    /// It is another one than when its list was read.
    Changed,
    /// Nobody waits for it any more.
    Stopped,
}
/// The numbers of the engine for its own errors end long before.
const FIRST: i32 = -20;
impl Trouble {
    const ALL: [Self; 9] = [
        Self::Broken,
        Self::Encrypted,
        Self::Unsupported,
        Self::TooMany,
        Self::TooLarge,
        Self::Outside,
        Self::Away,
        Self::Changed,
        Self::Stopped,
    ];
    pub fn code(self) -> i32 {
        FIRST - self as i32
    }
    pub fn from_code(code: i32) -> Option<Self> {
        let n = usize::try_from(FIRST.checked_sub(code)?).ok()?;
        Self::ALL.get(n).copied()
    }
    /// What to say about something that was not taken out.
    pub fn words(self) -> String {
        match self {
            Self::Broken => tr("The archive is damaged or incomplete."),
            Self::Encrypted => tr("It is protected with a password, which Found can’t open."),
            Self::Unsupported => tr("It is packed in a way Found can’t read."),
            Self::TooMany => tr("The archive has too many items."),
            Self::TooLarge => tr("The archive unpacks to far more than its size suggests."),
            Self::Outside => tr("It leads out of the archive, so it was left there."),
            Self::Away => tr("In iCloud"),
            Self::Changed => tr("The archive changed in the meantime."),
            Self::Stopped => tr("Stopped"),
        }
    }
}
impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Trouble {}
impl From<Trouble> for io::Error {
    fn from(why: Trouble) -> Self {
        io::Error::new(io::ErrorKind::InvalidData, why)
    }
}
fn trouble(e: &io::Error) -> Option<Trouble> {
    e.get_ref()?.downcast_ref().copied()
}
/// Whoever wanted to know has gone away.
pub fn is_stopped(e: &io::Error) -> bool {
    trouble(e) == Some(Trouble::Stopped)
}
/// Like the engine's own, but it knows what can be wrong with an archive.
pub fn error_code(e: &io::Error) -> i32 {
    trouble(e).map_or_else(|| job::error_code(e), Trouble::code)
}
/// Whatever a decoder complains about comes from what it was given.
fn broken(e: io::Error) -> io::Error {
    if e.raw_os_error().is_some() || trouble(&e).is_some() {
        return e;
    }
    match e.kind() {
        io::ErrorKind::OutOfMemory => Trouble::TooLarge,
        io::ErrorKind::Unsupported => Trouble::Unsupported,
        _ => Trouble::Broken,
    }
    .into()
}

/// Asked by a reading now and then: is anyone still waiting for it?
#[derive(Clone)]
pub enum Stop {
    Leash(Arc<AtomicBool>),
    Job(Arc<job::State>),
}
impl Default for Stop {
    fn default() -> Self {
        Self::Leash(Default::default())
    }
}
impl Stop {
    pub fn is_asked(&self) -> bool {
        match self {
            Self::Leash(gone) => gone.load(Relaxed),
            Self::Job(state) => state.is_cancelled(),
        }
    }
    fn check(&self) -> io::Result<()> {
        if self.is_asked() {
            Err(Trouble::Stopped.into())
        } else {
            Ok(())
        }
    }
}
/// Held by whoever waits. The reading ends when it is let go of.
#[derive(Default)]
pub struct Leash(Arc<AtomicBool>);
impl Leash {
    pub fn stop(&self) -> Stop {
        Stop::Leash(self.0.clone())
    }
}
impl Drop for Leash {
    fn drop(&mut self) {
        self.0.store(true, Relaxed)
    }
}

/// The endings that open as a folder. Documents made of a zip, such as .docx,
/// open in their app, and an .ipa is there to be installed.
const ZIPS: [&str; 9] = [
    "zip", "jar", "war", "aar", "apk", "whl", "nupkg", "vsix", "ear",
];
const TARS: [&str; 5] = ["tar", "tgz", "tbz", "tbz2", "txz"];
const RAR: &str = "rar";
const PACKED: [&str; 3] = [".tar.gz", ".tar.bz2", ".tar.xz"];

/// Whether this is what archives are called. Asked for every step of every path
/// on show, so it looks at the end first.
fn is_name(name: &[u8]) -> bool {
    let Some(dot) = name.iter().rposition(|b| *b == b'.').filter(|at| *at > 0) else {
        return false;
    };
    let end = &name[dot + 1..];
    let is = |all: &[&str]| all.iter().any(|e| end.eq_ignore_ascii_case(e.as_bytes()));
    if !matches!(end.len(), 2..=5) {
        return false;
    }
    is(&ZIPS)
        || is(&TARS)
        || is(&[RAR])
        || PACKED.iter().any(|e| {
            let at = name.len().checked_sub(e.len()).filter(|at| *at > 0);
            at.is_some_and(|at| name[at..].eq_ignore_ascii_case(e.as_bytes()))
        })
}
fn is_zip_name(name: &str) -> bool {
    let end = platform::extension(name);
    ZIPS.iter().any(|e| end.eq_ignore_ascii_case(e))
}
/// The name without what says that it is an archive.
fn stem(name: &str) -> &str {
    found_core::name::split_extension(name).0
}

/// The setting: whether opening an archive goes inside. It is asked for every
/// row, some of them where no settings are at hand.
static ENTERS: AtomicBool = AtomicBool::new(true);
pub fn set_entering(on: bool) {
    ENTERS.store(on, Relaxed)
}
pub fn enters_all() -> bool {
    ENTERS.load(Relaxed)
}
/// Whether opening this goes inside it although it is a file.
pub fn enters(e: &Entry) -> bool {
    !e.is_dir && is_name(e.name.as_bytes()) && ENTERS.load(Relaxed)
}
/// A folder, or an archive that opens like one.
pub fn leads_in(e: &Entry) -> bool {
    e.is_folder() || enters(e)
}
pub fn is_archive(e: &Entry) -> bool {
    !e.is_dir && is_name(e.name.as_bytes())
}

/// Whether these paths with the name of an archive are files. A folder can be
/// called like that too, and only the disk knows.
static FILES: Mutex<Option<HashMap<PathBuf, bool>>> = Mutex::new(None);
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    // What is in there is as good as before the thread that held it died.
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}
/// The parts of a path called like an archive, from the outermost.
fn candidates(path: &Path) -> impl Iterator<Item = &Path> {
    let bytes = path.as_os_str().as_encoded_bytes();
    let mut from = 0;
    std::iter::from_fn(move || {
        while from < bytes.len() {
            let rest = &bytes[from..];
            let end = from + rest.iter().position(|b| *b == b'/').unwrap_or(rest.len());
            let is = is_name(&bytes[from..end]);
            from = end + 1;
            if is {
                use std::os::unix::ffi::OsStrExt;
                return Some(Path::new(std::ffi::OsStr::from_bytes(&bytes[..end])));
            }
        }
        None
    })
}
/// The archive this path is or leads into, as last seen. One nobody looked at
/// yet is taken for one: then at least nothing is written to it.
fn known(path: &Path) -> Option<&Path> {
    let mut all = candidates(path).peekable();
    all.peek()?;
    let files = held(&FILES);
    all.find(|p| {
        let known = files.as_ref().and_then(|files| files.get(*p));
        known.copied().unwrap_or(true)
    })
}
/// Whether a folder on show is an archive or a place in one.
pub fn covers(path: &Path) -> bool {
    known(path).is_some()
}
/// Whether an item is in an archive. The archive itself is not.
pub fn is_inside(path: &Path) -> bool {
    known(path).is_some_and(|archive| archive.as_os_str().len() < path.as_os_str().len())
}
/// The archive on the disk that a place is in, or is.
pub fn outermost(path: &Path) -> Option<PathBuf> {
    known(path).map(Path::to_owned)
}
/// Whether this is called like an archive and not known to be a folder.
pub fn is_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| is_name(n.as_encoded_bytes()))
        && covers(path)
}
/// Folders on show are none, whatever they are called.
fn note(rows: &[Entry]) {
    let folders = rows
        .iter()
        .filter(|e| e.is_dir && is_name(e.name.as_bytes()));
    for e in folders {
        let mut files = held(&FILES);
        files.get_or_insert_default().insert(e.path.clone(), false);
    }
}
/// The same as `known`, but asks the disk.
pub fn around(path: &Path) -> Option<PathBuf> {
    candidates(path)
        .find(|p| {
            let is_file = p.metadata().is_ok_and(|m| m.is_file());
            let gone = !is_file && p.symlink_metadata().is_err();
            let mut files = held(&FILES);
            let files = files.get_or_insert_default();
            if files.len() > 4096 {
                files.clear()
            }
            // One that is gone could come back as either.
            if gone {
                files.remove(*p);
            } else {
                files.insert(p.to_path_buf(), is_file);
            }
            is_file
        })
        .map(Path::to_owned)
}

pub struct Archive {
    pub file: PathBuf,
    id: Identity,
    stamp: i64,
    is_zip: bool,
    nodes: Vec<Node>,
    /// It ends before it should; this is what came before that.
    pub cut: bool,
    left_out: Vec<(String, Trouble)>,
    left: usize,
}
impl Archive {
    fn read(path: &Path, stop: &Stop) -> io::Result<Self> {
        let mut file = open_file(path)?;
        let about = file.metadata()?;
        if !about.is_file() {
            return Err(io::Error::from_raw_os_error(libc::ENOTDIR));
        }
        let mut first = [0; 4];
        let n = file.read(&mut first)?;
        let packed = matches!(
            &first[..n],
            [0x1F, 0x8B, ..] | [b'B', b'Z', b'h', ..] | [0xFD, b'7', b'z', b'X'] | b"Rar!"
        );
        let is_zip = !packed && (first.starts_with(b"PK") || is_zip_name(&name(path)));
        let mut tree = Tree::new();
        if is_zip {
            zip::read(&mut file, about.len(), &mut tree, stop)?
        } else {
            tar::read(file, &mut tree, stop)?
        }
        tree.finish();
        let id = Identity::of(&about);
        let stamp = {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut h = DefaultHasher::new();
            format!("{id:?}").hash(&mut h);
            h.finish() as i64
        };
        Ok(Self {
            file: path.to_owned(),
            id,
            stamp,
            is_zip,
            nodes: tree.nodes,
            cut: tree.cut,
            left_out: tree.left_out,
            left: tree.left,
        })
    }
    /// The same bytes as when the list was read, or an error.
    fn reopen(&self) -> io::Result<File> {
        let file = open_file(&self.file)?;
        self.check(&file)?;
        Ok(file)
    }
    fn check(&self, file: &File) -> io::Result<()> {
        let now = Identity::of(&file.metadata()?);
        if now.same_item(&self.id) && now.unchanged(&self.id) {
            Ok(())
        } else {
            Err(Trouble::Changed.into())
        }
    }
    fn node(&self, id: u32) -> &Node {
        &self.nodes[id as usize]
    }
    fn child(&self, up: u32, name: &str) -> Option<u32> {
        let inside = &self.node(up).inside;
        let at = inside.binary_search_by(|id| (*self.node(*id).name).cmp(name));
        if let Ok(at) = at {
            return Some(inside[at]);
        }
        // macOS takes the accents in a path apart, and Go to Folder has no case.
        let folded = found_core::name::fold(name);
        let mut same = inside
            .iter()
            .filter(|id| found_core::name::fold(&self.node(**id).name) == folded);
        same.next().copied().filter(|_| same.next().is_none())
    }
    /// What a link in here leads to, if that is in here too.
    fn behind(&self, id: u32) -> Option<u32> {
        let mut id = id;
        for _ in 0..16 {
            let node = self.node(id);
            let Kind::Link(to) = &node.kind else {
                return Some(id);
            };
            if to.starts_with('/') {
                return None;
            }
            let mut at = node.up;
            for step in to.split('/') {
                at = match step {
                    "" | "." => at,
                    ".." if at == 0 => return None,
                    ".." => self.node(at).up,
                    step => self.child(at, step)?,
                }
            }
            id = at
        }
        None
    }
    /// What is shown at the top: not the notes macOS keeps for itself.
    fn tops(&self) -> impl Iterator<Item = u32> {
        self.nodes[0].inside.iter().copied().filter(|id| {
            let name = &*self.node(*id).name;
            name != NOTES && name != ".DS_Store"
        })
    }
    fn entry(&self, id: u32, path: PathBuf) -> Entry {
        let node = self.node(id);
        let name = if id == 0 {
            name(&path)
        } else {
            node.name.to_string()
        };
        let mut e = Entry::made(path, name, node.is_folder(), Some(node.size));
        e.is_symlink = matches!(node.kind, Kind::Link(_));
        e.is_hidden |= *node.name == *NOTES;
        // An app in an archive can't be run there, but looked into.
        e.is_package = false;
        e.modified = node.modified;
        (e.created, e.accessed) = (NO_DATE, NO_DATE);
        // Another version of the archive makes everything in it another too.
        e.changed = self.stamp();
        e
    }
    fn stamp(&self) -> i64 {
        self.stamp
    }
}
/// What Finder adds to a zip for programs that know what it means.
const NOTES: &str = "__MACOSX";
fn is_node_hidden(node: &Node) -> bool {
    node.name.starts_with('.') || *node.name == *NOTES
}
fn open_file(path: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new()
        .read(true)
        // Opening a pipe would wait for its other end.
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

/// The last few that were read. Going from folder to folder in one reads its
/// list once, and so do two panes that show it.
static READ: Mutex<Vec<Arc<Archive>>> = Mutex::new(Vec::new());
const KEPT: usize = 4;
static READING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
struct Turn<'a>(&'a Path);
impl Drop for Turn<'_> {
    fn drop(&mut self) {
        held(&READING).retain(|p| p != self.0)
    }
}
fn kept(path: &Path, now: &Identity) -> Option<Arc<Archive>> {
    let mut all = held(&READ);
    let at = all
        .iter()
        .position(|a| a.file == path && a.id.same_item(now) && a.id.unchanged(now))?;
    let one = all.remove(at);
    all.push(one.clone());
    Some(one)
}
fn load(path: &Path, stop: &Stop) -> io::Result<Arc<Archive>> {
    let _turn = loop {
        stop.check()?;
        if let Some(one) = kept(path, &Identity::of(&path.metadata()?)) {
            return Ok(one);
        }
        let mut reading = held(&READING);
        if !reading.iter().any(|p| p == path) {
            reading.push(path.to_owned());
            break Turn(path);
        }
        drop(reading);
        // Someone else reads it already. If they give up it is our turn.
        std::thread::sleep(std::time::Duration::from_millis(10))
    };
    let one = Arc::new(Archive::read(path, stop)?);
    let mut all = held(&READ);
    all.retain(|a| a.file != path);
    if all.len() >= KEPT {
        all.remove(0);
    }
    all.push(one.clone());
    Ok(one)
}
/// An item in an archive.
struct Spot {
    archive: Arc<Archive>,
    node: u32,
}
/// Follows a path from the disk into an archive, and from there into archives
/// inside it. `None` for a path that is on the disk all the way.
fn find(path: &Path, stop: &Stop) -> io::Result<Option<Spot>> {
    let Some(file) = around(path) else {
        return Ok(None);
    };
    let gone = || io::Error::from_raw_os_error(libc::ENOENT);
    let mut spot = Spot {
        archive: load(&file, stop)?,
        node: 0,
    };
    for step in path.strip_prefix(&file).unwrap_or(Path::new("")) {
        spot = enter(spot, stop)?;
        let up = spot.archive.behind(spot.node).ok_or_else(gone)?;
        spot.node = spot
            .archive
            .child(up, &step.to_string_lossy())
            .ok_or_else(gone)?
    }
    Ok(Some(spot))
}
/// From an archive that is in another one to the top of what is in it.
fn enter(spot: Spot, stop: &Stop) -> io::Result<Spot> {
    let node = spot.archive.node(spot.node);
    if !matches!(node.kind, Kind::File) || !is_name(node.name.as_bytes()) {
        return Ok(spot);
    }
    let file = extract::one(&spot, stop)?;
    Ok(Spot {
        archive: load(&file, stop)?,
        node: 0,
    })
}
/// The items of a folder on the disk or of a place in an archive.
pub fn list(
    dir: &Path,
    hidden: listing::Hidden,
    order: Order,
    stop: &Stop,
) -> io::Result<Vec<Entry>> {
    let Some(spot) = find(dir, stop)? else {
        let rows = listing::list_with_hidden(dir, hidden, order)?;
        note(&rows);
        return Ok(rows);
    };
    let spot = enter(spot, stop)?;
    let archive = &spot.archive;
    let gone = || io::Error::from_raw_os_error(libc::ENOENT);
    let id = archive.behind(spot.node).ok_or_else(gone)?;
    let node = archive.node(id);
    if !node.is_folder() {
        return Err(io::Error::from_raw_os_error(libc::ENOTDIR));
    }
    let mut all: Vec<_> = node
        .inside
        .iter()
        .filter_map(|id| {
            let child = archive.node(*id);
            if !hidden.shows(child.name.as_bytes(), is_node_hidden(child)) {
                return None;
            }
            Some(archive.entry(*id, dir.join(&*child.name)))
        })
        .collect();
    listing::sort(&mut all, order);
    Ok(all)
}
/// The same for an archive that was only chosen, not opened: that is no reason
/// to fetch it from iCloud.
pub fn peek(
    dir: &Path,
    hidden: listing::Hidden,
    order: Order,
    stop: &Stop,
) -> io::Result<Vec<Entry>> {
    if around(dir).is_some_and(|file| inspector::is_away(&file)) {
        return Err(Trouble::Away.into());
    }
    list(dir, hidden, order, stop)
}
/// `Entry::read` for a path that can lead into an archive.
pub fn entry(path: &Path) -> Option<Entry> {
    if !is_within(path) {
        return Entry::read(path.to_owned());
    }
    let spot = find(path, &Stop::default()).ok()??;
    Some(spot.archive.entry(spot.node, path.to_owned()))
}
/// The same as `is_inside`, but asks the disk.
pub fn is_within(path: &Path) -> bool {
    around(path).is_some_and(|archive| archive != path)
}
/// Whether an item in an archive is a folder; nothing for one on the disk.
pub fn is_folder(path: &Path) -> Option<bool> {
    is_within(path).then(|| entry(path).is_some_and(|e| e.is_dir))
}
/// The icon of an item. Those in archives have none of their own.
pub fn icon(path: &Path, side: f32) -> Option<platform::Picture> {
    match is_folder(path) {
        None => platform::icon(path, side),
        Some(true) => platform::plain_folder(side),
        Some(false) => platform::type_icon(platform::extension(&name(path)), side),
    }
}
/// Whether someone could be in here: a folder on the disk, an archive, or a
/// folder in one. Asking is no reason to fetch one from iCloud.
pub fn is_place(path: &Path) -> bool {
    match around(path) {
        None => path.is_dir(),
        Some(file) if file == path => ENTERS.load(Relaxed),
        Some(file) if inspector::is_away(&file) => false,
        Some(_) => entry(path).is_some_and(|e| leads_in(&e)),
    }
}
/// How many items a place in an archive has.
pub fn count(dir: &Path, hidden: listing::Hidden) -> Option<usize> {
    let stop = Stop::default();
    let Some(spot) = find(dir, &stop).ok()? else {
        let order = settings::Options::default().order();
        let rows = listing::list_with_hidden(dir, hidden, order).ok()?;
        note(&rows);
        return Some(rows.len());
    };
    let spot = enter(spot, &stop).ok()?;
    let archive = &spot.archive;
    let id = archive.behind(spot.node)?;
    let node = archive.node(id);
    if !node.is_folder() {
        return None;
    }
    Some(
        node.inside
            .iter()
            .filter(|id| {
                let child = archive.node(**id);
                hidden.shows(child.name.as_bytes(), is_node_hidden(child))
            })
            .count(),
    )
}
/// After a change: the place itself if its archive is still there. What it was
/// replaced with may not have that folder, so then the nearest that it has.
pub fn nearest(path: &Path) -> Option<PathBuf> {
    let file = around(path)?;
    let stop = Stop::default();
    let there = |p: &&Path| {
        let spot = find(p, &stop).ok().flatten();
        let spot = spot.and_then(|spot| enter(spot, &stop).ok());
        spot.is_some_and(|s| s.archive.node(s.node).is_folder())
    };
    let inside = path.ancestors().take_while(|p| p.starts_with(&file));
    // Half written it has no list at all. That may still come.
    Some(inside.clone().find(there).unwrap_or(path).to_owned())
}
/// Where a link in an archive leads, by its path there.
pub fn original(path: &Path) -> Option<PathBuf> {
    let spot = find(path, &Stop::default()).ok()??;
    let Kind::Link(to) = &spot.archive.node(spot.node).kind else {
        return None;
    };
    spot.archive.behind(spot.node)?;
    let mut out = path.parent()?.to_owned();
    for step in to.split('/').filter(|s| !matches!(*s, "" | ".")) {
        if step == ".." {
            out.pop();
        } else {
            out.push(step)
        }
    }
    Some(out)
}
/// The beginning of a file, and whether it goes on.
pub fn head(path: &Path, most: usize, stop: &Stop) -> io::Result<(Vec<u8>, bool)> {
    let gone = || io::Error::from_raw_os_error(libc::ENOENT);
    let spot = find(path, stop)?.ok_or_else(gone)?;
    let archive = &spot.archive;
    let node = archive.node(archive.behind(spot.node).ok_or_else(gone)?);
    let mut out = vec![];
    archive.with(node, stop, |from| {
        from.take(most as u64 + 1).read_to_end(&mut out).map(drop)
    })?;
    let cut = out.len() > most;
    out.truncate(most);
    Ok((out, cut))
}
impl Archive {
    /// Reads one file from the start.
    fn with(
        &self,
        node: &Node,
        stop: &Stop,
        read: impl FnOnce(&mut dyn Read) -> io::Result<()>,
    ) -> io::Result<()> {
        let file = self.reopen()?;
        match node.data {
            Data::None => Ok(()),
            Data::Bad(why) => Err(why.into()),
            Data::Zip(place) => {
                let mut reader = zip::Reader::from_start(64 << 10, file);
                read(&mut *zip::open(&mut reader, place, node.size, stop)?)
            }
            Data::Tar(place) => {
                let mut from = tar::Source::new(file, stop)?;
                from.go(place.at)?;
                read(&mut *from.file(place, node.size)?)
            }
        }
    }
}
/// What else there is to know about an archive or an item in one, for Info.
#[derive(Default)]
pub struct Facts {
    pub mode: Option<u32>,
    pub original: Option<String>,
    pub cut: bool,
    /// Items whose names lead out of it, or that are no files.
    pub left: usize,
}
pub fn facts(path: &Path, stop: &Stop) -> io::Result<Facts> {
    let Some(spot) = find(path, stop)? else {
        return Ok(Facts::default());
    };
    let node = spot.archive.node(spot.node);
    Ok(Facts {
        mode: (node.mode != 0).then_some(node.mode),
        original: match &node.kind {
            Kind::Link(to) => Some(to.to_string()),
            _ => None,
        },
        cut: spot.node == 0 && spot.archive.cut,
        left: if spot.node == 0 { spot.archive.left } else { 0 },
    })
}
/// Whether the archive on show is known to end too early. Asked while drawing.
pub fn is_cut(path: &Path) -> bool {
    known(path).is_some_and(|file| held(&READ).iter().any(|a| a.cut && a.file == file))
}
