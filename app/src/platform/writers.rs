//! Whether some app still writes to a file. Most downloads say so with their
//! name, but not all of them, and a copy never does.
use std::{
    ffi::{c_int, c_void},
    os::unix::fs::MetadataExt,
    path::Path,
};

const FILE: u32 = 1;
const FILE_INFO: c_int = 1;
const WRITES: u32 = 2;
/// `vnode_fdinfo` of <sys/proc_info.h>, as far as it is needed.
#[repr(C)]
#[derive(Clone, Copy)]
struct Open {
    flags: u32,
    status: u32,
    offset: i64,
    kind: i32,
    guard: u32,
    disk: u32,
    mode: u16,
    links: u16,
    number: u64,
    rest: [u64; 17],
}
/// A list of the system, whole: `ask` fills the room it gets and says how many
/// it used. As long as that is all of it there can be more, because apps go on
/// opening files while they are counted.
fn whole<T: Copy>(empty: T, ask: impl Fn(&mut [T]) -> usize) -> Vec<T> {
    let mut all = vec![empty; 512];
    loop {
        let got = ask(&mut all);
        if got < all.len() {
            all.truncate(got);
            return all;
        }
        all = vec![empty; all.len() * 2]
    }
}
/// Apps of other people on this Mac can't be asked. Then nothing is known, and
/// the size has to do.
pub fn is_written(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    let apps = whole(0 as c_int, |room| {
        let size = size_of_val(room) as c_int;
        // SAFETY: the buffer is as large as it says.
        unsafe { libc::proc_listallpids(room.as_mut_ptr().cast(), size) }.max(0) as usize
    });
    apps.into_iter()
        .any(|app| writes(app, (meta.dev() as u32, meta.ino())))
}
fn writes(app: c_int, file: (u32, u64)) -> bool {
    // SAFETY: these are numbers, for which nothing but zeros is fine.
    let none: libc::proc_fdinfo = unsafe { std::mem::zeroed() };
    let all = whole(none, |room| {
        let size = size_of_val(room) as c_int;
        let to: *mut c_void = room.as_mut_ptr().cast();
        // SAFETY: the buffer is as large as it says.
        let got = unsafe { libc::proc_pidinfo(app, libc::PROC_PIDLISTFDS, 0, to, size) };
        got.max(0) as usize / size_of::<libc::proc_fdinfo>()
    });
    all.iter().filter(|f| f.proc_fdtype == FILE).any(|f| {
        let mut open: Open = unsafe { std::mem::zeroed() };
        let size = size_of::<Open>() as c_int;
        // SAFETY: as above.
        let got = unsafe {
            libc::proc_pidfdinfo(app, f.proc_fd, FILE_INFO, (&raw mut open).cast(), size)
        };
        got == size && open.flags & WRITES != 0 && (open.disk, open.number) == file
    })
}

#[::core::prelude::v1::test]
fn a_file_is_written_until_it_is_closed() {
    let path = std::env::temp_dir().join(format!("found-writers-{}", std::process::id()));
    let file = std::fs::File::create(&path).unwrap();
    assert!(is_written(&path));
    drop(file);
    assert!(!is_written(&path));
    // Looking at it does no harm.
    let _file = std::fs::File::open(&path).unwrap();
    assert!(!is_written(&path));
    // Another app counts as well.
    let mut other = std::process::Command::new("/bin/cat")
        .stdin(std::process::Stdio::piped())
        .stdout(
            std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap(),
        )
        .spawn()
        .unwrap();
    assert!(is_written(&path));
    drop(other.stdin.take());
    other.wait().unwrap();
    assert!(!is_written(&path));
    std::fs::remove_file(&path).unwrap();
    assert!(!is_written(&path));
}
#[::core::prelude::v1::test]
fn a_busy_app_is_asked_as_well() {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let path = std::env::temp_dir().join(format!("found-busy-{}", std::process::id()));
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        // Other files come and go while the list of them is read.
        for _ in 0..3 {
            s.spawn(|| {
                while !done.load(Relaxed) {
                    let all: Vec<_> = (0..400).map(|_| std::fs::File::open("/dev/null")).collect();
                    drop(all)
                }
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        let file = std::fs::File::create(&path).unwrap();
        let missed = (0..100).filter(|_| !is_written(&path)).count();
        done.store(true, Relaxed);
        drop(file);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(missed, 0)
    })
}
