//! Finding files below a folder with word search and structured filters
//! (`kind:`, `ext:`, `size:`, `date:`, `folder:`, `text:`, plus Spanish equivalents
//! and the short forms `*.rs`, `>10mb`, `today` and `week`), using bulk directory
//! reads and parallel workers.

use std::collections::{HashMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::content::{self, Needle};
use crate::job::Notifier;
use crate::listing::{join_bytes, Entry, Hidden};
use crate::{access, name, sys};

/// Nobody reads past this many; it bounds memory for one-letter searches.
const MAX_RESULTS: usize = 10_000;
const NOTIFY_INTERVAL: Duration = Duration::from_millis(80);
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileKind {
    Image,
    Video,
    Audio,
    Document,
    Folder,
    Archive,
    Code,
}

impl FileKind {
    fn parse(folded: &str) -> Option<FileKind> {
        match folded {
            "image" | "images" | "img" | "imagen" | "imagenes" | "foto" | "fotos" => {
                Some(FileKind::Image)
            }
            "video" | "videos" => Some(FileKind::Video),
            "audio" | "musica" | "sonido" => Some(FileKind::Audio),
            "document" | "documents" | "doc" | "documento" | "documentos" => {
                Some(FileKind::Document)
            }
            "folder" | "folders" | "dir" | "carpeta" | "carpetas" | "directorio"
            | "directorios" => Some(FileKind::Folder),
            "archive" | "archives" | "archivo" | "archivos" | "comprimido" | "comprimidos" => {
                Some(FileKind::Archive)
            }
            "code" | "codigo" => Some(FileKind::Code),
            _ => None,
        }
    }

    pub fn matches(self, is_dir: bool, name_str: &str, ext: &str) -> bool {
        if self == FileKind::Folder {
            return is_dir && !name::is_package_name(name_str);
        }
        if is_dir && !name::is_package_name(name_str) {
            return false;
        }
        const IMAGE: &[&str] = &[
            "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "tiff", "tif", "bmp", "svg",
            "ico", "psd", "raw", "cr2", "nef", "arw", "dng", "avif", "jxl",
        ];
        const VIDEO: &[&str] = &[
            "mp4", "mov", "m4v", "mkv", "avi", "webm", "wmv", "flv", "mpg", "mpeg", "ts", "m2ts",
            "3gp",
        ];
        const AUDIO: &[&str] = &[
            "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "aiff", "aif", "wma", "alac",
            "mid", "midi",
        ];
        const DOCUMENT: &[&str] = &[
            "pdf", "doc", "docx", "rtf", "rtfd", "txt", "md", "markdown", "pages", "numbers",
            "key", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "csv", "epub", "tex",
        ];
        const ARCHIVE: &[&str] = &[
            "zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "dmg", "iso", "pkg", "zst",
            "lz4",
        ];
        const CODE: &[&str] = &[
            "rs", "swift", "c", "h", "cpp", "cc", "cxx", "hpp", "m", "mm", "py", "js", "jsx",
            "ts", "tsx", "go", "java", "kt", "rb", "php", "sh", "zsh", "bash", "fish", "html",
            "htm", "css", "scss", "sass", "json", "yaml", "yml", "toml", "xml", "sql", "lua",
            "zig", "ex", "exs", "hs", "ml", "r", "scala", "cs", "dart", "vue", "svelte",
        ];
        let table = match self {
            FileKind::Image => IMAGE,
            FileKind::Video => VIDEO,
            FileKind::Audio => AUDIO,
            FileKind::Document => DOCUMENT,
            FileKind::Archive => ARCHIVE,
            FileKind::Code => CODE,
            FileKind::Folder => return false,
        };
        table.iter().any(|candidate| ext.eq_ignore_ascii_case(candidate))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SizeOp {
    Gt,
    Ge,
    Lt,
    Le,
    Eq,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SizeFilter {
    pub op: SizeOp,
    pub bytes: u64,
}

impl SizeFilter {
    fn parse(raw: &str) -> Option<SizeFilter> {
        let s = raw.trim();
        if s.is_empty() {
            return None;
        }
        let (op, rest) = if let Some(r) = s.strip_prefix(">=") {
            (SizeOp::Ge, r)
        } else if let Some(r) = s.strip_prefix("<=") {
            (SizeOp::Le, r)
        } else if let Some(r) = s.strip_prefix('>') {
            (SizeOp::Gt, r)
        } else if let Some(r) = s.strip_prefix('<') {
            (SizeOp::Lt, r)
        } else if let Some(r) = s.strip_prefix('=') {
            (SizeOp::Eq, r)
        } else {
            (SizeOp::Ge, s)
        };
        let rest = rest.trim();
        let unit_start = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
            .unwrap_or(rest.len());
        let num_part = rest[..unit_start].replace(',', ".");
        if num_part.is_empty() {
            return None;
        }
        let value: f64 = num_part.parse().ok()?;
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        let unit = rest[unit_start..].trim().to_ascii_lowercase();
        let mult: f64 = match unit.as_str() {
            "" | "b" | "bytes" => 1.0,
            "k" | "kb" => 1_000.0,
            "kib" => 1_024.0,
            "m" | "mb" => 1_000_000.0,
            "mib" => 1_048_576.0,
            "g" | "gb" => 1_000_000_000.0,
            "gib" => 1_073_741_824.0,
            "t" | "tb" => 1_000_000_000_000.0,
            "tib" => 1_099_511_627_776.0,
            _ => return None,
        };
        let scaled = (value * mult).round();
        if !scaled.is_finite() || scaled < 0.0 || scaled > u64::MAX as f64 {
            return None;
        }
        Some(SizeFilter { op, bytes: scaled as u64 })
    }

    fn matches(self, bytes: u64) -> bool {
        match self.op {
            SizeOp::Gt => bytes > self.bytes,
            SizeOp::Ge => bytes >= self.bytes,
            SizeOp::Lt => bytes < self.bytes,
            SizeOp::Le => bytes <= self.bytes,
            SizeOp::Eq => bytes == self.bytes,
        }
    }
}

/// One filter as it was typed, before it is known what time it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    /// Any of these kinds.
    Kinds(Vec<FileKind>),
    Exts(Vec<String>),
    Size(SizeFilter),
    /// Changed, or opened, at most this many milliseconds ago.
    Modified(i64),
    Opened(i64),
    /// Opened in Found at least this often.
    Opens(u32),
    /// Below a folder with this in its name, already folded.
    Within(String),
    /// With this inside the file. Nothing yet while it is being typed.
    Text(String),
    /// Changed since the last commit. Only who searches knows which those are.
    Changed,
}
/// Says about a path whether it is one of those looked for. `None` means that
/// nothing inside of it is one either, so there is no need to go there.
pub type Among = Arc<dyn Fn(&Path) -> Option<bool> + Send + Sync>;

/// A word or a filter and where it is in what was typed, so that it can be
/// shown, and taken out again, on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub range: Range<usize>,
    pub filter: Option<Filter>,
    /// What to look for in names, folded; empty for most filters. "today" is
    /// both: a date, and what a file could be called.
    pub word: String,
}

/// Split a query. Quotes keep words together and always mean plain text; what
/// is not clearly a filter is plain text too.
pub fn parts(raw: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut at = 0;
    while let Some(skip) = raw[at..].find(|c: char| !c.is_whitespace()) {
        let start = at + skip;
        let (inner, end, quoted) = match raw[start..].strip_prefix('"') {
            // One that is not closed yet goes on to the end.
            Some(rest) => match rest.find('"') {
                Some(n) => (&rest[..n], start + n + 2, true),
                None => (rest, raw.len(), true),
            },
            None => {
                let n = raw[start..].find(char::is_whitespace).unwrap_or(raw.len() - start);
                // text:"two words"
                if let Some((text, end)) = quoted_text(raw, start, start + n) {
                    at = end;
                    let filter = Some(Filter::Text(text.to_owned()));
                    parts.push(Part { range: start..end, filter, word: String::new() });
                    continue;
                }
                (&raw[start..start + n], start + n, false)
            }
        };
        at = end;
        let filter = if quoted { None } else { Filter::parse(inner) };
        let is_name = filter.is_none() || !inner.contains([':', '<', '>', '*']);
        let word = if is_name { name::fold(inner) } else { String::new() };
        if filter.is_some() || !word.trim().is_empty() {
            parts.push(Part { range: start..end, filter, word });
        }
    }
    parts
}

fn asks_for_text(key: &str) -> bool {
    matches!(name::fold(key).as_str(), "text" | "texto" | "contains" | "contiene")
}

/// The words of a `text:` that has them in quotes, and where it ends.
fn quoted_text(raw: &str, start: usize, end: usize) -> Option<(&str, usize)> {
    let (key, val) = raw[start..end].split_once(':')?;
    if !val.starts_with('"') || !asks_for_text(key) {
        return None;
    }
    let from = start + key.len() + 2;
    Some(match raw[from..].find('"') {
        Some(n) => (&raw[from..from + n], from + n + 1),
        None => (&raw[from..], raw.len()),
    })
}

impl Filter {
    fn parse(token: &str) -> Option<Filter> {
        if let Some((key, val)) = token.split_once(':') {
            return Self::keyed(&name::fold(key), val.trim());
        }
        // As in a shell. No file has such a name.
        if let Some(ext) = token.strip_prefix("*.") {
            return extensions(ext).map(Filter::Exts);
        }
        // Without a unit it could be anything.
        if token.starts_with(['<', '>']) {
            let unit = token.ends_with(|c: char| c.is_ascii_alphabetic());
            return SizeFilter::parse(token).filter(|_| unit).map(Filter::Size);
        }
        match name::fold(token).as_str() {
            word @ ("today" | "hoy" | "week" | "semana") => span(word).map(Filter::Modified),
            _ => None,
        }
    }

    fn keyed(key: &str, val: &str) -> Option<Filter> {
        if asks_for_text(key) {
            return Some(Filter::Text(val.to_owned()));
        }
        if val.is_empty() {
            // All by itself it asks for folders and nothing else.
            return matches!(key, "folder" | "carpeta")
                .then(|| Filter::Kinds(vec![FileKind::Folder]));
        }
        match key {
            "git" => matches!(
                name::fold(val).as_str(),
                "changed" | "changes" | "cambios" | "cambiado" | "cambiados"
            )
            .then_some(Filter::Changed),
            "kind" | "tipo" | "clase" => {
                let kinds = val.split(',').map(|part| FileKind::parse(&name::fold(part.trim())));
                kinds.collect::<Option<_>>().map(Filter::Kinds)
            }
            "ext" | "extension" => extensions(val).map(Filter::Exts),
            "size" | "tamano" => SizeFilter::parse(val).map(Filter::Size),
            "date" | "fecha" => span(&name::fold(val)).map(Filter::Modified),
            "folder" | "carpeta" | "in" | "en" => Some(Filter::Within(name::fold(val))),
            "opened" | "accessed" | "abierto" | "accedido" => match name::fold(val).as_str() {
                "most" | "mas" => Some(Filter::Opens(1)),
                other => span(other).map(Filter::Opened),
            },
            "opens" | "aperturas" | "visitas" => parse_min_count(val).map(Filter::Opens),
            _ => None,
        }
    }
}

fn extensions(list: &str) -> Option<Vec<String>> {
    let one = |part: &str| {
        let ext = part.trim().trim_start_matches('.').to_ascii_lowercase();
        (!ext.is_empty() && !ext.contains('*')).then_some(ext)
    };
    list.split(',').map(one).collect()
}

/// Parsed search query combining plain words with optional filters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub words: Vec<String>,
    pub kinds: Vec<FileKind>,
    pub exts: Vec<String>,
    pub sizes: Vec<SizeFilter>,
    pub min_modified_ms: Option<i64>,
    pub min_accessed_ms: Option<i64>,
    pub min_opens: Option<u32>,
    /// Changed since then, or called like this.
    pub dated: Vec<(String, i64)>,
    pub within: Vec<String>,
    pub texts: Vec<Needle>,
    pub changed: bool,
}

impl Query {
    pub fn parse(raw: &str, now_ms: i64) -> Query {
        let mut q = Query::default();
        for Part { filter, word, .. } in parts(raw) {
            match filter {
                None => q.words.push(word),
                Some(filter) => q.add(filter, word, now_ms),
            }
        }
        q
    }

    fn add(&mut self, filter: Filter, word: String, now_ms: i64) {
        fn raise<T: Ord>(least: &mut Option<T>, to: T) {
            if least.as_ref().map_or(true, |old| *old < to) {
                *least = Some(to);
            }
        }
        match filter {
            Filter::Kinds(kinds) => self.kinds.extend(kinds),
            Filter::Exts(exts) => self.exts.extend(exts),
            Filter::Size(size) => self.sizes.push(size),
            Filter::Modified(span) if !word.is_empty() => {
                self.dated.push((word, now_ms.saturating_sub(span)))
            }
            Filter::Modified(span) => raise(&mut self.min_modified_ms, now_ms.saturating_sub(span)),
            Filter::Opened(span) => raise(&mut self.min_accessed_ms, now_ms.saturating_sub(span)),
            Filter::Opens(least) => raise(&mut self.min_opens, least),
            Filter::Within(folder) => self.within.push(folder),
            Filter::Text(text) => self.texts.extend(Needle::new(&text)),
            Filter::Changed => self.changed = true,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
            && self.kinds.is_empty()
            && self.exts.is_empty()
            && self.sizes.is_empty()
            && self.min_modified_ms.is_none()
            && self.min_accessed_ms.is_none()
            && self.min_opens.is_none()
            && self.dated.is_empty()
            && self.within.is_empty()
            && self.texts.is_empty()
            && !self.changed
    }

    /// Whether what is directly in this folder can match at all.
    fn allows_folder(&self, root: &Path, folder: &Path) -> bool {
        if self.within.is_empty() {
            return true;
        }
        let below = folder.strip_prefix(root).unwrap_or(folder);
        let steps: Vec<_> =
            below.components().map(|c| name::fold(&c.as_os_str().to_string_lossy())).collect();
        self.within.iter().all(|w| steps.iter().any(|step| step.contains(w.as_str())))
    }

    /// The same question as the search asks, about an item that is already in
    /// a list. What has to be inside files is for whoever can read them.
    pub fn matches(&self, root: &Path, e: &Entry) -> bool {
        let folder = e.path.parent().unwrap_or(root);
        let item = sys::BulkItem {
            name: e.name.as_bytes(),
            is_dir: e.is_dir,
            is_symlink: e.is_symlink,
            is_hidden: e.is_hidden,
            size: e.size.unwrap_or(0),
            modified: e.modified,
            created: e.created,
            changed: e.changed,
            accessed: e.accessed,
            dev: 0,
            ino: 0,
            link_count: 1,
            is_mountpoint: false,
        };
        let stats = (self.min_accessed_ms.is_some() || self.min_opens.is_some())
            .then(|| access::dir_snapshot(folder))
            .flatten();
        self.allows_folder(root, folder)
            && self.matches_item(&item, &e.name, &crate::listing::dir_prefix(folder), &mut String::new(), stats.as_ref())
    }

    fn matches_item(
        &self,
        item: &sys::BulkItem<'_>,
        name_str: &str,
        prefix: &[u8],
        folded: &mut String,
        dir_access: Option<&HashMap<OsString, access::Stats>>,
    ) -> bool {
        if let Some(min_mod) = self.min_modified_ms {
            if item.modified < min_mod {
                return false;
            }
        }
        let need_type = !self.sizes.is_empty() || !self.exts.is_empty() || !self.kinds.is_empty();
        let is_dir = if need_type && item.is_symlink {
            join_bytes(prefix, item.name).is_dir()
        } else {
            item.is_dir
        };
        if !self.sizes.is_empty() {
            // Folders do not carry a file byte length during search.
            if is_dir {
                return false;
            }
            if !self.sizes.iter().all(|f| f.matches(item.size)) {
                return false;
            }
        }
        if !self.exts.is_empty() || !self.kinds.is_empty() {
            let ext = match name_str.rfind('.') {
                Some(dot) if dot > 0 => &name_str[dot + 1..],
                _ => "",
            };
            if !self.exts.is_empty()
                && ((is_dir && !name::is_package_name(name_str))
                    || !self.exts.iter().any(|e| ext.eq_ignore_ascii_case(e)))
            {
                return false;
            }
            if !self.kinds.is_empty()
                && !self.kinds.iter().any(|k| k.matches(is_dir, name_str, ext))
            {
                return false;
            }
        }
        if self.min_accessed_ms.is_some() || self.min_opens.is_some() {
            let stats = dir_access
                .and_then(|m| m.get(OsStr::from_bytes(item.name)))
                .copied()
                .unwrap_or_default();
            if let Some(min_acc) = self.min_accessed_ms {
                if item.accessed.max(stats.last_ms) < min_acc {
                    return false;
                }
            }
            if let Some(min_opens) = self.min_opens {
                if stats.count < min_opens {
                    return false;
                }
            }
        }
        let need_dated_fold = self.dated.iter().any(|(_, since)| item.modified < *since);
        if !self.words.is_empty() || need_dated_fold {
            name::fold_into(name_str, folded);
            if !self.words.iter().all(|w| folded.contains(w.as_str())) {
                return false;
            }
            if !self
                .dated
                .iter()
                .all(|(word, since)| item.modified >= *since || folded.contains(word.as_str()))
            {
                return false;
            }
        }
        true
    }
}

/// How long ago the oldest can be, from a folded word.
fn span(word: &str) -> Option<i64> {
    let days = match word {
        "today" | "hoy" => 1,
        "week" | "semana" => 7,
        "month" | "mes" => 30,
        "year" | "ano" => 365,
        _ => return None,
    };
    Some(days * DAY_MS)
}

fn parse_min_count(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix(">=") {
        rest.trim().parse::<u32>().ok()
    } else if let Some(rest) = s.strip_prefix('>') {
        rest.trim().parse::<u32>().ok().map(|n| n.saturating_add(1))
    } else {
        s.parse::<u32>().ok()
    }
}

/// Folders full of what a program put there. What is in them comes last.
const GENERATED: &[&str] = &[
    "node_modules", "target", "__pycache__", "venv", ".venv", ".git", ".build", ".next", "dist",
    "Pods", "DerivedData",
];

/// The best matches first: names that are the word, then those that begin with
/// it, then those with a word that does, and the nearest of each. What is
/// equally good stays in the order it has.
pub fn best_first(entries: &mut [Entry], root: &Path, words: &[String]) {
    let mut folded = String::new();
    entries.sort_by_cached_key(|e| {
        name::fold_into(&e.name, &mut folded);
        let far: u32 = words.iter().map(|w| u32::from(distance(&folded, w))).sum();
        let above = e.path.parent().unwrap_or(root);
        let above = above.strip_prefix(root).unwrap_or(above);
        let (mut depth, mut generated) = (0u32, false);
        for step in above.components() {
            depth += 1;
            generated |= GENERATED.iter().any(|g| step.as_os_str() == *g);
        }
        (generated, far, depth)
    });
}

/// How far a folded name is from being the word.
fn distance(name: &str, word: &str) -> u8 {
    match name.strip_prefix(word) {
        Some("") => return 0,
        // Only the extension is left.
        Some(rest) if rest.rfind('.') == Some(0) => return 0,
        Some(rest) if !rest.starts_with(char::is_alphanumeric) => return 1,
        Some(_) => return 2,
        None => {}
    }
    let begins = |(at, _): (usize, &str)| !name[..at].ends_with(char::is_alphanumeric);
    if name.match_indices(word).any(begins) {
        3
    } else {
        4
    }
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

struct Shared {
    root: PathBuf,
    query: Query,
    hidden: Hidden,
    among: Option<Among>,
    stop: AtomicBool,
    finished: AtomicBool,
    results: Mutex<Vec<Entry>>,
    queue: Mutex<Queue>,
    changed: Condvar,
    notifier: Mutex<(Option<Notifier>, Option<Instant>)>,
}

/// Folders still to visit, nearest first, and how many are being visited now.
struct Queue {
    folders: VecDeque<PathBuf>,
    /// What was made or fetched by a program. Reading all of it comes last.
    later: VecDeque<PathBuf>,
    busy: usize,
    waiting: usize,
}

/// A running search. Results can be read while it is still going.
pub struct Search(Arc<Shared>);

impl Search {
    /// Start searching under `root` for `query` (words plus optional `kind:`,
    /// `ext:`, `size:`, `date:` filters in English or Spanish).
    pub fn start(root: &Path, query: &str, show_hidden: bool) -> Search {
        Self::start_with_hidden(root, query, if show_hidden { Hidden::All } else { Hidden::None })
    }

    pub fn start_with_hidden(root: &Path, query: &str, hidden: Hidden) -> Search {
        Self::start_among(root, query, hidden, None)
    }

    /// `among` answers for `git:changed`. Without it nothing is known to be.
    pub fn start_among(root: &Path, query: &str, hidden: Hidden, among: Option<Among>) -> Search {
        let parsed = Query::parse(query, now_millis());
        let reads = !parsed.texts.is_empty();
        let empty = parsed.is_empty() || parsed.changed && among.is_none();
        let among = among.filter(|_| parsed.changed);
        let mut folders = VecDeque::new();
        if !empty {
            folders.push_back(root.to_owned());
        }
        let shared = Arc::new(Shared {
            root: root.to_owned(),
            query: parsed,
            hidden,
            among,
            stop: AtomicBool::new(false),
            finished: AtomicBool::new(empty),
            results: Mutex::default(),
            queue: Mutex::new(Queue { folders, later: VecDeque::new(), busy: 0, waiting: 0 }),
            changed: Condvar::new(),
            notifier: Mutex::new((None, None)),
        });
        if !empty {
            // 4 workers hit the sweet spot for APFS directory traversal without lock contention.
            // Reading what is in files is work for more of them.
            let most = if reads { 8 } else { 4 };
            let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(most);
            for _ in 0..threads {
                let shared = shared.clone();
                std::thread::spawn(move || shared.work());
            }
        }
        Search(shared)
    }

    pub fn set_notifier(&self, notifier: Notifier) {
        let mut guard = self.0.notifier.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_finished() || self.count() > 0 {
            notifier.fire();
        }
        guard.0 = Some(notifier);
    }

    pub fn is_finished(&self) -> bool {
        self.0.finished.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn count(&self) -> usize {
        self.0.results.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn results(&self) -> Vec<Entry> {
        self.0.results.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
        self.0.changed.notify_all();
    }
}

impl Shared {
    fn notify(&self, immediate: bool) {
        let mut guard = self.notifier.lock().unwrap_or_else(|e| e.into_inner());
        let (ref notifier, ref mut last_sent) = *guard;
        let now = Instant::now();
        if !immediate {
            if let Some(last) = *last_sent {
                if now.duration_since(last) < NOTIFY_INTERVAL {
                    return;
                }
            }
        }
        if let Some(notifier) = notifier {
            *last_sent = Some(now);
            notifier.fire();
        }
    }

    fn finish_if_idle(&self) {
        let was_finished = self.finished.swap(true, std::sync::atomic::Ordering::AcqRel);
        self.changed.notify_all();
        if !was_finished {
            self.notify(true);
        }
    }

    fn work(&self) {
        struct BusyGuard<'a> {
            shared: &'a Shared,
            active: bool,
        }
        impl Drop for BusyGuard<'_> {
            fn drop(&mut self) {
                if self.active {
                    let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
                    q.busy = q.busy.saturating_sub(1);
                    let done = (self.shared.stop.load(Relaxed)
                        || (q.folders.is_empty() && q.later.is_empty()))
                        && q.busy == 0;
                    drop(q);
                    if done {
                        self.shared.finish_if_idle();
                    } else {
                        self.shared.changed.notify_all();
                    }
                }
            }
        }

        let mut folded = String::with_capacity(128);
        let mut prefix = Vec::with_capacity(256);
        let mut inside = Vec::new();
        let mut found = Vec::new();
        let mut space = Vec::new();
        let _unnoticed = (!self.query.texts.is_empty()).then(sys::Unnoticed::new);
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if self.stop.load(Relaxed)
                || (queue.folders.is_empty() && queue.later.is_empty() && queue.busy == 0)
            {
                let done = queue.busy == 0;
                self.changed.notify_all();
                drop(queue);
                if done {
                    self.finish_if_idle();
                }
                return;
            }
            // A source folder still being read can have more below it. Give
            // it the first chance at the result limit, even with idle workers.
            if queue.folders.is_empty() && queue.busy == 0 {
                queue.folders = std::mem::take(&mut queue.later);
                if queue.folders.len() > 1 && queue.waiting > 0 {
                    self.changed.notify_all();
                }
            }
            let Some(folder) = queue.folders.pop_front() else {
                queue.waiting += 1;
                queue = self.changed.wait(queue).unwrap_or_else(|e| e.into_inner());
                queue.waiting -= 1;
                continue;
            };
            queue.busy += 1;
            drop(queue);

            let mut guard = BusyGuard { shared: self, active: true };
            inside.clear();
            found.clear();
            self.visit(&folder, &mut folded, &mut prefix, &mut inside, &mut found, &mut space);

            queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            let mut added_now = 0usize;
            if !inside.is_empty() && !self.stop.load(Relaxed) {
                for folder in inside.drain(..) {
                    if !self.query.texts.is_empty() && is_made(&folder) {
                        queue.later.push_back(folder);
                    } else {
                        queue.folders.push_back(folder);
                        added_now += 1;
                    }
                }
            } else {
                inside.clear();
            }
            queue.busy -= 1;
            guard.active = false;
            let all_idle = queue.folders.is_empty() && queue.busy == 0;
            if all_idle && !queue.later.is_empty() {
                self.changed.notify_all();
            } else if queue.waiting > 0 {
                if (all_idle && queue.later.is_empty()) || added_now > 1 {
                    self.changed.notify_all();
                } else if added_now == 1 {
                    self.changed.notify_one();
                }
            } else if all_idle && queue.later.is_empty() {
                self.changed.notify_all();
            }
        }
    }

    /// Record the matches in one folder and collect the folders inside it.
    fn visit(
        &self,
        folder: &Path,
        folded: &mut String,
        prefix: &mut Vec<u8>,
        inside: &mut Vec<PathBuf>,
        found: &mut Vec<Entry>,
        space: &mut Vec<u8>,
    ) {
        prefix.clear();
        prefix.extend_from_slice(folder.as_os_str().as_bytes());
        if !prefix.ends_with(b"/") {
            prefix.push(b'/');
        }
        let allowed = self.query.allows_folder(&self.root, folder);
        let dir_access = (allowed
            && (self.query.min_accessed_ms.is_some() || self.query.min_opens.is_some()))
        .then(|| access::dir_snapshot(folder))
        .flatten();

        let _ = sys::read_dir_bulk(folder, sys::ScanMode::Search, |item| {
            if self.stop.load(Relaxed) {
                return false;
            }
            if !self.hidden.shows(item.name, item.is_hidden) {
                return true;
            }
            let one = match &self.among {
                Some(among) => match among(&join_bytes(prefix, item.name)) {
                    Some(one) => one,
                    None => return true,
                },
                None => true,
            };
            let owned_name;
            let name_str: &str = match std::str::from_utf8(item.name) {
                Ok(s) => s,
                Err(_) => {
                    owned_name = String::from_utf8_lossy(item.name).into_owned();
                    &owned_name
                }
            };

            if allowed
                && one
                && self.query.matches_item(item, name_str, prefix, folded, dir_access.as_ref())
            {
                if self.query.texts.is_empty() {
                    found.push(Entry::from_bulk(join_bytes(prefix, item.name), item));
                } else if !item.is_dir
                    && !item.is_symlink
                    && (1..=content::LARGEST).contains(&item.size)
                {
                    // A large folder may have very few hits. Only make entries
                    // for those, as the directory batches arrive.
                    let path = join_bytes(prefix, item.name);
                    let stopped = || self.stop.load(Relaxed);
                    if self.query.texts.iter().all(|text| text.is_in(&path, space, stopped)) {
                        self.add_one(Entry::from_bulk(path, item));
                    }
                }
            }
            if item.is_dir && !name::is_package_name(name_str) {
                let path = join_bytes(prefix, item.name);
                if !sys::is_duplicate_mount(&path) {
                    inside.push(path);
                }
            }
            true
        });

        self.add_batch(found);
    }

    fn add_one(&self, entry: Entry) {
        let mut results = self.results.lock().unwrap_or_else(|e| e.into_inner());
        results.push(entry);
        let hit_limit = results.len() >= MAX_RESULTS;
        if hit_limit {
            results.truncate(MAX_RESULTS);
            self.stop.store(true, Relaxed);
        }
        drop(results);
        self.notify(hit_limit);
    }

    fn add_batch(&self, found: &mut Vec<Entry>) {
        if found.is_empty() {
            return;
        }
        let mut results = self.results.lock().unwrap_or_else(|e| e.into_inner());
        results.extend(found.drain(..));
        let hit_limit = results.len() >= MAX_RESULTS;
        if hit_limit {
            results.truncate(MAX_RESULTS);
            self.stop.store(true, Relaxed);
        }
        drop(results);
        self.notify(hit_limit);
    }
}

/// Whether what is in a folder was most likely not written by anyone here.
fn is_made(folder: &Path) -> bool {
    let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    GENERATED.contains(&name) || matches!(name, "build" | "out" | "vendor" | "Library")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn find(root: &Path, query: &str, hidden: bool) -> Vec<String> {
        let search = Search::start(root, query, hidden);
        while !search.is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut names: Vec<_> = search.results().into_iter().map(|e| e.name).collect();
        names.sort();
        names
    }

    #[test]
    fn finds_by_words_without_accents() {
        let dir = sys::test_dir("search");
        fs::create_dir_all(dir.join("x/y/z")).unwrap();
        fs::create_dir_all(dir.join("Tool.app/Contents")).unwrap();
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(dir.join("x/y/z/Informe Año 2026.pdf"), "").unwrap();
        fs::write(dir.join("informe viejo.pdf"), "").unwrap();
        fs::write(dir.join(".git/informe"), "").unwrap();
        fs::write(dir.join("Tool.app/Contents/informe"), "").unwrap();
        assert_eq!(find(&dir, "informe", false), ["Informe Año 2026.pdf", "informe viejo.pdf"]);
        assert_eq!(find(&dir, "ano inform", false), ["Informe Año 2026.pdf"]);
        assert_eq!(find(&dir, "informe", true).len(), 3);
        assert!(find(&dir, "   ", false).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn parses_english_and_spanish_filters() {
        let now = 1_800_000_000_000i64;
        let q = Query::parse("kind:image ext:png size:>10mb date:week vacaciones", now);
        assert_eq!(q.words, ["vacaciones"]);
        assert_eq!(q.kinds, [FileKind::Image]);
        assert_eq!(q.exts, ["png"]);
        assert_eq!(q.sizes, [SizeFilter { op: SizeOp::Gt, bytes: 10_000_000 }]);
        assert_eq!(q.min_modified_ms, Some(now - 7 * DAY_MS));

        let es = Query::parse("tipo:imagen tamaño:>1.5mb fecha:año ext:.PDF informe", now);
        assert_eq!(es.words, ["informe"]);
        assert_eq!(es.kinds, [FileKind::Image]);
        assert_eq!(es.exts, ["pdf"]);
        assert_eq!(es.sizes, [SizeFilter { op: SizeOp::Gt, bytes: 1_500_000 }]);
        assert_eq!(es.min_modified_ms, Some(now - 365 * DAY_MS));

        let es2 = Query::parse("clase:carpeta fecha:hoy tipo:código tipo:música tipo:comprimido", now);
        assert_eq!(es2.kinds, [FileKind::Folder, FileKind::Code, FileKind::Audio, FileKind::Archive]);
        assert_eq!(es2.min_modified_ms, Some(now - DAY_MS));

        // Unknown filter key stays a normal word.
        let fallback = Query::parse("foo:bar size:nope", now);
        assert_eq!(fallback.words, ["foo:bar", "size:nope"]);
    }

    #[test]
    fn short_filters_are_filters_only_when_they_are_clear() {
        let one = |raw: &str| {
            let mut all = parts(raw);
            assert_eq!(all.len(), 1, "{raw}");
            all.remove(0)
        };
        let size = |op, bytes| Some(Filter::Size(SizeFilter { op, bytes }));
        assert_eq!(one(">10mb").filter, size(SizeOp::Gt, 10_000_000));
        assert_eq!(one("<=1.5k").filter, size(SizeOp::Le, 1_500));
        assert_eq!(one("*.rs,TS").filter, Some(Filter::Exts(vec!["rs".into(), "ts".into()])));
        assert_eq!(one("today").filter, Some(Filter::Modified(DAY_MS)));
        assert_eq!(one("Semana").filter, Some(Filter::Modified(7 * DAY_MS)));
        assert_eq!(one("folder:").filter, Some(Filter::Kinds(vec![FileKind::Folder])));
        assert_eq!(one("folder:Código").filter, Some(Filter::Within("codigo".into())));
        for plain in [
            "10mb", ">10", ">", "<html>", "->", "a>b", "weekly", "todays", "month", "\"today\"",
            "\"ext:rs\"", "ext:", "kind:", "kind:im", "*.", "*", "*.*", "size:big", "http://x.y",
            ".rs", "date:tomorrow",
        ] {
            assert_eq!(one(plain).filter, None, "{plain}");
            assert!(!one(plain).word.is_empty(), "{plain}");
        }
    }

    #[test]
    fn parts_know_their_place_and_quotes_keep_words_together() {
        let raw = "  Año ext:rs \"two words\"  \"open en";
        let all = parts(raw);
        let texts: Vec<_> = all.iter().map(|p| &raw[p.range.clone()]).collect();
        assert_eq!(texts, ["Año", "ext:rs", "\"two words\"", "\"open en"]);
        let words: Vec<_> = all.iter().map(|p| p.word.as_str()).collect();
        assert_eq!(words, ["ano", "", "two words", "open en"]);
        assert!(parts("  \"\" \" ").is_empty());
    }

    #[test]
    fn text_is_looked_for_inside_files() {
        let dir = sys::test_dir("search-text");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() { Orbit::new() }").unwrap();
        fs::write(dir.join("src/lib.rs"), "pub struct Orbit;\n// two words").unwrap();
        fs::write(dir.join("node_modules/x/orbit.js"), "orbit()").unwrap();
        fs::write(dir.join("orbit.bin"), b"\0\0orbit").unwrap();
        fs::write(dir.join("notes.md"), "nothing").unwrap();
        assert_eq!(find(&dir, "text:orbit", false), ["lib.rs", "main.rs", "orbit.js"]);
        assert_eq!(find(&dir, "texto:ORBIT ext:rs lib", false), ["lib.rs"]);
        assert_eq!(find(&dir, "text:orbit text:main", false), ["main.rs"]);
        assert_eq!(find(&dir, "text:\"two words\" lib", false), ["lib.rs"]);
        assert!(find(&dir, "text:words\\ two", false).is_empty());
        // Until there is something to look for it changes nothing.
        assert_eq!(find(&dir, "notes text:", false), ["notes.md"]);
        assert!(find(&dir, "text:", false).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn generated_trees_wait_for_the_last_source_folder() {
        let dir = sys::test_dir("search-later");
        let source = dir.join("src/a/b/c/d/e/f");
        let made = dir.join("node_modules");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(made.join("dep")).unwrap();
        fs::write(source.join("first"), "orbit").unwrap();
        fs::write(made.join("second"), "orbit").unwrap();
        fs::write(made.join("dep/third"), "orbit").unwrap();
        let search = Search::start(&dir, "text:orbit", true);
        while !search.is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let found = search.results();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].name, "first");
    }

    #[test]
    fn changed_files_are_those_somebody_else_knows() {
        let dir = sys::test_dir("search-among");
        for folder in ["src/ui", "target"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        for file in ["src/ui/main.rs", "src/lib.rs", "target/main.rs", "main.md"] {
            fs::write(dir.join(file), "orbit").unwrap();
        }
        let find = |query: &str, known: bool| {
            let root = dir.clone();
            let among: Among = Arc::new(move |path| {
                let below = path.strip_prefix(&root).ok()?.to_str()?;
                assert!(!below.starts_with("target/"), "nothing there to look at");
                match below {
                    "src" | "src/ui" => Some(false),
                    "src/ui/main.rs" | "main.md" => Some(true),
                    _ => None,
                }
            });
            let search = Search::start_among(&dir, query, Hidden::All, known.then_some(among));
            while !search.is_finished() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let mut names: Vec<_> = search.results().into_iter().map(|e| e.name).collect();
            names.sort();
            names
        };
        assert_eq!(find("git:changed", true), ["main.md", "main.rs"]);
        assert_eq!(find("git:cambios main ext:rs", true), ["main.rs"]);
        assert_eq!(find("git:changed text:orbit", true), ["main.md", "main.rs"]);
        assert!(find("git:changed", false).is_empty());
        // Another word leaves out nothing, and what is no filter is a name.
        assert_eq!(find("main", false).len(), 3);
        assert_eq!(parts("git:")[0].filter, None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn quoted_text_is_one_part() {
        let raw = "a text:\"two words\" b contiene:\"and on";
        let all = parts(raw);
        let texts: Vec<_> = all.iter().map(|p| &raw[p.range.clone()]).collect();
        assert_eq!(texts, ["a", "text:\"two words\"", "b", "contiene:\"and on"]);
        assert_eq!(all[1].filter, Some(Filter::Text("two words".into())));
        assert_eq!(all[3].filter, Some(Filter::Text("and on".into())));
    }

    #[test]
    fn a_date_that_is_also_a_name_finds_both() {
        let dir = sys::test_dir("search-dated");
        let old = SystemTime::now() - Duration::from_secs(40 * 86_400);
        for name in ["today.md", "old.md", "new.md"] {
            let file = fs::File::create(dir.join(name)).unwrap();
            if name != "new.md" {
                file.set_modified(old).unwrap();
            }
        }
        assert_eq!(find(&dir, "today", false), ["new.md", "today.md"]);
        assert_eq!(find(&dir, "\"today\"", false), ["today.md"]);
        assert_eq!(find(&dir, "date:today", false), ["new.md"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_looks_only_below_folders_called_like_that() {
        let dir = sys::test_dir("search-within");
        fs::create_dir_all(dir.join("app/Src/ui")).unwrap();
        fs::create_dir_all(dir.join("docs")).unwrap();
        for file in ["app/Src/ui/main.rs", "app/Src/main.rs", "docs/main.rs", "main.rs"] {
            fs::write(dir.join(file), file).unwrap();
        }
        assert_eq!(find(&dir, "folder:src main", false).len(), 2);
        assert_eq!(find(&dir, "folder:src in:ui", false), ["main.rs"]);
        // The folder that is searched is not below itself.
        assert!(find(&dir, "folder:search-within main", false).is_empty());
        assert_eq!(find(&dir, "folder:", false), ["Src", "app", "docs", "ui"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_best_match_comes_first() {
        let dir = sys::test_dir("search-best");
        for folder in ["src/ui", "node_modules/main"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        for file in [
            "node_modules/main/main.js", "domain.rs", "src/ui/main.rs", "src/main.rs", "the main thing.txt",
            "maintenance.md", "main-window.rs", "README.md",
        ] {
            fs::write(dir.join(file), "").unwrap();
        }
        let best = |text: &str| {
            let search = Search::start(&dir, text, false);
            while !search.is_finished() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let mut found = search.results();
            let by = crate::listing::SortBy::Name;
            let order = crate::listing::Order { by, ascending: true, folders_first: true };
            crate::listing::sort(&mut found, order);
            best_first(&mut found, &dir, &Query::parse(text, 0).words);
            let below = |e: &Entry| e.path.strip_prefix(&dir).unwrap().display().to_string();
            found.iter().map(below).collect::<Vec<_>>()
        };
        assert_eq!(
            best("main"),
            [
                "src/main.rs", "src/ui/main.rs", "main-window.rs", "maintenance.md",
                "the main thing.txt", "domain.rs", "node_modules/main", "node_modules/main/main.js",
            ]
        );
        assert_eq!(best("main rs")[..2], ["src/main.rs", "src/ui/main.rs"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn searches_with_kind_ext_size_and_date_filters() {
        let dir = sys::test_dir("search-filters");
        fs::create_dir(dir.join("Fotos")).unwrap();
        fs::write(dir.join("Fotos/playa.png"), vec![0u8; 2_500]).unwrap();
        fs::write(dir.join("clip.mp4"), vec![0u8; 5_000]).unwrap();
        fs::write(dir.join("song.mp3"), vec![0u8; 100]).unwrap();
        fs::write(dir.join("notes.pdf"), vec![0u8; 300]).unwrap();
        fs::write(dir.join("backup.zip"), vec![0u8; 400]).unwrap();
        fs::write(dir.join("main.rs"), vec![0u8; 50]).unwrap();

        // Make notes.pdf old (2 years ago)
        let two_years_ago = SystemTime::now() - Duration::from_secs(730 * 86_400);
        fs::File::open(dir.join("notes.pdf")).unwrap().set_modified(two_years_ago).unwrap();

        assert_eq!(find(&dir, "kind:image", false), ["playa.png"]);
        assert_eq!(find(&dir, "tipo:video", false), ["clip.mp4"]);
        assert_eq!(find(&dir, "tipo:música", false), ["song.mp3"]);
        assert_eq!(find(&dir, "kind:document", false), ["notes.pdf"]);
        assert_eq!(find(&dir, "tipo:carpeta", false), ["Fotos"]);
        assert_eq!(find(&dir, "tipo:comprimido", false), ["backup.zip"]);
        assert_eq!(find(&dir, "tipo:código", false), ["main.rs"]);
        assert_eq!(find(&dir, "ext:pdf", false), ["notes.pdf"]);
        assert_eq!(find(&dir, "size:>2kb", false), ["clip.mp4", "playa.png"]);
        assert_eq!(find(&dir, "tamaño:>2kb kind:image", false), ["playa.png"]);
        assert_eq!(find(&dir, "date:today ext:pdf", false), Vec::<String>::new());
        assert_eq!(find(&dir, "fecha:hoy kind:code", false), ["main.rs"]);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn matches_composed_and_decomposed_unicode_names_against_plain_words() {
        let dir = sys::test_dir("search-unicode");
        let nfc = "Caf\u{00e9}_\u{00c1}rbol_NFC.pdf";
        let nfd = "Reunio\u{0301}n_An\u{0303}o_NFD.txt";
        let sharp = "Stra\u{00df}e_\u{00dc}bung.md";
        fs::write(dir.join(nfc), "").unwrap();
        fs::write(dir.join(nfd), "").unwrap();
        fs::write(dir.join(sharp), "").unwrap();

        assert_eq!(find(&dir, "cafe arbol", false), [nfc]);
        assert_eq!(find(&dir, "cafe ext:pdf", false), [nfc]);
        assert_eq!(find(&dir, "reunion ano", false), [nfd]);
        assert_eq!(find(&dir, "reuni\u{00f3}n a\u{00f1}o", false), [nfd]);
        assert_eq!(find(&dir, "strasse ubung", false), [sharp]);
        assert_eq!(find(&dir, "stra\u{00df}e", false), [sharp]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn searches_with_opened_and_opens_filters() {
        let dir = sys::test_dir("search-access");
        let a = dir.join("frequent.txt");
        let b = dir.join("once.txt");
        let c = dir.join("never.txt");
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        fs::write(&c, "c").unwrap();

        let now = now_millis();
        access::record(&a, now);
        access::record(&a, now);
        access::record(&a, now);
        access::record(&b, now);

        assert_eq!(find(&dir, "opens:>1", false), ["frequent.txt"]);
        assert_eq!(find(&dir, "opened:most", false), ["frequent.txt", "once.txt"]);
        assert_eq!(find(&dir, "abierto:más", false), ["frequent.txt", "once.txt"]);
        assert_eq!(find(&dir, "accessed:today opens:>=2", false), ["frequent.txt"]);

        let q = Query::parse("opened:week opens:>=3", 1_800_000_000_000);
        assert_eq!(q.min_accessed_ms, Some(1_800_000_000_000 - 7 * DAY_MS));
        assert_eq!(q.min_opens, Some(3));
        fs::remove_dir_all(dir).unwrap();
    }
}
