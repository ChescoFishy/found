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
};
pub struct Watch {
    queue: File,
    /// The first folder, which can be followed when it moves.
    root: Option<File>,
    /// Those it is in: with one of them it moves too, which says nothing to it.
    above: Vec<File>,
    _others: Vec<File>,
    _reader: UnixStream,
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
        let others: Vec<File> = others.into_iter().filter_map(|p| open(&p)).collect();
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
            _others: others,
            _reader: reader,
        };
        Ok((watch, writer))
    }
    /// One answer: the new path of the first folder if that is what happened.
    pub fn wait(self) -> async_channel::Receiver<Option<PathBuf>> {
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            // All of it, or what is not used below would be closed right away.
            let watch = self;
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
                    let is = |f: &File| ev.ident == f.as_raw_fd() as usize;
                    let moved = ev.fflags & libc::NOTE_RENAME != 0
                        && watch.root.iter().chain(&watch.above).any(is);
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
        flags: libc::EV_ADD | libc::EV_ONESHOT,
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
