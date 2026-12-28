//! Everything about file names: ordering, matching and avoiding collisions.

use std::path::{Path, PathBuf};

/// Directories the user thinks of as one file. Searching and browsing do not
/// descend into them (folder size measurements still total their contents).
const PACKAGE_EXTENSIONS: &[&str] = &[
    "app", "appex", "bundle", "framework", "kext", "plugin", "photoslibrary", "musiclibrary",
    "tvlibrary", "fcpbundle", "imovielibrary", "logicx", "band", "xcodeproj", "xcworkspace",
    "xcarchive", "playground", "rtfd", "pages", "numbers", "key", "sparsebundle", "pkg", "mpkg",
    "prefpane", "qlgenerator", "saver", "component", "vst", "vst3", "workflow", "lproj",
];

pub fn is_package_name(name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (3..=13).contains(&ext.len()) => {
            PACKAGE_EXTENSIONS.iter().any(|p| ext.eq_ignore_ascii_case(p))
        }
        _ => false,
    }
}

/// Lowercase and strip accents, so "Árbol" matches and sorts next to "arbol".
/// Handles both composed (NFC) and decomposed (NFD) names.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    fold_into(text, &mut out);
    out
}

/// Same as [`fold`], writing into a caller-reused buffer to avoid allocations.
#[inline]
pub fn fold_into(text: &str, out: &mut String) {
    out.clear();
    if text.is_ascii() {
        out.push_str(text);
        out.make_ascii_lowercase();
        return;
    }
    out.reserve(text.len());
    for c in text.chars() {
        fold_char(c, out);
    }
}

/// Fold a single Unicode scalar into `out` (ASCII lowercase, accents stripped).
#[inline]
pub fn fold_char(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    if ('\u{300}'..='\u{36f}').contains(&c) {
        return;
    }
    for lower in c.to_lowercase() {
        match lower {
            'à'..='å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'æ' => out.push_str("ae"),
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => out.push('c'),
            'ď' | 'đ' => out.push('d'),
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => out.push('g'),
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => out.push('i'),
            'ĺ' | 'ļ' | 'ľ' | 'ł' => out.push('l'),
            'ñ' | 'ń' | 'ņ' | 'ň' => out.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => out.push('o'),
            'œ' => out.push_str("oe"),
            'ŕ' | 'ŗ' | 'ř' => out.push('r'),
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => out.push('s'),
            'ß' => out.push_str("ss"),
            'ţ' | 'ť' | 'ț' => out.push('t'),
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            '\u{300}'..='\u{36f}' => {}
            other => out.push(other),
        }
    }
}

/// Compact sort key that keeps typical filenames (up to 30 bytes) inline with
/// zero heap allocation, falling back to a boxed slice for longer names.
/// Fits in 32 bytes (same size as the previous 23-byte inline variant due to alignment).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SortKey {
    Inline { len: u8, buf: [u8; 30] },
    Heap(Box<[u8]>),
}

impl SortKey {
    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        match self {
            SortKey::Inline { len, buf } => &buf[..*len as usize],
            SortKey::Heap(slice) => slice,
        }
    }

    fn from_bytes_encoded(bytes: &[u8], ascii_lowercase: bool) -> SortKey {
        let mut stack = [0u8; 30];
        let mut len = 0usize;
        let mut i = 0usize;

        // Fast single-pass inline path: covers >95% of filenames with zero heap
        // allocation and no per-byte Option<Vec<u8>> branching.
        while i < bytes.len() {
            let b = bytes[i];
            if !b.is_ascii_digit() {
                if len == stack.len() {
                    return Self::finish_heap(&stack, len, bytes, i, ascii_lowercase);
                }
                stack[len] = if ascii_lowercase { b.to_ascii_lowercase() } else { b };
                len += 1;
                i += 1;
                continue;
            }
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let run = &bytes[start..i];
            let zeros = run.iter().take_while(|b| **b == b'0').count();
            let digits = &run[zeros..];
            let needed = 3 + digits.len();
            if len + needed > stack.len() {
                return Self::finish_heap(&stack, len, bytes, start, ascii_lowercase);
            }
            // '0' keeps numbers where digits normally sort; the length then orders
            // them by magnitude before the digits are compared.
            stack[len] = b'0';
            let len_bytes = (digits.len().min(u16::MAX as usize) as u16).to_be_bytes();
            stack[len + 1] = len_bytes[0];
            stack[len + 2] = len_bytes[1];
            stack[len + 3..len + needed].copy_from_slice(digits);
            len += needed;
        }

        SortKey::Inline { len: len as u8, buf: stack }
    }

    #[cold]
    fn finish_heap(
        prefix: &[u8; 30],
        prefix_len: usize,
        bytes: &[u8],
        mut i: usize,
        ascii_lowercase: bool,
    ) -> SortKey {
        let mut v = Vec::with_capacity(prefix_len + (bytes.len() - i) + 6);
        v.extend_from_slice(&prefix[..prefix_len]);
        while i < bytes.len() {
            let b = bytes[i];
            if !b.is_ascii_digit() {
                v.push(if ascii_lowercase { b.to_ascii_lowercase() } else { b });
                i += 1;
                continue;
            }
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let run = &bytes[start..i];
            let zeros = run.iter().take_while(|b| **b == b'0').count();
            let digits = &run[zeros..];
            v.push(b'0');
            v.extend_from_slice(&(digits.len().min(u16::MAX as usize) as u16).to_be_bytes());
            v.extend_from_slice(digits);
        }
        SortKey::Heap(v.into_boxed_slice())
    }
}

