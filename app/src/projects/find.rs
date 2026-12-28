//! Looks through the whole home folder for projects, once and when asked to.
//! It only reads names and the few small files that say what a repository is:
//! nothing is run in what it comes across.
use super::*;

/// A project that was come across.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// What Git calls it, the same for all of its checkouts.
    pub id: PathBuf,
    pub root: PathBuf,
    /// Nothing without one, as in the middle of a rebase.
    pub branch: Option<String>,
    /// Its checkouts besides the first.
    pub worktrees: usize,
}
pub enum News {
    /// It is in there now.
    Looking(PathBuf),
    Found(Candidate),
}

/// Folders of the home that hold no projects. Merely opening some of them makes
/// macOS ask for photos or music, which nobody expects from this.
const NOT_THERE: [&str; 6] = [
    "Library",
    "Applications",
    "Movies",
    "Music",
    "Pictures",
    "Public",
];
/// Folders packages come in, by the thousands.
const PACKAGES: [&str; 5] = ["Pods", "venv", "site-packages", "__pycache__", "Carthage"];
const DEEPEST: usize = 9;
/// So that a mounted disk with everything on it comes to an end too.
const MOST: usize = 600_000;

/// What the repository at a folder is, read without running Git.
pub fn candidate(root: &Path) -> Option<Candidate> {
    let mark = root.join(".git");
    let own = if mark.is_dir() {
        mark
    } else {
        root.join(small(&mark)?.strip_prefix("gitdir:")?.trim())
    };
    let own = own.canonicalize().ok()?;
    let id = match small(&own.join("commondir")) {
        Some(to) => own.join(to.trim()).canonicalize().ok()?,
        None => own.clone(),
    };
    let head = small(&own.join("HEAD"))?;
    let branch = head.trim().strip_prefix("ref: refs/heads/");
    // Git writes this for what only a newer one can read.
    let branch = branch.filter(|b| *b != ".invalid");
    // What a worktree stands for is where its project is.
    let main = (id != own && id.ends_with(".git"))
        .then(|| id.parent().map(Path::to_owned))
        .flatten();
    let worktrees = fs::read_dir(id.join("worktrees")).map_or(0, |all| {
        all.flatten()
            .filter(|t| {
                small(&t.path().join("gitdir")).is_some_and(|to| Path::new(to.trim()).exists())
            })
            .count()
    });
    Some(Candidate {
        branch: branch.map(str::to_owned),
        root: main.unwrap_or_else(|| root.to_owned()),
        id,
        worktrees,
    })
}
/// A file that is a line or two, or it is not what it says.
fn small(file: &Path) -> Option<String> {
    let meta = fs::metadata(file).ok()?;
    (meta.is_file() && meta.len() < 4096).then(|| fs::read_to_string(file).ok())?
}

/// From the nearest folders to the deepest. `tell` says whether to go on.
pub fn look_through(home: &Path, others: &[PathBuf], mut tell: impl FnMut(News) -> bool) {
    let mut queue: VecDeque<_> = others.iter().map(|p| (p.clone(), 1)).collect();
    queue.push_front((home.to_owned(), 0));
    let mut seen = HashSet::new();
    let mut known = HashSet::new();
    let mut left = MOST;
    let mut last_looking: Option<Instant> = None;
    while let Some((dir, depth)) = queue.pop_front() {
        if !seen.insert(dir.clone()) {
            continue;
        }
        // Said first, as macOS may ask before it goes on (always for shallow
        // folders, throttled deeper to avoid flooding the channel).
        let due = depth <= 1
            || last_looking.is_none_or(|t| t.elapsed() >= Duration::from_millis(35));
        if due {
            last_looking = Some(Instant::now());
            if !tell(News::Looking(dir.clone())) {
                return;
            }
        }
        // A home that is a repository, as for dotfiles, has others in it.
        if dir.join(".git").exists() {
            if let Some(found) = candidate(&dir)
                && known.insert(found.id.clone())
                && !tell(News::Found(found))
            {
                return;
            }
            if depth > 0 {
                continue;
            }
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if left == 0 {
                return;
            }
            left -= 1;
            let file = entry.file_name();
            let name = file.to_string_lossy();
            let skipped = is_no_place(&name)
                || PACKAGES.contains(&&*name)
                || (depth == 0 && NOT_THERE.contains(&&*name));
            if depth < DEEPEST && !skipped && entry.file_type().is_ok_and(|t| t.is_dir()) {
                queue.push_back((entry.path(), depth + 1))
            }
        }
    }
}

