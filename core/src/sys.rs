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

/// What tells whether a path still leads to the same item. The number of a file
/// is not enough everywhere: on FAT and exFAT, which USB sticks have, an empty
/// file gets a new one with every rename.
#[derive(Clone, Copy, Debug)]
pub struct Identity {
    id: (u64, u64),
    kind: std::fs::FileType,
    len: u64,
    modified: Option<std::time::SystemTime>,
    created: Option<std::time::SystemTime>,
}

impl Identity {
    pub fn of(meta: &std::fs::Metadata) -> Self {
        Identity {
            id: file_id(meta),
            kind: meta.file_type(),
            len: meta.len(),
            modified: meta.modified().ok(),
            created: meta.created().ok(),
        }
    }

    pub fn read(path: &std::path::Path) -> std::io::Result<Self> {
        path.symlink_metadata().map(|m| Self::of(&m))
    }

    pub fn same_item(&self, now: &Self) -> bool {
        // Numbers made up by the file system are negative ones.
        let made_up = |i: &Self| i.id.1 >> 63 == 1;
        self.id == now.id
            || made_up(self)
                && made_up(now)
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
