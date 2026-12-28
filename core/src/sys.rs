//! The operating system calls the standard library does not cover. A port adds
//! its own module here with the same functions; nothing else is per-platform.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(not(target_os = "macos"))]
compile_error!("found-core needs a `sys` module for this platform; see src/sys/macos.rs");

#[cfg(test)]
pub fn test_dir(label: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("found-{label}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EntryKind {
    File,
    Dir,
    Symlink,
    Fifo,
    Char,
    Block,
    Socket,
    Other,
}

impl EntryKind {
    fn of(ft: std::fs::FileType) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileTypeExt;
            if ft.is_file() {
                Self::File
            } else if ft.is_dir() {
                Self::Dir
            } else if ft.is_symlink() {
                Self::Symlink
            } else if ft.is_fifo() {
                Self::Fifo
            } else if ft.is_char_device() {
                Self::Char
            } else if ft.is_block_device() {
                Self::Block
            } else if ft.is_socket() {
                Self::Socket
            } else {
                Self::Other
            }
        }
        #[cfg(not(unix))]
        {
            if ft.is_file() {
                Self::File
            } else if ft.is_dir() {
                Self::Dir
            } else if ft.is_symlink() {
                Self::Symlink
            } else {
                Self::Other
            }
        }
    }
}

/// What tells whether a path still leads to the same item. The number of a file
/// is not enough everywhere: on FAT and exFAT, which USB sticks have, an empty
/// file gets a new one with every rename.
#[derive(Clone, Copy, Debug)]
pub struct Identity {
    id: (u64, u64),
    kind: EntryKind,
    len: u64,
    modified: Option<std::time::SystemTime>,
    created: Option<std::time::SystemTime>,
}

impl Identity {
    pub(crate) fn from_parts(
        id: (u64, u64),
        kind: EntryKind,
        len: u64,
        modified: Option<std::time::SystemTime>,
        created: Option<std::time::SystemTime>,
    ) -> Self {
        Self { id, kind, len, modified, created }
    }

    pub fn of(meta: &std::fs::Metadata) -> Self {
        Identity {
            id: file_id(meta),
            kind: EntryKind::of(meta.file_type()),
            len: meta.len(),
            modified: meta.modified().ok(),
            created: meta.created().ok(),
        }
    }

    pub fn read(path: &std::path::Path) -> std::io::Result<Self> {
        path.symlink_metadata().map(|m| Self::of(&m))
    }

    pub fn file_id(&self) -> (u64, u64) {
        self.id
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Numbers made up by the file system (such as on FAT/exFAT) are negative ones.
    pub fn is_synthetic(&self) -> bool {
        self.id.1 >> 63 == 1
    }

    pub fn same_item(&self, now: &Self) -> bool {
        self.id == now.id
            || self.is_synthetic()
                && now.is_synthetic()
                && self.id.0 == now.id.0
                && self.unchanged(now)
                && self.kind == now.kind
                && self.created == now.created
    }

    /// Also true for a file that was saved again. Most apps put a new file in
    /// the place of the old one and give it the same date of creation, which
    /// loses up to a tenth of a microsecond on the way.
    pub fn same_document(&self, now: &Self) -> bool {
        let close = |a: std::time::SystemTime, b: std::time::SystemTime| {
            let apart = a.duration_since(b).unwrap_or_else(|e| e.duration());
            apart < std::time::Duration::from_micros(1)
        };
        self.same_item(now)
            || self.id.0 == now.id.0
                && self.kind == now.kind
                && self.created.zip(now.created).is_some_and(|(a, b)| close(a, b))
    }

    pub fn unchanged(&self, now: &Self) -> bool {
        self.len == now.len && self.modified == now.modified
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn read_dir_identities_matches_symlink_metadata() {
        let dir = test_dir("identities");
        std::fs::write(dir.join("visible.txt"), "hello world").unwrap();
        std::fs::write(dir.join("empty.txt"), "").unwrap();
        std::fs::write(dir.join(".hidden"), "secret").unwrap();
        std::fs::create_dir(dir.join("subdir")).unwrap();
        std::os::unix::fs::symlink(dir.join("visible.txt"), dir.join("link.txt")).unwrap();

        let mut seen: HashMap<Vec<u8>, Option<Identity>> = HashMap::new();
        read_dir_identities(&dir, |name, id| {
            seen.insert(name.to_vec(), id);
        })
        .unwrap();

        assert_eq!(seen.len(), 5);
        assert!(seen.get(b".hidden".as_slice()).unwrap().is_none());
        assert!(seen.get(b"subdir".as_slice()).unwrap().is_none());
        assert!(seen.get(b"link.txt".as_slice()).unwrap().is_none());

        for name in ["visible.txt", "empty.txt"] {
            let bulk = seen
                .get(std::ffi::OsStr::new(name).as_bytes())
                .unwrap()
                .expect("visible regular file should have identity");
            let exact = Identity::read(&dir.join(name)).unwrap();
            assert_eq!(bulk.file_id(), exact.file_id());
            assert_eq!(bulk.len(), exact.len());
            assert!(bulk.same_item(&exact));
            assert!(bulk.same_document(&exact));
            assert!(bulk.unchanged(&exact));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
