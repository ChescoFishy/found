//! Whether some app still writes to a file. Most downloads say so with their
//! name, but not all of them, and a copy never does.
use std::{
    collections::HashSet,
    ffi::{c_int, c_void},
    os::unix::fs::MetadataExt,
    path::Path,
};

const FILE: u32 = 1;
const FILE_INFO: c_int = 1;
const WRITES: u32 = 2;
/// `PROC_UID_ONLY` of <sys/proc_info.h>.
const PROC_UID_ONLY: u32 = 4;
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
/// opening files while they are counted. Reuses `buf` across calls.
fn whole_into<T: Copy>(buf: &mut Vec<T>, empty: T, ask: impl Fn(&mut [T]) -> usize) -> usize {
    if buf.is_empty() {
        buf.resize(512, empty);
    }
    loop {
        let got = ask(buf);
        if got < buf.len() {
            return got;
        }
        buf.resize(buf.len() * 2, empty);
    }
}
/// Which of the target `(dev, ino)` files are currently open for writing by any
/// process owned by this user. Apps of other people on this Mac can't be asked;
/// then nothing is known, and the size has to do.
pub fn written(targets: &[(u32, u64)]) -> HashSet<(u32, u64)> {
    let mut found = HashSet::new();
    if targets.is_empty() {
        return found;
    }
    let mut remaining: HashSet<(u32, u64)> = targets.iter().copied().collect();
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    let mut apps = Vec::new();
    let app_count = whole_into(&mut apps, 0 as c_int, |room| {
        let size = size_of_val(room) as c_int;
        // SAFETY: the buffer is as large as it says.
        let got = unsafe { libc::proc_listpids(PROC_UID_ONLY, uid, room.as_mut_ptr().cast(), size) };
        got.max(0) as usize / size_of::<c_int>()
    });
    // SAFETY: these are numbers, for which nothing but zeros is fine.
    let none: libc::proc_fdinfo = unsafe { std::mem::zeroed() };
    let mut fds = Vec::new();
    for &app in &apps[..app_count] {
        let fd_count = whole_into(&mut fds, none, |room| {
            let size = size_of_val(room) as c_int;
            let to: *mut c_void = room.as_mut_ptr().cast();
            // SAFETY: the buffer is as large as it says.
            let got = unsafe { libc::proc_pidinfo(app, libc::PROC_PIDLISTFDS, 0, to, size) };
            got.max(0) as usize / size_of::<libc::proc_fdinfo>()
        });
        for f in &fds[..fd_count] {
            if f.proc_fdtype != FILE {
                continue;
            }
            let mut open: Open = unsafe { std::mem::zeroed() };
            let size = size_of::<Open>() as c_int;
            // SAFETY: as above.
            let got = unsafe {
                libc::proc_pidfdinfo(app, f.proc_fd, FILE_INFO, (&raw mut open).cast(), size)
            };
            if got == size && open.flags & WRITES != 0 {
                let key = (open.disk, open.number);
                if remaining.remove(&key) {
                    found.insert(key);
                    if remaining.is_empty() {
                        return found;
                    }
                }
            }
        }
    }
    found
}
/// Apps of other people on this Mac can't be asked. Then nothing is known, and
/// the size has to do.
#[cfg_attr(not(test), allow(dead_code))]
pub fn is_written(path: &Path) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    let key = (meta.dev() as u32, meta.ino());
    written(&[key]).contains(&key)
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
#[::core::prelude::v1::test]
fn batched_written_finds_only_files_open_for_writing() {
    assert!(written(&[]).is_empty());
    let base = std::env::temp_dir().join(format!("found-batch-writers-{}", std::process::id()));
    let a = base.with_extension("a");
    let b = base.with_extension("b");
    let c = base.with_extension("c");
    let fa = std::fs::File::create(&a).unwrap();
    std::fs::write(&b, "closed").unwrap();
    let fb_read = std::fs::File::open(&b).unwrap();
    let fc = std::fs::File::create(&c).unwrap();
    let key = |p: &Path| {
        let m = p.symlink_metadata().unwrap();
        (m.dev() as u32, m.ino())
    };
    let (ka, kb, kc) = (key(&a), key(&b), key(&c));
    let got = written(&[ka, kb, kc]);
    assert!(got.contains(&ka));
    assert!(!got.contains(&kb));
    assert!(got.contains(&kc));
    drop((fa, fb_read, fc));
    // A parallel test spawning a subprocess via fork+exec can briefly hold a
    // duplicated O_CLOEXEC descriptor until exec completes.
    let mut cleared = false;
    for _ in 0..25 {
        if written(&[ka, kb, kc]).is_empty() {
            cleared = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(cleared);
    for p in [&a, &b, &c] {
        let _ = std::fs::remove_file(p);
    }
}
