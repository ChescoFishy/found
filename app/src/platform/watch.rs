//! Tells when folders change. Armed before the folder is read, so nothing falls
//! in between. The first event ends it and asks for another reading; closing
//! the other end of the socket ends a wait that nothing came of.
use super::*;
use std::{
    fs::{File, OpenOptions},
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStringExt, fs::OpenOptionsExt, net::UnixStream},
    },
    time::{Duration, Instant},
};
pub struct Watch {
    queue: File,
    /// The first folder, which can be followed when it moves.
    root: Option<File>,
    /// Those it is in: with one of them it moves too, which says nothing to it.
    above: Vec<File>,
    others: Vec<File>,
    reader: UnixStream,
    armed: Instant,
}
/// Each folder that is watched is a file that stays open. A list with more of
/// them open than this is watched for the first ones.
const MOST: usize = 1000;
/// An app may have 256 files open unless it asks for more, and a list with a
/// lot of open folders would leave none to copy with.
pub fn allow_many() {
    const WANTED: libc::rlim_t = 10_240;
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: both calls only use the structure above. Failing changes nothing.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) == 0 && limit.rlim_cur < WANTED {
            limit.rlim_cur = WANTED.min(limit.rlim_max);
            libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
        }
    }
}
impl Watch {
    pub fn new(
        root: &Path,
        others: impl IntoIterator<Item = PathBuf>,
    ) -> io::Result<(Self, UnixStream)> {
        let (reader, writer) = UnixStream::pair()?;
        // kqueue gives a descriptor that is ours. Everything watched stays open
        // as long as it does.
        let fd = unsafe { libc::kqueue() };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let queue = unsafe { File::from_raw_fd(fd) };
        // For events only: a disk can still be ejected while this is open.
        let open = |path: &Path| {
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_EVTONLY)
                .open(path)
                .ok()
        };
        let above: Vec<File> = root.ancestors().skip(1).filter_map(open).collect();
        let root = open(root);
        let others: Vec<File> = others
            .into_iter()
            .take(MOST)
            .filter_map(|p| open(&p))
            .collect();
        let mut changes = vec![event(reader.as_raw_fd(), libc::EVFILT_READ, 0)];
        changes.extend(root.iter().chain(&others).map(|file| {
            event(
                file.as_raw_fd(),
                libc::EVFILT_VNODE,
                libc::NOTE_WRITE | libc::NOTE_RENAME | libc::NOTE_DELETE | libc::NOTE_ATTRIB,
            )
        }));
        changes.extend(above.iter().map(|file| {
            event(
                file.as_raw_fd(),
                libc::EVFILT_VNODE,
                libc::NOTE_RENAME | libc::NOTE_DELETE,
            )
        }));
        let armed = unsafe {
            libc::kevent(
                fd,
                changes.as_ptr(),
                changes.len() as i32,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        };
        if armed < 0 {
            return Err(io::Error::last_os_error());
        }
        let watch = Self {
            queue,
            root,
            above,
            others,
            reader,
            armed: Instant::now(),
        };
        Ok((watch, writer))
    }
    /// One answer: the new path of the first folder if that is what happened.
    pub fn wait(self) -> async_channel::Receiver<Option<PathBuf>> {
        let ready = Instant::now();
        let reading = ready.duration_since(self.armed);
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            // All of it, or what is not used below would be closed right away.
            let mut watch = self;
            let mut ev = event(0, 0, 0);
            loop {
                let n = unsafe {
                    libc::kevent(
                        watch.queue.as_raw_fd(),
                        std::ptr::null(),
                        0,
                        &mut ev,
                        1,
                        std::ptr::null(),
                    )
                };
                if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                if n == 1 && ev.filter == libc::EVFILT_VNODE {
                    // Keep the root and its parents through the pause. A write
                    // can arrive before a rename, or a name can change twice.
                    watch.others.clear();
                    // If an expensive listing is already stale, give a
                    // build writing into it more time between readings.
                    let busy = ready.elapsed() < Duration::from_millis(500)
                        && ev.fflags & (libc::NOTE_DELETE | libc::NOTE_RENAME) == 0;
                    let delay = if busy {
                        (reading.as_millis() * 8).clamp(70, 350)
                    } else {
                        70
                    };
                    let mut stop = libc::pollfd {
                        fd: watch.reader.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    // SAFETY: one live socket. Closing the writer ends the pause.
                    if unsafe { libc::poll(&mut stop, 1, delay as i32) } > 0 {
                        break;
                    }
                    let mut pending = vec![event(0, 0, 0); watch.above.len() + 2];
                    let now = libc::timespec {
                        tv_sec: 0,
                        tv_nsec: 0,
                    };
                    // SAFETY: one slot for each descriptor still registered.
                    let n = unsafe {
                        libc::kevent(
                            watch.queue.as_raw_fd(),
                            std::ptr::null(),
                            0,
                            pending.as_mut_ptr(),
                            pending.len() as i32,
                            &now,
                        )
                    };
                    let more = &pending[..n.max(0) as usize];
                    if more.iter().any(|e| e.filter == libc::EVFILT_READ) {
                        break;
                    }
                    let moved = std::iter::once(&ev).chain(more).any(|e| {
                        let is = |f: &File| e.ident == f.as_raw_fd() as usize;
                        e.fflags & libc::NOTE_RENAME != 0
                            && watch.root.iter().chain(&watch.above).any(is)
                    });
                    let root = watch.root.as_ref().filter(|_| moved);
                    let _ = tx.try_send(root.and_then(place));
                }
                break;
            }
        });
        rx
    }
}
/// Where an open file is now.
fn place(file: &File) -> Option<PathBuf> {
    let mut path = vec![0u8; libc::PATH_MAX as usize];
    // F_GETPATH writes at most PATH_MAX bytes.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, path.as_mut_ptr()) } < 0 {
        return None;
    }
    path.truncate(path.iter().position(|b| *b == 0)?);
    Some(std::ffi::OsString::from_vec(path).into())
}
fn event(fd: i32, filter: i16, fflags: u32) -> libc::kevent {
    libc::kevent {
        ident: fd as usize,
        filter,
        flags: libc::EV_ADD | libc::EV_CLEAR,
        fflags,
        data: 0,
        udata: std::ptr::null_mut(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    /// What a wait says within a moment: nothing yet, that it ended, or news.
    fn within(rx: &async_channel::Receiver<Option<PathBuf>>) -> Option<Option<Option<PathBuf>>> {
        for _ in 0..200 {
            match rx.try_recv() {
                Ok(news) => return Some(Some(news)),
                Err(async_channel::TryRecvError::Closed) => return Some(None),
                Err(async_channel::TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(5))
                }
            }
        }
        None
    }
    fn folder(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("found-{label}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::create_dir_all(dir.join("other")).unwrap();
        dir.canonicalize().unwrap()
    }
    #[::core::prelude::v1::test]
    fn a_reload_can_be_cancelled_even_after_a_write() {
        let dir = folder("stop-write");
        let (watch, stop) = Watch::new(&dir, []).unwrap();
        std::fs::write(dir.join("new"), "").unwrap();
        drop(stop);
        assert_eq!(within(&watch.wait()), Some(None));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[::core::prelude::v1::test]
    fn a_write_does_not_hide_a_move_of_the_parent() {
        let dir = folder("busy-move");
        let root = dir.join("a/b");
        let (watch, _stop) = Watch::new(&root, []).unwrap();
        std::fs::write(root.join("new"), "").unwrap();
        std::fs::rename(dir.join("a"), dir.join("z")).unwrap();
        let news = within(&watch.wait());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(news, Some(Some(Some(dir.join("z/b")))));
    }
    #[::core::prelude::v1::test]
    fn reading_and_sizing_do_not_request_another_reading() {
        let dir = folder("reads");
        let (watch, stop) = Watch::new(&dir, [dir.join("a")]).unwrap();
        let news = watch.wait();
        let order = settings::Options::default().order();
        for _ in 0..10 {
            listing::list(&dir, true, order).unwrap();
            found_core::size::measure(&dir, &found_core::job::State::default()).unwrap();
        }
        std::thread::sleep(Duration::from_millis(100));
        assert!(news.is_empty());
        drop(stop);
        assert_eq!(within(&news), Some(None));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[::core::prelude::v1::test]
    fn many_open_folders_leave_files_to_work_with() {
        let limit = || {
            let mut l = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) };
            l.rlim_cur
        };
        allow_many();
        assert!(limit() >= 10_240, "{}", limit());
        let dir = folder("many");
        let all: Vec<_> = (0..MOST + 50).map(|i| dir.join(format!("{i}"))).collect();
        for path in &all {
            std::fs::create_dir(path).unwrap()
        }
        let (watch, _stop) = Watch::new(&dir, all).unwrap();
        assert_eq!(watch.others.len(), MOST);
        let news = watch.wait();
        std::fs::write(dir.join("7/new"), "").unwrap();
        assert_eq!(within(&news), Some(Some(None)));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[::core::prelude::v1::test]
    fn all_the_folders_are_watched_until_it_is_stopped() {
        let dir = folder("watch");
        let begin = || {
            let (watch, stop) = Watch::new(&dir.join("a/b"), [dir.join("other")]).unwrap();
            let news = watch.wait();
            std::thread::sleep(Duration::from_millis(20));
            (news, stop)
        };
        let (news, _stop) = begin();
        std::fs::write(dir.join("other/new"), "").unwrap();
        assert_eq!(within(&news), Some(Some(None)), "in another folder");
        // Its thread ends too, and what it had open is closed.
        let (news, stop) = begin();
        drop(stop);
        assert_eq!(within(&news), Some(None), "stopped");
        let (news, _stop) = begin();
        std::fs::rename(dir.join("a"), dir.join("z")).unwrap();
        assert_eq!(within(&news), Some(Some(Some(dir.join("z/b")))));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
