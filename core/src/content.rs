//! Whether some words are inside a file. Capitals make no difference. Files
//! are read in pieces, never fetched from iCloud, and not marked as opened.

use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Larger ones are data, and would keep everything else waiting.
pub const LARGEST: u64 = 64 << 20;
const PIECE: usize = 128 << 10;
/// Opening a pipe would wait for its other end.
const O_NONBLOCK: i32 = 0x0004;
/// The entry can turn into a link after we read the folder.
const O_NOFOLLOW: i32 = 0x0100;

/// What to look for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Needle {
    /// In lowercase, as far as that is one byte for one byte.
    bytes: Vec<u8>,
}

impl Needle {
    pub fn new(text: &str) -> Option<Needle> {
        let bytes = text.to_ascii_lowercase().into_bytes();
        (!bytes.is_empty()).then_some(Needle { bytes })
    }

    /// How many bytes it takes.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Where it is first, as a place in bytes.
    pub fn find(&self, hay: &[u8]) -> Option<usize> {
        let (first, rest) = self.bytes.split_first()?;
        let last = hay.len().checked_sub(self.bytes.len())?;
        let upper = first.to_ascii_uppercase();
        let mut at = 0;
        while at <= last {
            at += hay[at..=last].iter().position(|b| b == first || *b == upper)?;
            if hay[at + 1..at + self.bytes.len()].eq_ignore_ascii_case(rest) {
                return Some(at);
            }
            at += 1;
        }
        None
    }

    /// Whether a file has it. `space` is only there to be used again, and
    /// `stopped` is asked now and then in a large file.
    pub fn is_in(&self, path: &Path, space: &mut Vec<u8>, stopped: impl Fn() -> bool) -> bool {
        let file = OpenOptions::new().read(true).custom_flags(O_NONBLOCK | O_NOFOLLOW).open(path);
        let Ok(file) = file else { return false };
        if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= LARGEST) {
            return false;
        }
        // A log may still be growing as we read.
        self.is_read(&mut file.take(LARGEST), space, stopped)
    }

    /// The same for what comes from anywhere else.
    pub fn is_read(&self, file: &mut impl Read, space: &mut Vec<u8>, stopped: impl Fn() -> bool) -> bool {
        // The end of one piece stays before the next, as it may begin there.
        let kept = self.bytes.len() - 1;
        space.resize(PIECE + kept, 0);
        let mut filled = 0;
        let mut first = true;
        loop {
            let n = match file.read(&mut space[filled..]) {
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return false,
            };
            // Programs, pictures and archives have these near the beginning.
            if n == 0 || first && space[..n.min(8 << 10)].contains(&0) {
                return false;
            }
            first = false;
            filled += n;
            if self.find(&space[..filled]).is_some() {
                return true;
            }
            if stopped() {
                return false;
            }
            let keep = filled.min(kept);
            space.copy_within(filled - keep..filled, 0);
            filled = keep;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn has(path: &Path, text: &str) -> bool {
        Needle::new(text).unwrap().is_in(path, &mut vec![], || false)
    }

    #[test]
    fn words_are_found_whatever_their_capitals() {
        let find = |hay: &str, text: &str| Needle::new(text).unwrap().find(hay.as_bytes());
        assert_eq!(find("fn Main()", "main"), Some(3));
        assert_eq!(find("aaab", "AAB"), Some(1));
        assert_eq!(find("mai", "main"), None);
        assert_eq!(find("", "a"), None);
        assert_eq!(find("el código", "código"), Some(3));
        assert_eq!(find("a.b", "a+b"), None);
        assert!(Needle::new("").is_none());
    }

    #[test]
    fn a_replacement_between_listing_and_opening_still_has_to_qualify() {
        let dir = crate::sys::test_dir("replaced");
        let path = dir.join("file");
        let link = dir.join("link");
        fs::write(&path, "needle").unwrap();
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(!has(&link, "needle"));
        OpenOptions::new().write(true).open(&path).unwrap().set_len(LARGEST + 1).unwrap();
        assert!(!has(&path, "needle"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_is_read_to_its_end_and_across_pieces() {
        let dir = crate::sys::test_dir("content");
        let path = dir.join("log");
        // Right where one piece ends and the next begins, at every shift.
        for shift in 0..8 {
            let mut text = vec![b'.'; PIECE - shift];
            text.extend(b"needle");
            text.extend(vec![b'.'; 3 * PIECE]);
            fs::write(&path, &text).unwrap();
            assert!(has(&path, "Needle"), "{shift}");
            assert!(!has(&path, "needles"), "{shift}");
        }
        fs::write(&path, [vec![b'\n'; 4 * PIECE], b"end".to_vec()].concat()).unwrap();
        assert!(has(&path, "end") && has(&path, "\nend"));
        fs::write(&path, b"\x7fELF\0\0needle").unwrap();
        assert!(!has(&path, "needle"), "a program");
        fs::write(&path, "").unwrap();
        assert!(!has(&path, "a"));
        assert!(!has(&dir, "a") && !has(&dir.join("gone"), "a"));
        fs::remove_dir_all(dir).unwrap();
    }
}
