//! Which programs are at work inside a folder: the ones that are in it, have a
//! file of it open, or were started with it.
use super::*;
use std::os::unix::ffi::OsStrExt;

/// They look at every file there is, and let go of it.
const READERS: [&str; 5] = [
    "mds",
    "mds_stores",
    "mdworker",
    "mdworker_shared",
    "mdbulkimport",
];

const PIDLISTFDS: i32 = 1;
const PIDVNODEPATHINFO: i32 = 9;
const FDVNODEPATHINFO: i32 = 2;
const FDTYPE_VNODE: u32 = 1;
/// The size of a `vnode_info`, which goes before each path.
const INFO: usize = 152;
const PATH: usize = 1024;
/// The size of a `proc_fileinfo`, which goes before it for an open file.
const FILE: usize = 24;

#[repr(C)]
#[derive(Clone, Copy)]
struct Fd {
    fd: i32,
    kind: u32,
}

/// The path macOS wrote at a place, up to its zero.
fn path_at(raw: &[u8], at: usize) -> &[u8] {
    let raw = &raw[at..at + PATH];
    &raw[..raw.iter().position(|&b| b == 0).unwrap_or(PATH)]
}
fn within(path: &[u8], root: &[u8]) -> bool {
    path.strip_prefix(root)
        .is_some_and(|rest| rest.is_empty() || rest[0] == b'/')
}
fn holds(pid: i32, root: &[u8]) -> bool {
    // Its own folder, and the one it takes for `/`.
    let mut raw = [0u8; 2 * (INFO + PATH)];
    let size = raw.len() as i32;
    // SAFETY: macOS writes at most as many bytes as it is told there are.
    let got =
        unsafe { libc::proc_pidinfo(pid, PIDVNODEPATHINFO, 0, raw.as_mut_ptr().cast(), size) };
    if got == size && within(path_at(&raw, INFO), root) {
        return true;
    }
    // SAFETY: without a place to write to it only says how much there is.
    let need = unsafe { libc::proc_pidinfo(pid, PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if need <= 0 {
        return false;
    }
    let each = std::mem::size_of::<Fd>();
    // Some more, for those that are opened meanwhile.
    let mut all = vec![Fd { fd: 0, kind: 0 }; need as usize / each + 32];
    let size = (all.len() * each) as i32;
    // SAFETY: as above, and a `Fd` is as macOS writes it.
    let got = unsafe { libc::proc_pidinfo(pid, PIDLISTFDS, 0, all.as_mut_ptr().cast(), size) };
    all.truncate(got.max(0) as usize / each);
    all.iter().filter(|f| f.kind == FDTYPE_VNODE).any(|f| {
        let mut raw = [0u8; FILE + INFO + PATH];
        let size = raw.len() as i32;
        // SAFETY: as above.
        let got = unsafe {
            libc::proc_pidfdinfo(pid, f.fd, FDVNODEPATHINFO, raw.as_mut_ptr().cast(), size)
        };
        got == size && within(path_at(&raw, FILE + INFO), root)
    })
}
fn name_of(pid: i32) -> String {
    let mut raw = [0u8; 256];
    // SAFETY: as above.
    let got = unsafe { libc::proc_name(pid, raw.as_mut_ptr().cast(), raw.len() as u32) };
    String::from_utf8_lossy(&raw[..got.max(0) as usize]).into_owned()
}
/// Whether a command mentions the folder or something in it.
fn mentions(command: &str, root: &str) -> bool {
    command.match_indices(root).any(|(at, _)| {
        let next = command[at + root.len()..].chars().next();
        next.is_none_or(|c| matches!(c, '/' | ' ' | '"' | '\'' | ':'))
    })
}

/// The name of a program that uses a folder. An error if that can't be told.
pub fn program(root: &Path) -> Result<Option<String>, String> {
    let me = std::process::id() as i32;
    let mut pids = vec![0i32; 16384];
    let size = (pids.len() * 4) as i32;
    // SAFETY: as above.
    let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(got.max(0) as usize);
    if !pids.contains(&me) {
        return Err(tr("Found can’t see which apps are running."));
    }
    let bytes = root.as_os_str().as_bytes();
    let is_reader = |name: &str| READERS.contains(&name);
    let mut found = pids
        .into_iter()
        .filter(|&pid| pid > 0 && pid != me && holds(pid, bytes))
        .map(name_of);
    if let Some(name) = found.find(|n| !is_reader(n)) {
        return Ok(Some(name));
    }
    // An editor may only have been told which folder to open.
    let Some(root) = root.to_str() else {
        return Err(tr("Found can’t see which apps are running."));
    };
    let mut ps = std::process::Command::new("/bin/ps");
    ps.args(["-axww", "-o", "pid=,command="])
        .env("LC_ALL", "en_US.UTF-8");
    let raw = look::run(&mut ps, Duration::from_secs(10))?;
    let text = String::from_utf8_lossy(&raw);
    let line = text.lines().map(str::trim_start).find_map(|line| {
        let (pid, command) = line.split_once(' ')?;
        let other = pid.parse::<i32>().ok()? != me;
        (other && mentions(command, root)).then_some(command.trim_start())
    });
    Ok(line.map(|command| {
        let program = command.split(" -").next().unwrap_or(command);
        let program = program.split(root).next().unwrap_or(program).trim();
        name(Path::new(if program.is_empty() {
            command
        } else {
            program
        }))
    }))
}

/// The same, but for what is over in a moment: Found asks Git about its
/// repositories now and then, and a program it is about to start is still
/// called like Found itself. One without a name has just ended.
pub fn steadily(root: &Path) -> Result<Option<String>, String> {
    let own = name_of(std::process::id() as i32);
    for _ in 0..6 {
        match program(root)? {
            Some(name) if name.is_empty() || name == "git" || name == own => {
                std::thread::sleep(Duration::from_millis(350))
            }
            other => return Ok(other),
        }
    }
    program(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn a_folder_is_not_the_one_whose_name_goes_on() {
        assert!(within(b"/a/b", b"/a/b"));
        assert!(within(b"/a/b/c", b"/a/b"));
        assert!(!within(b"/a/bc", b"/a/b"));
        assert!(mentions("node /a/b/server.js", "/a/b"));
        assert!(mentions("code /a/b", "/a/b"));
        assert!(!mentions("code /a/bc", "/a/b"));
    }
}
