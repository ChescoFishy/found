//! Arm the watch before reading the folder. The first event ends the watch and
//! schedules another read. Closing the other socket cancels a blocked kevent.
use super::*;
use std::{
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStringExt, net::UnixStream},
    },
};
pub struct Watch {
    queue: File,
    files: Vec<File>,
    _reader: UnixStream,
}
impl Watch {
    pub fn new(paths: impl Iterator<Item = PathBuf>) -> io::Result<(Self, UnixStream)> {
        let (reader, writer) = UnixStream::pair()?;
        // kqueue returns an owned descriptor. All watched files are kept open
        // for its entire lifetime, including during cancellation.
        let fd = unsafe { libc::kqueue() };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let queue = unsafe { File::from_raw_fd(fd) };
        let files = paths
            .filter_map(|path| File::open(path).ok())
            .collect::<Vec<_>>();
        let mut changes = vec![event(reader.as_raw_fd(), libc::EVFILT_READ, 0)];
        for file in &files {
            changes.push(event(
                file.as_raw_fd(),
                libc::EVFILT_VNODE,
                libc::NOTE_WRITE | libc::NOTE_RENAME | libc::NOTE_DELETE | libc::NOTE_ATTRIB,
            ));
        }
        if unsafe {
            libc::kevent(
                fd,
                changes.as_ptr(),
                changes.len() as i32,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok((
            Self {
                queue,
                files,
                _reader: reader,
            },
            writer,
        ))
    }
    pub fn wait(self) -> async_channel::Receiver<Option<PathBuf>> {
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || unsafe {
            let mut ev = std::mem::zeroed::<libc::kevent>();
            loop {
                let n = libc::kevent(
                    self.queue.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    &mut ev,
                    1,
                    std::ptr::null(),
                );
                if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                if n == 1 && ev.filter == libc::EVFILT_VNODE {
                    let moved = self.files.first().and_then(|f| {
                        if ev.ident != f.as_raw_fd() as usize || ev.fflags & libc::NOTE_RENAME == 0
                        {
                            return None;
                        }
                        let mut buf = vec![0u8; libc::PATH_MAX as usize];
                        if libc::fcntl(f.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) < 0 {
                            return None;
                        }
                        buf.truncate(buf.iter().position(|b| *b == 0)?);
                        Some(PathBuf::from(std::ffi::OsString::from_vec(buf)))
                    });
                    let _ = tx.try_send(moved);
                }
                break;
            }
        });
        rx
    }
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