impl Ord for SortKey {
    #[inline]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_slice().cmp(other.as_slice())
    }
}

impl PartialOrd for SortKey {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// A key whose plain byte order is the order people expect: case and accents
/// ignored, and numbers by value, so "file 2" comes before "file 10".
pub fn sort_key(name: &str) -> SortKey {
    if name.is_ascii() {
        return SortKey::from_bytes_encoded(name.as_bytes(), true);
    }
    let folded = fold(name);
    SortKey::from_bytes_encoded(folded.as_bytes(), false)
}

/// Split "photo.jpg" into ("photo", ".jpg"). Dotfiles have no extension, and
/// "backup.tar.gz" keeps both parts together.
pub fn split_extension(name: &str) -> (&str, &str) {
    let Some(dot) = name.rfind('.').filter(|d| *d > 0) else {
        return (name, "");
    };
    let (stem, _) = name.split_at(dot);
    let cut = match stem.rfind('.') {
        Some(d) if d > 0 && stem[d..].eq_ignore_ascii_case(".tar") => d,
        _ => dot,
    };
    name.split_at(cut)
}

/// The first free path like `wanted`. With a `suffix` ("copy") the names go
/// "a copy", "a copy 2"…; without one they go "a 2", "a 3"….
pub fn unique_path(wanted: &Path, is_dir: bool, suffix: Option<&str>) -> PathBuf {
    let name = wanted.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (stem, ext) = if is_dir && !is_package_name(&name) {
        (name.as_str(), "")
    } else {
        split_extension(&name)
    };

    let (base, mut n) = match suffix {
        Some(suffix) => (format!("{} {suffix}", strip_copy_suffix(stem, suffix)), 1),
        None => (stem.to_owned(), 2),
    };
    loop {
        let candidate = if n == 1 {
            format!("{base}{ext}")
        } else {
            format!("{base} {n}{ext}")
        };
        let path = wanted.with_file_name(candidate);
        if path.symlink_metadata().is_err() {
            return path;
        }
        n += 1;
    }
}

/// "a copy 3" → "a", so duplicating a duplicate does not give "a copy 3 copy".
fn strip_copy_suffix<'a>(stem: &'a str, suffix: &str) -> &'a str {
    let without_number = match stem.rsplit_once(' ') {
        Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => stem,
    };
    for candidate in [without_number, stem] {
        if let Some(head) = candidate.strip_suffix(suffix).and_then(|h| h.strip_suffix(' ')) {
            if !head.is_empty() {
                return head;
            }
        }
    }
    stem
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut names: Vec<&str>) -> Vec<&str> {
        names.sort_by_key(|n| sort_key(n));
        names
    }

    #[test]
    fn numbers_sort_by_value() {
        assert_eq!(
            sorted(vec!["file 10", "file 2", "file 1", "file"]),
            ["file", "file 1", "file 2", "file 10"]
        );
        assert_eq!(sorted(vec!["v1.10", "v1.9", "v1.09a"]), ["v1.9", "v1.09a", "v1.10"]);
    }

    #[test]
    fn case_and_accents_are_ignored() {
        assert_eq!(sorted(vec!["Zeta", "árbol", "Beta", "arco"]), ["árbol", "arco", "Beta", "Zeta"]);
        assert_eq!(fold("A\u{301}rbol ÑANDÚ"), "arbol nandu");
    }

    #[test]
    fn sort_key_stays_32_bytes_and_inlines_up_to_30() {
        assert_eq!(size_of::<SortKey>(), 32);
        assert!(matches!(sort_key("Informe Año 00000.pdf"), SortKey::Inline { .. }));
        assert!(matches!(sort_key("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), SortKey::Inline { len: 30, .. }));
        assert!(matches!(sort_key("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), SortKey::Heap(_)));
    }

    #[test]
    fn unique_names() {
        let dir = crate::sys::test_dir("unique");
        let at = |n: &str| dir.join(n);
        std::fs::write(at("a.txt"), "").unwrap();
        assert_eq!(unique_path(&at("a.txt"), false, Some("copy")), at("a copy.txt"));
        assert_eq!(unique_path(&at("a.txt"), false, None), at("a 2.txt"));
        std::fs::write(at("a copy.txt"), "").unwrap();
        assert_eq!(unique_path(&at("a copy.txt"), false, Some("copy")), at("a copy 2.txt"));
        std::fs::write(at("a copy 2.txt"), "").unwrap();
        assert_eq!(unique_path(&at("a copy 2.txt"), false, Some("copy")), at("a copy 3.txt"));
        assert_eq!(unique_path(&at("b.tar.gz"), false, None), at("b 2.tar.gz"));
        assert_eq!(unique_path(&at(".env"), false, None), at(".env 2"));
        assert_eq!(unique_path(&at("v1.2"), true, None), at("v1.2 2"));
        assert_eq!(unique_path(&at("X.app"), true, None), at("X 2.app"));
        assert_eq!(unique_path(&at("Report 2024.pdf"), false, None), at("Report 2024 2.pdf"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
