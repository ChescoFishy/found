//! Repositories nobody uses for a while can go, and come back from GitHub.
//! This deletes what people made, so every doubt means that nothing happens:
//! `look` says what a repository has that GitHub has not, `keep` writes down
//! how to bring it back before anything is removed, and `flow` decides when.
mod flow;
mod keep;
mod look;
mod ui;
mod using;
use super::*;
#[cfg(feature = "snapshots")]
pub use flow::pretend;
pub use flow::{Card, News, PANEL, QUESTION, Shown, start};
pub use keep::Record;
use look::Skip;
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
impl World {
    /// Pre-read non-empty `.git/objects/info/alternates` files once off the UI thread.
    pub fn prepare_alternates(&mut self) {
        use std::os::unix::ffi::OsStringExt;
        let mut all = Vec::new();
        for other in &self.others {
            let file = other.join(".git/objects/info/alternates");
            let Ok(lent) = fs::read(file) else {
                continue;
            };
            let targets: Vec<PathBuf> = lent
                .split(|&b| b == b'\n')
                .filter(|l| !l.is_empty())
                .filter_map(|l| {
                    let path: PathBuf = std::ffi::OsString::from_vec(l.to_vec()).into();
                    other.join(".git/objects").join(path).canonicalize().ok()
                })
                .collect();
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
