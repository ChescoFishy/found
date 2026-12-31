//! Repositories nobody uses for a while can go, and come back from GitHub.
//! This deletes what people made, so every doubt means that nothing happens:
//! `look` says what a repository has that GitHub has not, `keep` writes down
//! how to bring it back before anything is removed, and `flow` decides when.
mod flow;
mod keep;
mod look;
pub mod trees;
mod ui;
mod using;
use super::*;
#[cfg(feature = "snapshots")]
pub use flow::pretend;
pub use flow::{Card, News, PANEL, QUESTION, Shown, start};
pub use keep::Record;
use look::Skip;
pub(super) use look::unfinished;
pub(super) use ui::act;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Mode {
    /// Only what can be cloned again just as it is.
    #[default]
    BackedUp,
    /// Also what exists nowhere else.
    Everything,
}
/// What one repository does differently.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub never: bool,
    pub days: Option<u32>,
    pub mode: Option<Mode>,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub on: bool,
    pub days: u32,
    pub mode: Mode,
    /// Past the Trash. Only for what is on GitHub.
    pub direct: bool,
    /// Whether someone saw the list these rules lead to, and agreed.
    pub agreed: bool,
    pub own: HashMap<PathBuf, Own>,
    /// Those for linked worktrees, which have nothing to do with the others.
    pub trees: trees::Rules,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            on: false,
            days: 60,
            mode: Mode::default(),
            direct: false,
            agreed: false,
            own: HashMap::new(),
            trees: Default::default(),
        }
    }
}
/// The rules as they are for one repository.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rule {
    /// None is never.
    pub days: Option<u32>,
    pub mode: Mode,
    pub direct: bool,
}
impl Rules {
    pub fn of(&self, id: &Path) -> Rule {
        let own = self.own.get(id).copied().unwrap_or_default();
        let mode = own.mode.unwrap_or(self.mode);
        Rule {
            // A file somebody edited may say 0, which would be right away.
            days: (!own.never).then_some(own.days.unwrap_or(self.days).max(1)),
            mode,
            direct: self.direct && mode == Mode::BackedUp,
        }
    }
    /// Other rules lead to another list, which someone has to see first.
    fn change(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.clone();
        change(self);
        if *self != before {
            self.agreed = false
        }
        self.own.retain(|_, own| *own != Own::default());
    }
}

type Free = dyn Fn(&Path) -> Result<(), Skip> + Send + Sync;
pub type Alternates = Vec<(PathBuf, Vec<PathBuf>)>;
/// What the work needs of the world around it, so that a test can bring its own.
#[derive(Clone)]
pub struct World {
    /// Where it is written down what was cleaned.
    pub store: PathBuf,
    /// The other repositories there are.
    pub others: Vec<PathBuf>,
    /// Pre-read canonicalized `.git/objects/info/alternates` entries for `others`.
    pub alternates: Option<Arc<Alternates>>,
    /// Folders that must not go along with a repository around them.
    pub places: Vec<PathBuf>,
    pub github: fn(&Path, &str) -> bool,
    pub trash: fn(&Path) -> Result<Option<PathBuf>, String>,
    /// Whether Found itself has nothing to do with it right now.
    pub free: Arc<Free>,
    /// More for Git when it asks a server.
    pub extra: &'static [&'static str],
    /// How long a server may take to answer.
    pub patience: Duration,
}
/// Parse `.git/objects/info/alternates` lines per gitrepository-layout(5):
/// skip empty lines and `#` comments, strip trailing `\r`, and unquote C-style
/// `"..."` entries before resolving relative to `other/.git/objects`.
pub(super) fn parse_alternates(other: &Path, raw: &[u8]) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let base = other.join(".git/objects");
    raw.split(|&b| b == b'\n')
        .filter_map(|line| {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.is_empty() || line.starts_with(b"#") {
                return None;
            }
            let bytes = if line.len() >= 2 && line[0] == b'"' && line[line.len() - 1] == b'"' {
                unquote_alternate(&line[1..line.len() - 1])
            } else {
                line.to_vec()
            };
            if bytes.is_empty() {
                return None;
            }
            let path: PathBuf = std::ffi::OsString::from_vec(bytes).into();
            base.join(path).canonicalize().ok()
        })
        .collect()
}

fn unquote_alternate(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'\\' && i + 1 < raw.len() {
            i += 1;
            match raw[i] {
                b'a' => out.push(0x07),
                b'b' => out.push(0x08),
                b'f' => out.push(0x0C),
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'v' => out.push(0x0B),
                b'\\' => out.push(b'\\'),
                b'"' => out.push(b'"'),
                b'0'..=b'3' if i + 2 < raw.len()
                    && (b'0'..=b'7').contains(&raw[i + 1])
                    && (b'0'..=b'7').contains(&raw[i + 2]) =>
                {
                    let val = ((raw[i] - b'0') << 6)
                        | ((raw[i + 1] - b'0') << 3)
                        | (raw[i + 2] - b'0');
                    out.push(val);
                    i += 2;
                }
                other => out.push(other),
            }
        } else {
            out.push(raw[i]);
        }
        i += 1;
    }
    out
}

impl World {
    /// Pre-read non-empty `.git/objects/info/alternates` files once off the UI thread.
    pub fn prepare_alternates(&mut self) {
        let mut all = Vec::new();
        for other in &self.others {
            let file = other.join(".git/objects/info/alternates");
            let Ok(lent) = fs::read(file) else {
                continue;
            };
            let targets = parse_alternates(other, &lent);
            if !targets.is_empty() {
                all.push((other.clone(), targets));
            }
        }
        self.alternates = Some(Arc::new(all));
    }
}

pub fn now() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests;
