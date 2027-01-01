//! Which programs are at work inside a folder: the ones that are in it, have a
//! file of it open, or were started with it.
use super::*;
use std::os::unix::ffi::OsStrExt;

/// They look at every file there is, and let go of it.
const READERS: [&[u8]; 5] = [
    b"mds",
    b"mds_stores",
    b"mdworker",
    b"mdworker_shared",
    b"mdbulkimport",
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
fn is_reader(name: &[u8]) -> bool {
    READERS.contains(&name)
}
fn name_bytes(pid: i32, raw: &mut [u8; 256]) -> &[u8] {
    // SAFETY: macOS writes at most as many bytes as it is told there are.
    let got = unsafe { libc::proc_name(pid, raw.as_mut_ptr().cast(), raw.len() as u32) };
    &raw[..got.max(0) as usize]
}
fn name_of(pid: i32) -> String {
    let mut raw = [0u8; 256];
    String::from_utf8_lossy(name_bytes(pid, &mut raw)).into_owned()
}
fn list_fds(pid: i32, fd_buf: &mut Vec<Fd>) -> usize {
    // SAFETY: without a place to write to it only says how much there is.
    let need = unsafe { libc::proc_pidinfo(pid, PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if need <= 0 {
        return 0;
    }
    let each = std::mem::size_of::<Fd>();
    // Some more, for those that are opened meanwhile.
    let count = need as usize / each + 32;
    if fd_buf.len() < count {
        fd_buf.resize(count, Fd { fd: 0, kind: 0 });
    }
    let size = (count * each) as i32;
    // SAFETY: as above, and a `Fd` is as macOS writes it.
    let got = unsafe { libc::proc_pidinfo(pid, PIDLISTFDS, 0, fd_buf.as_mut_ptr().cast(), size) };
    (got.max(0) as usize / each).min(count)
}
fn holds(pid: i32, roots: &[&[u8]], fd_buf: &mut Vec<Fd>) -> bool {
    // Its own folder, and the one it takes for `/`.
    let mut raw = [0u8; 2 * (INFO + PATH)];
    let size = raw.len() as i32;
    // SAFETY: macOS writes at most as many bytes as it is told there are.
    let got =
        unsafe { libc::proc_pidinfo(pid, PIDVNODEPATHINFO, 0, raw.as_mut_ptr().cast(), size) };
    if got == size && roots.iter().any(|root| within(path_at(&raw, INFO), root)) {
        return true;
    }
    let got = list_fds(pid, fd_buf);
    let mut fd_raw = [0u8; FILE + INFO + PATH];
    let fd_size = fd_raw.len() as i32;
    fd_buf[..got]
        .iter()
        .filter(|f| f.kind == FDTYPE_VNODE)
        .any(|f| {
            // SAFETY: as above.
            let n = unsafe {
                libc::proc_pidfdinfo(
                    pid,
                    f.fd,
                    FDVNODEPATHINFO,
                    fd_raw.as_mut_ptr().cast(),
                    fd_size,
                )
            };
            n == fd_size && roots.iter().any(|root| within(path_at(&fd_raw, FILE + INFO), root))
        })
}
/// Whether a command mentions the folder or something in it.
fn mentions(command: &str, root: &str) -> bool {
    command.match_indices(root).any(|(at, _)| {
        let next = command[at + root.len()..].chars().next();
        next.is_none_or(|c| matches!(c, '/' | ' ' | '"' | '\'' | ':'))
    })
}
fn program_from_command(command: &str, root: &str) -> String {
    let program = command.split(" -").next().unwrap_or(command);
    let program = program.split(root).next().unwrap_or(program).trim();
    name(Path::new(if program.is_empty() {
        command
    } else {
        program
    }))
}
fn list_pids(me: i32) -> Result<Vec<i32>, String> {
    let mut pids = vec![0i32; 16384];
    let size = (pids.len() * 4) as i32;
    // SAFETY: macOS writes at most as many bytes as it is told there are.
    let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(got.max(0) as usize);
    if !pids.contains(&me) {
        return Err(tr("Found can’t see which apps are running."));
    }
    Ok(pids)
}
fn ps_commands() -> Result<Vec<u8>, String> {
    let mut ps = std::process::Command::new("/bin/ps");
    ps.args(["-axww", "-o", "pid=,command="])
        .env("LC_ALL", "en_US.UTF-8");
    look::run(&mut ps, Duration::from_secs(10))
}

/// The name of a program that uses a folder. An error if that can't be told.
pub fn program(root: &Path) -> Result<Option<String>, String> {
    let me = std::process::id() as i32;
    let pids = list_pids(me)?;
    let canon = root.canonicalize().ok().filter(|p| p != root);
    let mut roots_bytes = vec![root.as_os_str().as_bytes()];
    if let Some(canon) = &canon {
        roots_bytes.push(canon.as_os_str().as_bytes());
    }
    let mut fd_buf = Vec::new();
    let mut name_buf = [0u8; 256];
    for pid in pids {
        if pid <= 0 || pid == me {
            continue;
        }
        let pname = name_bytes(pid, &mut name_buf);
        if is_reader(pname) {
            continue;
        }
        if holds(pid, &roots_bytes, &mut fd_buf) {
            return Ok(Some(String::from_utf8_lossy(pname).into_owned()));
        }
    }
    // An editor may only have been told which folder to open.
    let Some(root_str) = root.to_str() else {
        return Err(tr("Found can’t see which apps are running."));
    };
    let canon_str = canon.as_deref().and_then(Path::to_str);
    let raw = ps_commands()?;
    let text = String::from_utf8_lossy(&raw);
    let line = text.lines().map(str::trim_start).find_map(|line| {
        let (pid, command) = line.split_once(' ')?;
        let other = pid.parse::<i32>().ok()? != me;
        if !other {
            return None;
        }
        let command = command.trim_start();
        if mentions(command, root_str) {
            Some((command, root_str))
        } else if let Some(canon_str) = canon_str
            && mentions(command, canon_str)
        {
            Some((command, canon_str))
        } else {
            None
        }
    });
    Ok(line.map(|(command, matched)| program_from_command(command, matched)))
}

/// Batched read-only snapshot across multiple roots: scans system PIDs/vnodes
/// once and runs `/bin/ps` at most once for roots without an open vnode.
/// Never use this for actual deletion — always call [`steadily`] live there.
pub fn snapshot(roots: &[&Path]) -> Result<HashMap<PathBuf, Option<String>>, String> {
    if roots.is_empty() {
        return Ok(HashMap::new());
    }
    let me = std::process::id() as i32;
    let pids = list_pids(me)?;
    let mut own_buf = [0u8; 256];
    let own = name_bytes(me, &mut own_buf).to_vec();
    let is_transient = |pname: &[u8]| pname.is_empty() || pname == b"git" || pname == own.as_slice();

    let canons: Vec<Option<PathBuf>> = roots
        .iter()
        .map(|r| r.canonicalize().ok().filter(|c| c.as_path() != *r))
        .collect();
    let matches_vnode = |path: &[u8], idx: usize| {
        within(path, roots[idx].as_os_str().as_bytes())
            || canons[idx]
                .as_ref()
                .is_some_and(|c| within(path, c.as_os_str().as_bytes()))
    };
    let mut found: Vec<Option<String>> = vec![None; roots.len()];
    let mut transient = vec![false; roots.len()];
    let mut remaining: Vec<usize> = (0..roots.len()).collect();

    let mut fd_buf = Vec::new();
    let mut name_buf = [0u8; 256];
    let mut vnode_buf = [0u8; 2 * (INFO + PATH)];
    let mut fd_raw = [0u8; FILE + INFO + PATH];
    let vnode_size = vnode_buf.len() as i32;
    let fd_size = fd_raw.len() as i32;

    for pid in pids {
        if pid <= 0 || pid == me {
            continue;
        }
        if remaining.is_empty() {
            break;
        }
        let pname = name_bytes(pid, &mut name_buf);
        if is_reader(pname) {
            continue;
        }
        let trans = is_transient(pname);
        // SAFETY: macOS writes at most as many bytes as it is told there are.
        let got = unsafe {
            libc::proc_pidinfo(
                pid,
                PIDVNODEPATHINFO,
                0,
                vnode_buf.as_mut_ptr().cast(),
                vnode_size,
            )
        };
        if got == vnode_size {
            let path = path_at(&vnode_buf, INFO);
            remaining.retain(|&idx| {
                if matches_vnode(path, idx) {
                    if trans {
                        transient[idx] = true;
                        true
                    } else {
                        found[idx] = Some(String::from_utf8_lossy(pname).into_owned());
                        false
                    }
                } else {
                    true
                }
            });
            if remaining.is_empty() {
                break;
            }
        }
        let fd_count = list_fds(pid, &mut fd_buf);
        for f in fd_buf[..fd_count].iter().filter(|f| f.kind == FDTYPE_VNODE) {
            // SAFETY: as above.
            let n = unsafe {
                libc::proc_pidfdinfo(
                    pid,
                    f.fd,
                    FDVNODEPATHINFO,
                    fd_raw.as_mut_ptr().cast(),
                    fd_size,
                )
            };
            if n == fd_size {
                let path = path_at(&fd_raw, FILE + INFO);
                remaining.retain(|&idx| {
                    if matches_vnode(path, idx) {
                        if trans {
                            transient[idx] = true;
                            true
                        } else {
                            found[idx] = Some(String::from_utf8_lossy(pname).into_owned());
                            false
                        }
                    } else {
                        true
                    }
                });
                if remaining.is_empty() {
                    break;
                }
            }
        }
    }

    if !remaining.is_empty() {
        let mut root_strs = Vec::with_capacity(remaining.len());
        for &idx in &remaining {
            let Some(s) = roots[idx].to_str() else {
                return Err(tr("Found can’t see which apps are running."));
            };
            let canon_s = canons[idx].as_deref().and_then(Path::to_str);
            root_strs.push((idx, s, canon_s));
        }
        let raw = ps_commands()?;
        let text = String::from_utf8_lossy(&raw);
        for line in text.lines().map(str::trim_start) {
            if root_strs.is_empty() {
                break;
            }
            let Some((pid_str, command)) = line.split_once(' ') else {
                continue;
            };
            if pid_str.parse::<i32>().ok().is_none_or(|p| p == me) {
                continue;
            }
            let command = command.trim_start();
            root_strs.retain(|&(idx, root_str, canon_str)| {
                let matched = if mentions(command, root_str) {
                    Some(root_str)
                } else {
                    canon_str.filter(|c| mentions(command, c))
                };
                if let Some(matched) = matched {
                    let prog = program_from_command(command, matched);
                    if is_transient(prog.as_bytes()) {
                        transient[idx] = true;
                        true
                    } else {
                        found[idx] = Some(prog);
                        false
                    }
                } else {
                    true
                }
            });
        }
        // Retry any root that only matched a transient process (`git` or Found).
        for (idx, _, _) in root_strs {
            if transient[idx] {
                found[idx] = steadily(roots[idx])?;
            }
        }
    }

    Ok(roots
        .iter()
        .zip(found)
        .map(|(root, app)| (root.to_path_buf(), app))
        .collect())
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
