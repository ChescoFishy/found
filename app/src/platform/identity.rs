//! What stays the same about a folder when anyone renames or moves it. With it
//! shortcuts, visits and views find a folder again that another app moved.
use super::*;
use serde::{Deserialize, Serialize};
use std::os::{
    macos::fs::MetadataExt,
    unix::ffi::{OsStrExt, OsStringExt},
};

/// The number a folder has on its disk. It can be given out again later, but
/// not together with the same moment of birth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    number: u64,
    born: i64,
}
unsafe extern "C" {
    fn fsgetpath(buffer: *mut u8, size: usize, disk: *const libc::fsid_t, number: u64) -> isize;
}
/// Reads the disk, like everything here.
pub fn of(path: &Path) -> Option<Identity> {
    let m = path.metadata().ok().filter(|m| m.is_dir())?;
    Some(Identity {
        number: m.st_ino(),
        born: m
            .st_birthtime()
            .saturating_mul(1_000_000_000)
            .saturating_add(m.st_birthtime_nsec()),
    })
}
/// Where the folder that was at `old` is now. The file system knows from the
/// number, so nothing is searched and no folder opened. Nothing if it is on
/// another disk, in the Trash or gone.
pub fn place(known: Identity, old: &Path) -> Option<PathBuf> {
    let around = old.ancestors().skip(1).find(|p| p.exists())?;
    // Below a disk that is not there the number would mean another folder.
    if disk(old) != disk(around) {
        return None;
    }
    let text = std::ffi::CString::new(around.as_os_str().as_bytes()).ok()?;
    let mut volume = std::mem::MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::statfs(text.as_ptr(), volume.as_mut_ptr()) } != 0 {
        return None;
    }
    let volume = unsafe { volume.assume_init() };
    let mut path = vec![0u8; libc::PATH_MAX as usize];
    let length = unsafe { fsgetpath(path.as_mut_ptr(), path.len(), &volume.f_fsid, known.number) };
    if length <= 0 {
        return None;
    }
    path.truncate(path.iter().position(|b| *b == 0)?);
    let path = PathBuf::from(std::ffi::OsString::from_vec(path));
    let binned = |p: &Path| p.iter().any(|n| n == ".Trash" || n == ".Trashes");
    if binned(&path) || of(&path) != Some(known) {
        return None;
    }
    // The answer is the real path. If the old one went through a link such as
    // /tmp, so should this.
    let real = around.canonicalize().ok()?;
    let path = match path.strip_prefix(&real) {
        Ok(rest) => around.join(rest),
        Err(_) => path,
    };
    (path != old).then_some(path)
}
/// `/Volumes/Disk` for anything on a disk mounted there, `/` for the rest.
fn disk(path: &Path) -> &Path {
    path.ancestors()
        .find(|p| p.parent() == Some(Path::new("/Volumes")))
        .unwrap_or(Path::new("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn a_folder_is_found_where_it_went() {
        let root = std::env::temp_dir().join(format!("found-identity-{}", std::process::id()));
        let (old, new) = (root.join("a/old"), root.join("b/new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(root.join("b")).unwrap();
        let known = of(&old).unwrap();
        assert_eq!(place(known, &old), None);
        std::fs::rename(&old, &new).unwrap();
        // Another folder in its place is not it.
        std::fs::create_dir(&old).unwrap();
        assert_ne!(of(&old), Some(known));
        std::fs::remove_dir(&old).unwrap();
        let found = place(known, &old).unwrap();
        assert_eq!(found.canonicalize().unwrap(), new.canonicalize().unwrap());
        std::fs::remove_dir(&new).unwrap();
        assert_eq!(place(known, &old), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[::core::prelude::v1::test]
    fn an_unplugged_disk_is_not_the_one_below_it() {
        assert_eq!(disk(Path::new("/Volumes/A/b/c")), Path::new("/Volumes/A"));
        assert_eq!(disk(Path::new("/Volumes")), Path::new("/"));
        assert_eq!(disk(Path::new("/Users/me")), Path::new("/"));
    }
}
