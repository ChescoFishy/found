//! Taking things out of an archive. Everything is first written to a folder
//! nobody else knows, next to where it goes, and then moved into place by the
//! engine, which asks, keeps both or replaces as with any other files. So a
//! name in an archive never decides where something is written, and what is
//! there already is never written over.
use super::{
    Archive, Data, Kind, Node, Spot, Stop, Trouble, around, enter, error_code, find, load, stem,
    tar, zip,
};
use crate::{
    operations::{self, Outcome, Pairs, Work},
    platform,
};
use found_core::{
    job::{Job, State},
    name::unique_path,
    ops::{Action, Conflict},
    sys::Identity,
};
use std::{
    collections::{HashMap, HashSet},
    ffi::CString,
    fs::{self, File, Permissions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
        },
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

/// An archive in another is taken out to look inside, but not a huge one.
const NESTED: u64 = 2 << 30;
/// Something else on the disk needs a little room too.
const SPARE: u64 = 64 << 20;
/// Every file takes at least this much, however small it is.
const BLOCK: u64 = 4096;
/// Nothing at all, to know it by. It is left out of what is written, so that a
/// few bytes that stand for gigabytes of it don't fill the disk.
static HOLE: [u8; 128 << 10] = [0; 128 << 10];

fn gone() -> io::Error {
    io::Error::from_raw_os_error(libc::ENOENT)
}
impl Outcome {
    fn fail_with(&mut self, path: PathBuf, e: &io::Error) {
        self.errors.push((path, operations::explain(error_code(e))))
    }
}

/// A folder that goes away with everything in it.
struct Scratch(PathBuf);
impl Scratch {
    fn beside(place: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Relaxed);
        let path = place.join(format!(".found-{}-out-{n}", std::process::id()));
        private(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn private(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(path)
}

/// One item to take out: what it is called where it is, and where it goes.
struct Want {
    node: u32,
    from: PathBuf,
    to: PathBuf,
}
/// What there is to do for one archive, and who wants to know how it goes.
struct Taking<'a> {
    archive: &'a Archive,
    state: &'a State,
    stop: &'a Stop,
    files: Vec<Want>,
    /// With how many of the folders taken out they are in.
    links: Vec<(Want, usize)>,
    folders: Vec<(PathBuf, u32)>,
    /// What macOS noted about where the archive came from.
    mark: io::Result<Option<Vec<u8>>>,
    /// Reusable copy buffer across all files extracted from this archive.
    buf: Vec<u8>,
}
/// What some nodes take on the disk.
fn room(archive: &Archive, wants: &[Want]) -> u64 {
    let sizes = wants.iter().map(|w| {
        let mut all = vec![w.node];
        let mut n = 0u64;
        while let Some(id) = all.pop() {
            all.extend(&archive.node(id).inside);
            n += 1
        }
        archive.node(w.node).size.saturating_add(n * BLOCK)
    });
    sizes.fold(0, u64::saturating_add)
}
/// Zips that are bombs say how large they are, and there is never room for it.
pub fn fits(needed: u64, free: Option<u64>) -> bool {
    free.is_none_or(|free| needed.saturating_add(SPARE) <= free)
}
/// Where a link in an archive may lead: down from where it is, or first up and
/// then down, but never out of what is taken out with it. The outermost folder
/// is as far as it goes: next to that is what was there before. Going up again
/// after going down could pass through another link and end anywhere.
pub fn stays(to: &str, depth: usize) -> bool {
    if to.is_empty() || to.starts_with('/') || to.contains('\0') {
        return false;
    }
    let (mut up, mut down) = (0, false);
    for step in to.split('/') {
        match step {
            "" | "." => {}
            ".." if down => return false,
            ".." => up += 1,
            _ => down = true,
        }
    }
    up < depth
}
/// Nothing that is there is ever opened, and no link is followed.
fn create(to: &Path) -> io::Result<(File, PathBuf)> {
    fresh(to, false, |to| {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(to)
    })
}
/// Two names an archive tells apart can be one to the disk: "a" and "A".
fn fresh<T>(
    to: &Path,
    folder: bool,
    make: impl Fn(&Path) -> io::Result<T>,
) -> io::Result<(T, PathBuf)> {
    let mut path = to.to_owned();
    loop {
        match make(&path) {
            Ok(made) => return Ok((made, path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                path = unique_path(to, folder, None)
            }
            Err(e) => return Err(e),
        }
    }
}
impl<'a> Taking<'a> {
    fn new(archive: &'a Archive, state: &'a State, stop: &'a Stop) -> Self {
        Self {
            archive,
            state,
            stop,
            files: vec![],
            links: vec![],
            folders: vec![],
            mark: quarantine(&archive.file),
            buf: Vec::new(),
        }
    }
    fn is_over(&self) -> bool {
        self.stop.is_asked()
    }
    fn fail(&self, from: &Path, e: &io::Error) {
        self.state.fail_with(from, error_code(e))
    }
    /// Make the folders and note what goes into them.
    fn lay_out(&mut self, wants: Vec<Want>) {
        let mut all: Vec<_> = wants.into_iter().map(|w| (w, 0)).collect();
        while let Some((want, depth)) = all.pop() {
            if self.is_over() {
                return;
            }
            let node = self.archive.node(want.node);
            match node.kind {
                Kind::Folder => {
                    let made = fresh(&want.to, true, private);
                    let to = match made {
                        Ok(((), to)) => to,
                        Err(e) => {
                            self.fail(&want.from, &e);
                            continue;
                        }
                    };
                    all.extend(node.inside.iter().map(|id| {
                        let name = &*self.archive.node(*id).name;
                        let want = Want {
                            node: *id,
                            from: want.from.join(name),
                            to: to.join(name),
                        };
                        (want, depth + 1)
                    }));
                    self.folders.push((to, want.node))
                }
                Kind::File => self.files.push(want),
                Kind::Link(_) => self.links.push((want, depth)),
            }
        }
    }
    /// Says whether what is there now is what the archive has, apart from the
    /// files that are known to have failed.
    fn take(&mut self, wants: Vec<Want>) -> bool {
        let mark = self.mark.as_ref().map(drop);
        let mark = mark.map_err(|e| io::Error::from_raw_os_error(error_code(e)));
        let file = match mark.and_then(|()| self.archive.reopen()) {
            Ok(file) => file,
            Err(e) => {
                wants.iter().for_each(|w| self.fail(&w.from, &e));
                return false;
            }
        };
        self.lay_out(wants);
        let mut files = std::mem::take(&mut self.files);
        let place = |w: &Want| match self.archive.node(w.node).data {
            Data::Zip(place) => place.at,
            Data::Tar(place) => place.at,
            _ => 0,
        };
        files.sort_by_key(place);
        let done = if self.archive.is_zip {
            self.zip(file, &files)
        } else {
            self.tar(file, &files)
        };
        if let Err(e) = done
            && !self.is_over()
        {
            // The disk is full or gone, or the archive is: no use going on.
            let path = self.state.current.lock().unwrap().clone();
            self.fail(&path, &e);
            return false;
        }
        // Last, so that nothing was ever written through one of them.
        for (want, depth) in std::mem::take(&mut self.links) {
            let Kind::Link(to) = &self.archive.node(want.node).kind else {
                continue;
            };
            let done = if stays(to, depth) {
                fresh(&want.to, false, |at| std::os::unix::fs::symlink(&**to, at)).map(drop)
            } else {
                Err(Trouble::Outside.into())
            };
            if let Err(e) = done {
                self.fail(&want.from, &e)
            }
        }
        // From the inside out: writing into a folder changes its date.
        for (path, id) in std::mem::take(&mut self.folders).iter().rev() {
            let node = self.archive.node(*id);
            let done = File::open(path).and_then(|f| self.finish(&f, node, 0o755, 0o700));
            if let Err(e) = done {
                self.fail(path, &e);
                return false;
            }
        }
        true
    }
    /// The date and the permissions, without those that make a program run as
    /// someone else or let others write. Fails only if macOS would not know any
    /// more that it was downloaded.
    fn finish(&self, file: &File, node: &Node, usual: u32, least: u32) -> io::Result<()> {
        if let Ok(Some(mark)) = &self.mark {
            // SAFETY: an open file, a name that ends in a zero and a live buffer.
            let done = unsafe {
                libc::fsetxattr(
                    file.as_raw_fd(),
                    QUARANTINE.as_ptr(),
                    mark.as_ptr().cast(),
                    mark.len(),
                    0,
                    0,
                )
            };
            let e = io::Error::last_os_error();
            // Some disks have no room for marks, whoever writes them.
            if done != 0 && e.raw_os_error() != Some(libc::ENOTSUP) {
                return Err(e);
            }
        }
        let mode = if node.mode & 0o777 == 0 {
            usual
        } else {
            node.mode
        };
        let _ = file.set_permissions(Permissions::from_mode(mode & 0o755 | least));
        if node.modified > 0 {
            let date =
                std::time::UNIX_EPOCH.checked_add(Duration::from_millis(node.modified as u64));
            if let Some(date) = date {
                let _ = file.set_modified(date);
            }
        }
        Ok(())
    }
    fn begin(&self, want: &Want) {
        *self.state.current.lock().unwrap() = want.from.clone();
        self.state.items_done.fetch_add(1, Relaxed);
        self.state.notify_throttled(Duration::from_millis(50))
    }
    /// Write one file. An error of the disk it goes to ends everything, one of
    /// the archive only this file.
    fn write(&mut self, want: &Want, from: &mut dyn Read) -> io::Result<Option<PathBuf>> {
        let node = self.archive.node(want.node);
        let (mut file, path) = match create(&want.to) {
            Ok(made) => made,
            // A name this disk can't have.
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENAMETOOLONG | libc::EILSEQ)) => {
                self.fail(&want.from, &e);
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        if self.buf.is_empty() {
            self.buf.resize(HOLE.len(), 0);
        }
        let mut long = 0;
        let mut left = node.size;
        let failed = loop {
            if self.is_over() {
                break Some(Trouble::Stopped.into());
            }
            match from.read(&mut self.buf) {
                Ok(0) if left > 0 => break Some(Trouble::Broken.into()),
                // Its last part can be a hole, which only the length tells.
                Ok(0) => break file.set_len(long).err(),
                Ok(n) => {
                    let done = if self.buf[..n] == HOLE {
                        file.seek(SeekFrom::Current(n as i64)).map(drop)
                    } else {
                        file.write_all(&self.buf[..n])
                    };
                    long += n as u64;
                    if let Err(e) = done {
                        let _ = fs::remove_file(&path);
                        return Err(e);
                    }
                    left = left.saturating_sub(n as u64);
                    self.state.bytes_done.fetch_add(n as u64, Relaxed);
                    self.state.notify_throttled(Duration::from_millis(50))
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => break Some(e),
            }
        };
        if let Some(e) = failed {
            let _ = fs::remove_file(&path);
            if !self.is_over() {
                self.fail(&want.from, &e)
            }
            return Ok(None);
        }
        if let Err(e) = self.finish(&file, node, 0o644, 0o400) {
            let _ = fs::remove_file(&path);
            self.fail(&want.from, &e);
            return Ok(None);
        }
        Ok(Some(path))
    }
    fn zip(&mut self, file: File, files: &[Want]) -> io::Result<()> {
        let mut reader = zip::Reader::from_start(128 << 10, file);
        for want in files {
            if self.is_over() {
                return Ok(());
            }
            self.begin(want);
            let node = self.archive.node(want.node);
            let opened = match node.data {
                Data::Zip(place) => zip::open(&mut reader, place, node.size, self.stop),
                Data::Bad(why) => Err(why.into()),
                _ => Err(Trouble::Broken.into()),
            };
            match opened {
                Ok(mut from) => drop(self.write(want, &mut *from)?),
                Err(e) => self.fail(&want.from, &e),
            }
        }
        self.archive.check(reader.get_ref())
    }
    fn tar(&mut self, file: File, files: &[Want]) -> io::Result<()> {
        let same = file.try_clone()?;
        let mut from = tar::Source::new(file, self.stop)?;
        let mut last: Option<(u64, PathBuf)> = None;
        for want in files {
            self.begin(want);
            let node = self.archive.node(want.node);
            let place = match node.data {
                Data::Tar(place) => place,
                Data::Bad(why) => {
                    self.fail(&want.from, &why.into());
                    continue;
                }
                _ => {
                    self.fail(&want.from, &Trouble::Broken.into());
                    continue;
                }
            };
            // Another name for the same file: its bytes went by already.
            if let Some((at, path)) = &last
                && *at == place.at
                && node.size > 0
            {
                let mut from = File::open(path)?;
                self.write(want, &mut from)?;
                continue;
            }
            from.go(place.at)?;
            last = match from.file(place, node.size) {
                Ok(mut from) => self.write(want, &mut *from)?,
                Err(e) => {
                    self.fail(&want.from, &e);
                    None
                }
            }
            .map(|path| (place.at, path))
        }
        self.archive.check(&same)
    }
}
const QUARANTINE: &std::ffi::CStr = c"com.apple.quarantine";
/// Where the archive was downloaded from makes macOS ask before running what
/// is in it. Taking it out must not lose that.
fn quarantine(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // Far more than there ever is in one.
    let mut mark = vec![0u8; 64 << 10];
    // SAFETY: two strings that end in a zero and as much room as is said.
    let n = unsafe {
        libc::getxattr(
            path.as_ptr(),
            QUARANTINE.as_ptr(),
            mark.as_mut_ptr().cast(),
            mark.len(),
            0,
            0,
        )
    };
    if let Ok(n) = usize::try_from(n) {
        mark.truncate(n);
        return Ok(Some(mark));
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::ENOATTR | libc::ENOTSUP) => Ok(None),
        _ => Err(e),
    }
}

/// Do something in a job, which shows a card and can be stopped, and wait.
fn job<T: Send + 'static>(
    out: &mut Outcome,
    tx: &async_channel::Sender<Arc<State>>,
    work: impl FnOnce(&State, &Stop) -> T + Send + 'static,
) -> Option<T> {
    let answer = Arc::new(Mutex::new(None));
    let (shared, own) = std::sync::mpsc::channel();
    let to = answer.clone();
    let job = Job::start(move |state| {
        let Ok(shared) = own.recv() else { return };
        let done = work(state, &Stop::Job(shared));
        *super::held(&to) = Some(done)
    });
    let _ = shared.send(job.0.clone());
    out.follow(job, tx);
    if out.cancelled {
        return None;
    }
    super::held(&answer).take()
}

/// Things to take out of one archive.
type Load = (Arc<Archive>, Vec<Want>);
/// Take them out into the scratch folders and from there to where they go.
fn deliver(
    loads: Vec<Load>,
    // Where each is written first, where it goes and what it was in the archive.
    mut places: Vec<(PathBuf, PathBuf, PathBuf)>,
    policy: Conflict,
    approved: Option<HashMap<PathBuf, Identity>>,
    mut out: Outcome,
    tx: &async_channel::Sender<Arc<State>>,
) -> Outcome {
    let Some((_, first, _)) = places.first() else {
        return out;
    };
    let needed = loads.iter().map(|(archive, wants)| room(archive, wants));
    let needed = needed.fold(0, u64::saturating_add);
    let free = first.parent().and_then(platform::free_space);
    if !fits(needed, free) {
        let why = crate::locale::trf(
            "It needs %1$@, and only %2$@ are free.",
            &[&platform::bytes(Some(needed)), &platform::bytes(free)],
        );
        out.errors
            .extend(places.into_iter().map(|(_, _, from)| (from, why.clone())));
        return out;
    }
    job(&mut out, tx, move |state, stop| {
        for (archive, wants) in &loads {
            let sizes = wants.iter().map(|w| archive.node(w.node).size);
            let size = sizes.fold(0, u64::saturating_add);
            state.bytes_total.fetch_add(size, Relaxed);
        }
        for (archive, wants) in loads {
            let tops: Vec<_> = wants.iter().map(|w| w.to.clone()).collect();
            if !Taking::new(&archive, state, stop).take(wants) {
                // Half of something must not pass for all of it.
                for path in tops {
                    let _ = fs::remove_file(&path).or_else(|_| fs::remove_dir_all(&path));
                }
            }
        }
    });
    if out.cancelled {
        return out;
    }
    places.retain(|(at, ..)| at.symlink_metadata().is_ok());
    let pairs = places.iter().map(|(at, to, _)| (at.clone(), to.clone()));
    let moved = operations::transfer(Action::Move, pairs.collect(), Some(policy), approved, tx);
    if !moved.errors.is_empty() {
        let by_at: HashMap<PathBuf, PathBuf> = places
            .iter()
            .map(|(at, _, from)| (at.clone(), from.clone()))
            .collect();
        let told = |path: PathBuf| {
            // Nobody knows the scratch folder.
            for ancestor in path.ancestors() {
                if let Some(from) = by_at.get(ancestor) {
                    let rest = path.strip_prefix(ancestor).unwrap_or(Path::new(""));
                    return if rest.as_os_str().is_empty() {
                        from.clone()
                    } else {
                        from.join(rest)
                    };
                }
            }
            path
        };
        out.errors
            .extend(moved.errors.into_iter().map(|(p, why)| (told(p), why)));
    }
    out.made.extend(moved.made);
    out.cancelled = moved.cancelled;
    // For whoever asked these are copies, and that is what undo takes back.
    let mut copies = match out.inverse.take() {
        Some(Work::Trash(copies)) => copies,
        _ => vec![],
    };
    if let Some(Work::Transfer(_, back, _)) = moved.inverse {
        copies.extend(back.into_iter().map(|(made, _)| made))
    }
    out.inverse = (!copies.is_empty()).then_some(Work::Trash(copies));
    out
}
/// Copy items out of archives, each to a place of its own. `others` are on the
/// disk and were chosen together with them.
pub fn unpack_some(
    items: Pairs,
    others: Pairs,
    policy: Conflict,
    approved: Option<HashMap<PathBuf, Identity>>,
    tx: &async_channel::Sender<Arc<State>>,
) -> Outcome {
    let mut out = if others.is_empty() {
        Outcome::default()
    } else {
        operations::transfer(Action::Copy, others, Some(policy), approved.clone(), tx)
    };
    if out.cancelled {
        return out;
    }
    let found = job(&mut out, tx, move |_, stop| {
        let mut cached: Option<(PathBuf, Arc<Archive>)> = None;
        let mut resolve = |from: &Path| -> io::Result<Spot> {
            stop.check()?;
            let (archive, rel) = if let Some((file, arch)) = &cached
                && let Ok(rel) = from.strip_prefix(file)
            {
                (arch.clone(), rel)
            } else {
                let file = around(from).ok_or_else(gone)?;
                let arch = load(&file, stop)?;
                cached = Some((file, arch.clone()));
                let (file, _) = cached.as_ref().unwrap();
                let rel = from.strip_prefix(file).unwrap_or(Path::new(""));
                (arch, rel)
            };
            let mut spot = Spot { archive, node: 0 };
            for step in rel {
                spot = enter(spot, stop)?;
                let up = spot.archive.behind(spot.node).ok_or_else(gone)?;
                spot.node = spot
                    .archive
                    .child(up, &step.to_string_lossy())
                    .ok_or_else(gone)?;
            }
            // Alone, a link leads to nothing, or to something of yours with
            // that name. What it stands for is what was meant.
            if let Kind::Link(_) = &spot.archive.node(spot.node).kind {
                spot.node = spot.archive.behind(spot.node).ok_or(Trouble::Outside)?
            }
            Ok(spot)
        };
        items
            .into_iter()
            .map(|(from, to)| {
                let spot = resolve(&from);
                (from, to, spot)
            })
            .collect::<Vec<_>>()
    });
    let mut scratches: HashMap<PathBuf, (Scratch, HashSet<String>)> = HashMap::new();
    let mut loads: Vec<Load> = vec![];
    let mut places = vec![];
    for (n, (from, to, spot)) in found.into_iter().flatten().enumerate() {
        let ready = spot.and_then(|spot| {
            let place = to.parent().ok_or_else(gone)?;
            if !scratches.contains_key(place) {
                scratches.insert(place.to_owned(), (Scratch::beside(place)?, HashSet::new()));
            }
            let (scratch, used) = scratches.get_mut(place).unwrap();
            let file_name = to.file_name().ok_or_else(gone)?;
            let folded = found_core::name::fold(&file_name.to_string_lossy());
            let at = if used.insert(folded) {
                scratch.0.join(file_name)
            } else {
                // Only create a numbered subdir when names collide case-insensitively.
                let mut sub = n.to_string();
                while !used.insert(found_core::name::fold(&sub)) {
                    sub.push('_');
                }
                let own = scratch.0.join(&sub);
                private(&own)?;
                own.join(file_name)
            };
            Ok((spot, at))
        });
        match ready {
            Ok((spot, at)) => {
                let want = Want {
                    node: spot.node,
                    from: from.clone(),
                    to: at.clone(),
                };
                places.push((at, to, from));
                let same = |(a, _): &&mut Load| Arc::ptr_eq(a, &spot.archive);
                match loads.iter_mut().find(same) {
                    Some((_, wants)) => wants.push(want),
                    None => loads.push((spot.archive, vec![want])),
                }
            }
            Err(e) => out.fail_with(from, &e),
        }
    }
    deliver(loads, places, policy, approved, out, tx)
}
/// Unpack whole archives into a folder. One with a single item at its top gives
/// just that, others get a folder with their own name. What is there already
/// stays, as when macOS unpacks something.
pub fn unpack_all(
    files: Vec<PathBuf>,
    into: &Path,
    tx: &async_channel::Sender<Arc<State>>,
) -> Outcome {
    let mut out = Outcome::default();
    let scratch = match Scratch::beside(into) {
        Ok(scratch) => scratch,
        Err(e) => {
            files.into_iter().for_each(|file| out.fail_with(file, &e));
            return out;
        }
    };
    let opened = job(&mut out, tx, move |state, stop| {
        let open = |file: PathBuf| {
            *state.current.lock().unwrap() = file.clone();
            let archive = whole(&file, stop);
            (file, archive)
        };
        files.into_iter().map(open).collect::<Vec<_>>()
    });
    let (mut loads, mut places) = (vec![], vec![]);
    for (n, (file, archive)) in opened.into_iter().flatten().enumerate() {
        let own = scratch.0.join(n.to_string());
        let opened = private(&own).and(archive);
        let archive = match opened {
            Ok(archive) => archive,
            Err(e) => {
                out.fail_with(file, &e);
                continue;
            }
        };
        let left = archive.left_out.iter();
        out.errors
            .extend(left.map(|(name, why)| (file.join(name), why.words())));
        if archive.cut {
            out.errors.push((file.clone(), Trouble::Broken.words()))
        }
        let tops: Vec<_> = archive.tops().collect();
        // The top itself is a folder as good as any other in there.
        let (node, name, from) = if let [one] = tops[..] {
            let name = archive.node(one).name.to_string();
            (one, name.clone(), file.join(name))
        } else {
            let name = crate::name(&file);
            (0, stem(&name).replace('/', ":"), file)
        };
        let to = own.join(&name);
        places.push((to.clone(), into.join(name), from.clone()));
        loads.push((archive.clone(), vec![Want { node, from, to }]))
    }
    deliver(loads, places, Conflict::KeepBoth, None, out, tx)
}
/// The archive at this path, which can be one inside another.
fn whole(path: &Path, stop: &Stop) -> io::Result<Arc<Archive>> {
    let spot = find(path, stop)?;
    let spot = spot.map(|spot| enter(spot, stop)).transpose()?;
    match spot {
        Some(spot) if spot.node == 0 => Ok(spot.archive),
        _ => Err(Trouble::Unsupported.into()),
    }
}

/// Files that were taken out for another app or Quick Look, in a folder only
/// this user can look into.
#[derive(Default)]
struct Out {
    root: Option<PathBuf>,
    next: usize,
    known: HashMap<(PathBuf, i64, u32), PathBuf>,
}
static OUT: Mutex<Option<Out>> = Mutex::new(None);
const OUTSIDE: &str = "found-inside-";
fn out_folder() -> io::Result<PathBuf> {
    let mut out = super::held(&OUT);
    let out = out.get_or_insert_default();
    let root = match out.root.clone().filter(|p| p.is_dir()) {
        Some(root) => root,
        None => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let name = format!("{OUTSIDE}{}-{now:x}", std::process::id());
            let root = std::env::temp_dir().join(name);
            // Fails if someone else was there first.
            private(&root)?;
            out.root.insert(root).clone()
        }
    };
    out.next += 1;
    let own = root.join(out.next.to_string());
    private(&own)?;
    Ok(own)
}
/// Takes a single file out, once for each version of its archive. What another
/// app would write to it is lost with it, so it can't be written to.
pub fn one(spot: &Spot, stop: &Stop) -> io::Result<PathBuf> {
    take_one(spot, stop, NESTED)
}
fn take_one(spot: &Spot, stop: &Stop, most: u64) -> io::Result<PathBuf> {
    let archive = &spot.archive;
    let node = archive.node(spot.node);
    if !matches!(node.kind, Kind::File) {
        return Err(io::Error::from_raw_os_error(libc::EISDIR));
    }
    let key = (archive.file.clone(), archive.stamp(), spot.node);
    let known = super::held(&OUT)
        .as_ref()
        .and_then(|out| out.known.get(&key).cloned());
    if let Some(path) = known.filter(|p| p.is_file()) {
        return Ok(path);
    }
    if node.size > most {
        return Err(Trouble::TooLarge.into());
    }
    let own = Scratch(out_folder()?);
    if !fits(node.size, platform::free_space(&own.0)) {
        return Err(io::Error::from_raw_os_error(libc::ENOSPC));
    }
    let to = own.0.join(&*node.name);
    let state = State::default();
    Taking::new(archive, &state, stop).take(vec![Want {
        node: spot.node,
        from: to.clone(),
        to: to.clone(),
    }]);
    stop.check()?;
    if let Some(failure) = state.failures.lock().unwrap().first() {
        return Err(match Trouble::from_code(failure.code) {
            Some(why) => why.into(),
            None => io::Error::from_raw_os_error(failure.code.max(1)),
        });
    }
    fs::set_permissions(&to, Permissions::from_mode(0o444))?;
    // It stays from here on.
    std::mem::forget(own);
    let mut out = super::held(&OUT);
    let known = &mut out.get_or_insert_default().known;
    known.insert(key, to.clone());
    Ok(to)
}
/// Where this file in an archive was already taken out, if it is still there.
pub fn cached(path: &Path, stop: &Stop) -> Option<PathBuf> {
    let spot = find(path, stop).ok()??;
    let node = spot.archive.behind(spot.node)?;
    let key = (spot.archive.file.clone(), spot.archive.stamp(), node);
    super::held(&OUT)
        .as_ref()
        .and_then(|out| out.known.get(&key).cloned())
        .filter(|p| p.is_file())
}
/// The same files, with those in archives taken out so that others can open
/// them, and what did not work. Folders in an archive stay where they are.
pub fn bring_out(
    files: Vec<PathBuf>,
    most: u64,
    stop: &Stop,
) -> (Vec<PathBuf>, Vec<(PathBuf, String)>) {
    enum Slot {
        Pending,
        Ready(PathBuf),
        Failed(PathBuf, String),
    }
    struct Item {
        slots: Vec<(usize, PathBuf)>,
        node: u32,
        key: (PathBuf, i64, u32),
        own: Scratch,
        to: PathBuf,
    }
    let mut slots: Vec<Slot> = (0..files.len()).map(|_| Slot::Pending).collect();
    let mut batches: Vec<(Arc<Archive>, Vec<Item>)> = vec![];

    for (idx, file) in files.into_iter().enumerate() {
        if !super::is_inside(&file) {
            slots[idx] = Slot::Ready(file);
            continue;
        }
        let spot = match find(&file, stop) {
            Ok(Some(spot)) => spot,
            Ok(None) => {
                slots[idx] = Slot::Ready(file);
                continue;
            }
            Err(e) => {
                slots[idx] = Slot::Failed(file, operations::explain(error_code(&e)));
                continue;
            }
        };
        let Some(node_id) = spot.archive.behind(spot.node) else {
            let e: io::Error = Trouble::Outside.into();
            slots[idx] = Slot::Failed(file, operations::explain(error_code(&e)));
            continue;
        };
        let node = spot.archive.node(node_id);
        if !matches!(node.kind, Kind::File) {
            let e = io::Error::from_raw_os_error(libc::EISDIR);
            slots[idx] = Slot::Failed(file, operations::explain(error_code(&e)));
            continue;
        }
        let key = (spot.archive.file.clone(), spot.archive.stamp(), node_id);
        let known = super::held(&OUT)
            .as_ref()
            .and_then(|out| out.known.get(&key).cloned());
        if let Some(path) = known.filter(|p| p.is_file()) {
            slots[idx] = Slot::Ready(path);
            continue;
        }
        if node.size > most {
            let e: io::Error = Trouble::TooLarge.into();
            slots[idx] = Slot::Failed(file, operations::explain(error_code(&e)));
            continue;
        }
        // Group uncached spots by Arc<Archive> and deduplicate identical nodes.
        let batch = match batches
            .iter_mut()
            .find(|(a, _)| Arc::ptr_eq(a, &spot.archive))
        {
            Some((_, items)) => items,
            None => {
                batches.push((spot.archive.clone(), vec![]));
                &mut batches.last_mut().unwrap().1
            }
        };
        if let Some(existing) = batch.iter_mut().find(|it| it.node == node_id) {
            existing.slots.push((idx, file));
            continue;
        }
        let own = match out_folder().map(Scratch) {
            Ok(own) => own,
            Err(e) => {
                slots[idx] = Slot::Failed(file, operations::explain(error_code(&e)));
                continue;
            }
        };
        let to = own.0.join(&*node.name);
        batch.push(Item {
            slots: vec![(idx, file)],
            node: node_id,
            key,
            own,
            to,
        });
    }

    for (archive, items) in batches {
        if items.is_empty() {
            continue;
        }
        let fail_item = |slots: &mut [Slot], item: Item, code: i32| {
            let why = operations::explain(code);
            for (idx, file) in item.slots {
                slots[idx] = Slot::Failed(file, why.clone());
            }
            drop(item.own);
        };
        if let Err(e) = stop.check() {
            let code = error_code(&e);
            for item in items {
                fail_item(&mut slots, item, code);
            }
            continue;
        }
        let needed = items
            .iter()
            .map(|it| archive.node(it.node).size)
            .fold(0u64, u64::saturating_add);
        if !fits(needed, platform::free_space(&items[0].own.0)) {
            let e = io::Error::from_raw_os_error(libc::ENOSPC);
            let code = error_code(&e);
            for item in items {
                fail_item(&mut slots, item, code);
            }
            continue;
        }
        let wants: Vec<Want> = items
            .iter()
            .map(|it| Want {
                node: it.node,
                from: it.to.clone(),
                to: it.to.clone(),
            })
            .collect();
        let state = State::default();
        let ok = Taking::new(&archive, &state, stop).take(wants);
        if let Err(e) = stop.check() {
            let code = error_code(&e);
            for item in items {
                fail_item(&mut slots, item, code);
            }
            continue;
        }
        let failures = state.failures.lock().unwrap();
        let last_code = failures.last().map(|f| f.code);
        let failed_by_path: HashMap<&Path, i32> = failures
            .iter()
            .map(|f| (f.path.as_path(), f.code))
            .collect();
        let mut ready_keys: Vec<((PathBuf, i64, u32), PathBuf)> = vec![];
        for item in items {
            if let Some(&code) = failed_by_path.get(item.to.as_path()) {
                fail_item(&mut slots, item, code);
                continue;
            }
            if !ok || !item.to.is_file() {
                let code = last_code.unwrap_or_else(|| Trouble::Broken.code());
                fail_item(&mut slots, item, code);
                continue;
            }
            if let Err(e) = fs::set_permissions(&item.to, Permissions::from_mode(0o444)) {
                fail_item(&mut slots, item, error_code(&e));
                continue;
            }
            // It stays from here on.
            std::mem::forget(item.own);
            ready_keys.push((item.key, item.to.clone()));
            for (idx, _) in item.slots {
                slots[idx] = Slot::Ready(item.to.clone());
            }
        }
        drop(failures);
        if !ready_keys.is_empty() {
            let mut out = super::held(&OUT);
            let known = &mut out.get_or_insert_default().known;
            for (key, path) in ready_keys {
                known.insert(key, path);
            }
        }
    }

    let (mut there, mut failed) = (vec![], vec![]);
    for slot in slots {
        match slot {
            Slot::Ready(path) => there.push(path),
            Slot::Failed(file, why) => failed.push((file, why)),
            Slot::Pending => {}
        }
    }
    (there, failed)
}
/// When Found quits: nothing that was looked at stays behind.
pub fn clean_up() {
    if let Some(root) = super::held(&OUT).take().and_then(|out| out.root) {
        let _ = fs::remove_dir_all(root);
    }
}
/// When it starts: the same for one that never got to that.
pub fn tidy_up() {
    let all = fs::read_dir(std::env::temp_dir());
    for entry in all.into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let process = name
            .strip_prefix(OUTSIDE)
            .and_then(|rest| rest.split('-').next()?.parse::<i32>().ok());
        // SAFETY: signal 0 only asks whether the process is there.
        let gone = |id: i32| {
            let there = unsafe { libc::kill(id, 0) == 0 };
            !there && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        };
        if process.is_some_and(|id| id > 0 && gone(id)) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}
#[cfg(test)]
pub mod inner {
    pub use super::{fits, stays};
    /// Where files for other apps are kept, if there are any.
    pub fn root() -> Option<std::path::PathBuf> {
        super::super::held(&super::OUT).as_ref()?.root.clone()
    }
}