/// A search that is on, or is over, and what came of it.
#[derive(Default)]
pub struct Search {
    pub found: Vec<Candidate>,
    /// Those that are not wanted in Projects, by what Git calls them.
    pub left_out: HashSet<PathBuf>,
    /// Where it is right now.
    pub at: Option<PathBuf>,
    pub on: bool,
    pub done: bool,
    task: Option<Task<()>>,
}
impl Search {
    pub fn chosen(&self) -> usize {
        self.found.len().saturating_sub(self.left_out.len())
    }
    /// Enough of it; what was found so far is there to choose from.
    pub fn stop(&mut self) {
        (self.task, self.on, self.done, self.at) = (None, false, true, None)
    }
    pub fn toggle(&mut self, id: &Path) {
        if !self.left_out.remove(id) {
            self.left_out.insert(id.to_owned());
        }
    }
    /// All of them, or none once they all are.
    pub fn toggle_all(&mut self) {
        if self.left_out.is_empty() {
            self.left_out = self.found.iter().map(|c| c.id.clone()).collect()
        } else {
            self.left_out.clear()
        }
    }
}
/// How often the list is drawn anew while it grows.
const BEAT: Duration = Duration::from_millis(60);

impl Browser {
    /// `on` is where the search is kept in the window.
    pub fn find_projects(&mut self, on: fn(&mut Self) -> &mut Search, cx: &mut Cx) {
        let prefs = cx.global::<Library>().index.prefs.clone();
        let (tx, rx) = async_channel::unbounded();
        let others = prefs.roots.clone();
        cx.background_executor()
            .spawn(async move { look_through(&home(), &others, |news| tx.try_send(news).is_ok()) })
            .detach();
        let task = cx.spawn(async move |this, cx| {
            loop {
                let mut batch = vec![];
                let over = loop {
                    match rx.try_recv() {
                        Ok(news) => batch.push(news),
                        Err(e) => break e.is_closed(),
                    }
                };
                let kept = this.update(cx, |app, cx| {
                    let search = on(app);
                    for news in batch {
                        match news {
                            News::Looking(dir) => search.at = Some(dir),
                            News::Found(one) => {
                                // What was hidden before stays so until asked for.
                                if prefs.excluded.contains(&one.id) {
                                    search.left_out.insert(one.id.clone());
                                }
                                search.found.push(one)
                            }
                        }
                    }
                    if over {
                        (search.on, search.done, search.at) = (false, true, None)
                    }
                    cx.notify()
                });
                if kept.is_err() || over {
                    return;
                }
                cx.background_executor().timer(BEAT).await
            }
        });
        *on(self) = Search {
            on: true,
            task: Some(task),
            ..Default::default()
        };
        cx.notify()
    }
}
/// The chosen ones are in Projects from now on, the others are not.
#[cfg(feature = "snapshots")]
pub fn keep(search: Search, cx: &mut App) {
    keep_found(&search, cx)
}
pub fn keep_found(search: &Search, cx: &mut App) {
    if search.found.is_empty() {
        return;
    }
    let (found, left_out) = (&search.found, &search.left_out);
    let lib = cx.global_mut::<Library>();
    let index = Arc::make_mut(&mut lib.index);
    let prefs = Arc::make_mut(&mut index.prefs);
    for one in found {
        if left_out.contains(&one.id) {
            prefs.excluded.insert(one.id.clone());
        } else {
            prefs.excluded.remove(&one.id);
        }
    }
    index.reindex();
    index.version = index.version.wrapping_add(1);
    index.prefs.save();
    for one in found.iter().filter(|c| !left_out.contains(&c.id)) {
        let _ = lib.requests.send(Request::Visit(one.root.clone()));
    }
}
