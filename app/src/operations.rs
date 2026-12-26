//! Everything that changes files. Work owns its paths, so neither another
//! selection nor a new listing can point a confirmation or an undo elsewhere.
//! This half runs on its own thread and knows nothing about windows.
use super::*;
use found_core::{
    batch_rename,
    job::{self, Job, State},
    name::fold,
    ops::{self, Action, Conflict},
};
use locale::{count, trf};
use platform::tags;

pub type Pairs = Vec<(PathBuf, PathBuf)>;
use found_core::sys::Identity;
fn identity(path: &Path) -> Option<Identity> {
    Identity::read(path).ok()
}
type TagList = Vec<(PathBuf, Vec<String>)>;
#[derive(Clone)]
pub enum Work {
    Transfer(Action, Pairs, Option<Conflict>),
    Replace(Action, Pairs, HashMap<PathBuf, Identity>),
    Trash(Vec<PathBuf>),
    ConfirmDelete(Vec<PathBuf>),
    Delete(Vec<PathBuf>, HashMap<PathBuf, Identity>),
    Empty,
    Rename(Pairs),
    Create(PathBuf, bool),
    Compress(Vec<PathBuf>),
    Tags(Vec<PathBuf>, usize),
    Restore(TagList),
    Guarded(Box<Work>, Vec<Option<Identity>>),
    /// Not files, but undone in the same order as they are.
    Layout(Box<customize::Kept>),
    Views(Box<settings::Views>),
}
impl Work {
    pub fn operation(&self) -> &Self {
        match self {
            Self::Guarded(work, _) => work,
            _ => self,
        }
    }
    fn retain_sources(&mut self, mut keep: impl FnMut(&Path) -> bool) {
        match self {
            Self::Transfer(_, pairs, _) | Self::Rename(pairs) => pairs.retain(|(p, _)| keep(p)),
            Self::Trash(paths) => paths.retain(|p| keep(p)),
            Self::Restore(tags) => tags.retain(|(p, _)| keep(p)),
            _ => {}
        }
    }
    /// Remember the actual items for undo and redo. Paths alone may later
    /// refer to other files, including after a non-undoable Replace.
    fn guarded(mut self) -> Self {
        let mut ids = vec![];
        self.retain_sources(|path| {
            ids.push(identity(path));
            true
        });
        Self::Guarded(Box::new(self), ids)
    }

    /// What the progress card says while it runs.
    pub fn title(&self) -> String {
        match self {
            Self::Transfer(Action::Move, items, _) | Self::Replace(Action::Move, items, _) => {
                trf("Moving %@", &[&count(items.len())])
            }
            Self::Transfer(_, items, _) | Self::Replace(_, items, _) => {
                trf("Copying %@", &[&count(items.len())])
            }
            Self::Delete(paths, _) => trf("Deleting %@", &[&count(paths.len())]),
            Self::Guarded(work, _) => work.title(),
            Self::Compress(_) => tr("Compress"),
            Self::Trash(_) => tr("Move to Trash"),
            _ => String::new(),
        }
    }
    /// The name undoing it goes by.
    pub fn name(&self) -> String {
        tr(match self {
            Self::Transfer(Action::Move, ..) | Self::Replace(Action::Move, ..) => "Move",
            Self::Transfer(..) | Self::Replace(..) => "Copy",
            Self::Trash(_) => "Move to Trash",
            Self::ConfirmDelete(_) | Self::Delete(..) | Self::Empty => "Delete",
            Self::Rename(_) => "Rename",
            Self::Create(_, true) => "New Folder",
            Self::Create(..) => "New File",
            Self::Compress(_) => "Compress",
            Self::Tags(..) | Self::Restore(_) => "Tags",
            Self::Guarded(work, _) => return work.name(),
            Self::Layout(kept) => kept.name(),
            Self::Views(_) => "View Options",
        })
    }
}

/// A question that has to be answered before anything is touched.
pub struct Question {
    pub work: Work,
    pub title: String,
    pub detail: String,
    /// What the button that goes on with it says.
    pub yes: &'static str,
    /// The one item in the way and the one arriving, to compare.
    pub sides: Vec<Side>,
    pub merge: bool,
    pub skip: bool,
}
pub struct Side {
    pub title: String,
    pub facts: Vec<String>,
    pub icon: Option<platform::Picture>,
}
#[derive(Default)]
pub struct Outcome {
    /// What is there now that was not there before, or was elsewhere.
    pub made: Vec<PathBuf>,
    pub inverse: Option<Work>,
    pub ask: Option<Box<Question>>,
    pub errors: Vec<(PathBuf, String)>,
    /// Old and new places, for the sidebar and folder settings to follow.
    pub moved: Pairs,
    pub cancelled: bool,
}
impl Outcome {
    fn created(path: PathBuf) -> Self {
        Self {
            made: vec![path.clone()],
            inverse: Some(Work::Trash(vec![path])),
            ..Self::default()
        }
    }
    fn fail(&mut self, path: &Path, error: impl std::fmt::Display) {
        self.errors.push((path.to_owned(), error.to_string()))
    }
    /// Follow a job of the engine to its end and take over what it did.
    fn follow(&mut self, job: Job, tx: &async_channel::Sender<Arc<State>>) {
        let state = &job.0;
        let _ = tx.try_send(state.clone());
        let (notifier, rx) = notifier();
        job.set_notifier(notifier);
        while !state.is_finished() {
            if rx.recv_blocking().is_err() {
                break;
            }
            let _ = tx.try_send(state.clone());
        }
        self.cancelled |= state.is_cancelled();
        for f in state.failures.lock().unwrap().iter() {
            self.fail(&f.path, explain(f.code))
        }
        for r in state.results.lock().unwrap().iter() {
            self.made.push(r.to.clone());
            // Replacing destroyed something, so going back would only half work.
            if !r.replaced {
                self.moved.push((r.from.clone(), r.to.clone()))
            }
        }
    }
}
fn explain(code: i32) -> String {
    match code {
        job::ERROR_INTO_ITSELF => tr("A folder can’t be placed inside itself."),
        job::ERROR_REPLACES_SOURCE => tr("This would replace the folder that contains the item."),
        job::ERROR_UNSUPPORTED_FILE => tr("This kind of file can’t be copied."),
        job::ERROR_CHANGED => tr("Something else is there now, so it was left alone."),
        n if n > 0 => platform::error(n),
        _ => tr("Something unexpected went wrong."),
    }
}
fn io(error: std::io::Error) -> String {
    explain(job::error_code(&error))
}
/// Events of the engine as a channel. It keeps exactly one sender until it lets
/// go of the notifier, and only the latest counters matter, so one slot is enough.
pub fn notifier() -> (job::Notifier, async_channel::Receiver<()>) {
    type Sender = async_channel::Sender<()>;
    extern "C" fn fire(p: *mut std::ffi::c_void) {
        let _ = unsafe { &*p.cast::<Sender>() }.try_send(());
    }
    extern "C" fn release(p: *mut std::ffi::c_void) {
        drop(unsafe { Box::from_raw(p.cast::<Sender>()) });
    }
    let (tx, rx) = async_channel::bounded(1);
    let ptr = Box::into_raw(Box::new(tx)).cast();
    (unsafe { job::Notifier::new(fire, release, ptr) }, rx)
}

/// A folder takes along what is inside it. An item listed next to a folder
/// that contains it, as search results can be, would be handled twice.
pub fn outermost(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let all: HashSet<PathBuf> = paths.iter().cloned().collect();
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter(|p| !p.ancestors().skip(1).any(|a| all.contains(a)) && seen.insert(p.clone()))
        .collect()
}
/// Two sources of one name can't both replace the same item: the second would
/// destroy the first, which just arrived. They are told apart as disks do.
fn repeated(items: Pairs) -> (Pairs, Pairs) {
    let mut taken = HashSet::new();
    items.into_iter().partition(|(_, to)| {
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        taken.insert((to.parent().map(Path::to_owned), fold(&name)))
    })
}

fn conflict(action: Action, items: &Pairs) -> Option<Box<Question>> {
    let taken: Vec<_> = items
        .iter()
        .filter(|(a, b)| a != b)
        .filter_map(|(a, b)| Some((a, b, identity(b)?)))
        .collect();
    let &(from, to, _) = taken.first()?;
    let real = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_dir());
    let merge = taken.iter().any(|(a, b, _)| real(a) && real(b));
    let side = |title: &str, path: &Path| Side {
        title: tr(title),
        icon: platform::icon(path, 48.),
        facts: Entry::read(path.into())
            .map(|e| {
                let size = if e.is_dir {
                    tr("Folder")
                } else {
                    platform::bytes(e.size).to_string()
                };
                vec![platform::date(e.modified, 2).to_string(), size]
            })
            .unwrap_or_default(),
    };
    Some(Box::new(Question {
        title: if taken.len() == 1 {
            trf("“%@” already exists here.", &[&name(to)])
        } else {
            trf("%d items already exist here.", &[&taken.len()])
        },
        detail: tr(if merge {
            "Replacing deletes the existing item and can’t be undone. Merging combines folders and keeps both when files inside clash."
        } else {
            "Replacing deletes the existing item and can’t be undone."
        }),
        yes: "Replace",
        sides: if taken.len() == 1 {
            vec![side("Already here", to), side("Arriving", from)]
        } else {
            vec![]
        },
        merge,
        skip: items.len() > 1,
        work: Work::Replace(
            action,
            items.clone(),
            taken
                .into_iter()
                .map(|(_, to, id)| (to.clone(), id))
                .collect(),
        ),
    }))
}
/// Nothing is deleted for good without this question.
fn deletion(paths: Vec<PathBuf>) -> Work {
    let ids = paths
        .iter()
        .filter_map(|p| Some((p.clone(), identity(p)?)))
        .collect();
    Work::Delete(paths, ids)
}
fn delete_question(paths: Vec<PathBuf>) -> Box<Question> {
    let paths = outermost(paths);
    let what = match &paths[..] {
        [one] => format!("“{}”", name(one)),
        _ => count(paths.len()),
    };
    sure(
        trf("Delete %@ permanently?", &[&what]),
        "Delete",
        deletion(paths),
    )
}
fn sure(title: String, yes: &'static str, work: Work) -> Box<Question> {
    Box::new(Question {
        work,
        title,
        yes,
        detail: tr("You can’t undo this action."),
        sides: vec![],
        merge: false,
        skip: false,
    })
}

fn transfer(
    action: Action,
    items: Pairs,
    policy: Option<Conflict>,
    approved: Option<HashMap<PathBuf, Identity>>,
    tx: &async_channel::Sender<Arc<State>>,
) -> Outcome {
    if policy.is_none()
        && let Some(question) = conflict(action, &items)
    {
        return Outcome {
            ask: Some(question),
            ..Default::default()
        };
    }
    let policy = policy.unwrap_or(Conflict::KeepBoth);
    let (first, again) = if policy == Conflict::Replace {
        repeated(items)
    } else {
        (items, vec![])
    };
    let mut out = Outcome::default();
    out.follow(
        ops::transfer_checked(
            action,
            first,
            policy,
            tr("copy"),
            approved,
            again.iter().map(|(from, _)| from.clone()).collect(),
        ),
        tx,
    );
    if !again.is_empty() && !out.cancelled {
        out.follow(
            ops::transfer(action, again, Conflict::KeepBoth, tr("copy")),
            tx,
        )
    }
    if out.moved.is_empty() {
        return out;
    }
    out.inverse = Some(if action == Action::Move {
        let back = out.moved.iter().map(|(a, b)| (b.clone(), a.clone()));
        Work::Transfer(Action::Move, back.collect(), Some(Conflict::KeepBoth))
    } else {
        // Nothing left its place, there is nothing to follow.
        let copies = std::mem::take(&mut out.moved);
        Work::Trash(copies.into_iter().map(|(_, to)| to).collect())
    });
    out
}

/// `undo` when this takes something back: then folders that went away with
/// their contents have to be there again first.
pub fn execute(work: Work, undo: bool, tx: &async_channel::Sender<Arc<State>>) -> Outcome {
    let mut out = Outcome::default();
    match work {
        Work::Guarded(mut work, ids) => {
            let mut ids = ids.into_iter();
            let mut kept = 0;
            work.retain_sources(|path| {
                let was = ids.next().flatten().zip(identity(path));
                // Something edited since then is still what was moved here.
                if was.is_some_and(|(was, now)| was.same_document(&now)) {
                    kept += 1;
                    true
                } else {
                    out.fail(path, explain(job::ERROR_CHANGED));
                    false
                }
            });
            // A batch rename is one operation: don't apply part of a swap.
            if kept == 0 || matches!(*work, Work::Rename(_)) && !out.errors.is_empty() {
                return out;
            }
            let mut done = execute(*work, undo, tx);
            done.errors.append(&mut out.errors);
            return done;
        }
        Work::Transfer(Action::Move, mut items, policy) if undo => {
            let mut lost = vec![];
            items.retain(|(from, to)| {
                let made = to.parent().map_or(Ok(()), std::fs::create_dir_all);
                made.map_err(|e| lost.push((from.clone(), io(e)))).is_ok()
            });
            out = transfer(Action::Move, items, policy, None, tx);
            out.errors.append(&mut lost)
        }
        Work::Transfer(action, items, policy) => out = transfer(action, items, policy, None, tx),
        Work::Replace(action, items, ids) => {
            out = transfer(action, items, Some(Conflict::Replace), Some(ids), tx)
        }
        Work::Trash(paths) => {
            for path in paths {
                match platform::trash(&path) {
                    Ok(Some(to)) => out.moved.push((to, path)),
                    // Gone, but macOS does not say where to.
                    Ok(None) => {}
                    Err(e) => out.fail(&path, e),
                }
            }
            let moved = std::mem::take(&mut out.moved);
            if !moved.is_empty() {
                out.inverse = Some(Work::Transfer(
                    Action::Move,
                    moved,
                    Some(Conflict::KeepBoth),
                ))
            }
        }
        Work::Empty => {
            let trash = home().join(".Trash");
            match listing::list(&trash, true, settings::Options::default().order()) {
                Err(e) => out.fail(&trash, io(e)),
                Ok(entries) => {
                    let files: Vec<_> = entries
                        .into_iter()
                        .filter(|e| e.name != ".DS_Store")
                        .map(|e| e.path)
                        .collect();
                    if !files.is_empty() {
                        out.ask = Some(sure(tr("Empty the Trash?"), "Empty Trash", deletion(files)))
                    }
                }
            }
        }
        Work::ConfirmDelete(paths) => out.ask = Some(delete_question(paths)),
        Work::Delete(paths, ids) => {
            let job = ops::delete_if(paths, move |path| {
                let was = ids.get(path).zip(identity(path));
                if was.is_some_and(|(was, now)| was.same_item(&now)) {
                    Ok(())
                } else {
                    Err(job::ERROR_CHANGED)
                }
            });
            out.follow(job, tx);
            out.moved.clear()
        }
        Work::Rename(items) => {
            let done = match &items[..] {
                [(from, to)] => ops::rename(from, to).map_err(|e| (from.clone(), io(e))),
                _ => batch_rename::apply(&items)
                    .map(drop)
                    .map_err(|(p, e)| (p, io(e))),
            };
            if let Err(e) = done {
                out.errors.push(e);
                return out;
            }
            out.made = items.iter().map(|(_, to)| to.clone()).collect();
            let back = items.iter().map(|(a, b)| (b.clone(), a.clone()));
            out.inverse = Some(Work::Rename(back.collect()));
            out.moved = items;
        }
        Work::Create(path, dir) => match ops::create(&path, dir) {
            Ok(path) => out = Outcome::created(path),
            Err(e) => out.fail(&path, io(e)),
        },
        Work::Compress(paths) => match platform::compress(&paths) {
            Ok(path) => out = Outcome::created(path),
            Err(e) => out.fail(&paths[0], e),
        },
        Work::Tags(paths, id) => {
            let mut before = vec![];
            for path in paths {
                match tags::read(&path) {
                    Ok(list) => before.push((path, list)),
                    Err(e) => out.fail(&path, e),
                }
            }
            let mut done = execute(Work::Restore(toggled(before, id)), undo, tx);
            done.errors.append(&mut out.errors);
            return done;
        }
        Work::Restore(entries) => {
            let mut inverse = vec![];
            for (path, tags) in entries {
                let done =
                    tags::read(&path).and_then(|before| tags::write(&path, &tags).map(|()| before));
                match done {
                    Ok(before) => inverse.push((path, before)),
                    Err(e) => out.fail(&path, e),
                }
            }
            if !inverse.is_empty() {
                out.inverse = Some(Work::Restore(inverse))
            }
        }
        // Settings live on the main thread and never come here.
        Work::Layout(_) | Work::Views(_) => {}
    }
    out.inverse = out.inverse.map(Work::guarded);
    out
}
/// Take a tag away if everything has it, otherwise add it where it is missing.
fn toggled(mut entries: TagList, id: usize) -> TagList {
    let has = |tags: &[String]| tags.iter().any(|t| tags::index(t) == id);
    let all = entries.iter().all(|(_, tags)| has(tags));
    for (_, tags) in &mut entries {
        if id == 0 {
            tags.clear()
        } else if all {
            tags.retain(|t| tags::index(t) != id)
        } else if !has(tags) {
            tags.push(format!("{}\n{id}", tags::NAMES[id]))
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A folder of its own for each test, gone when it ends.
    struct Folder(PathBuf);
    impl Folder {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("found-{label}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }
        fn file(&self, path: &str, text: &str) -> PathBuf {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        }
        fn read(&self, path: &str) -> String {
            std::fs::read_to_string(self.0.join(path)).unwrap_or_default()
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn run(work: Work, undo: bool) -> Outcome {
        execute(work, undo, &async_channel::bounded(1).0)
    }

    #[::core::prelude::v1::test]
    fn contents_go_with_their_folder() {
        let paths = ["/a/b/c", "/a/b", "/a/bc", "/a/b", "/d"].map(PathBuf::from);
        let left = outermost(paths.to_vec());
        assert_eq!(left, ["/a/b", "/a/bc", "/d"].map(PathBuf::from));
    }
    #[::core::prelude::v1::test]
    fn permanent_delete_requires_the_item_in_the_question() {
        let f = Folder::new("stale-delete");
        let file = f.file("target", "old");
        let question = delete_question(vec![file.clone()]);
        std::fs::rename(&file, f.0.join("elsewhere")).unwrap();
        f.file("target", "unrelated");
        let out = run(question.work, false);
        assert_eq!(f.read("target"), "unrelated");
        assert_eq!(out.errors.len(), 1);
    }
    #[::core::prelude::v1::test]
    fn replace_only_removes_items_shown_in_the_question() {
        let f = Folder::new("stale-replace");
        let items: Pairs = ["one", "two"]
            .map(|name| {
                (
                    f.file(&format!("src/{name}"), "incoming"),
                    f.0.join("to").join(name),
                )
            })
            .into();
        let old = f.file("to/one", "old");
        let question = conflict(Action::Move, &items).unwrap();
        std::fs::rename(&old, f.0.join("elsewhere")).unwrap();
        f.file("to/one", "different");
        f.file("to/two", "also different");
        let out = run(question.work, false);
        assert_eq!(f.read("to/one"), "different");
        assert_eq!(f.read("to/two"), "also different");
        assert_eq!(out.errors.len(), 2);
    }
    #[::core::prelude::v1::test]
    fn replacing_never_destroys_what_just_arrived() {
        let f = Folder::new("replace");
        let (a, b) = (f.file("a/x.txt", "a"), f.file("b/X.txt", "b"));
        f.file("to/x.txt", "old");
        let items = vec![(a, f.0.join("to/x.txt")), (b, f.0.join("to/X.txt"))];
        let ask = run(Work::Transfer(Action::Move, items.clone(), None), false);
        assert!(ask.ask.is_some());
        assert_eq!(f.read("to/x.txt"), "old");
        let done = run(ask.ask.unwrap().work, false);
        assert!(done.errors.is_empty());
        let mut left: Vec<_> = std::fs::read_dir(f.0.join("to"))
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["a", "b"]);
        // Only the one that replaced nothing can be taken back.
        let Work::Transfer(_, back, _) = done.inverse.as_ref().unwrap().operation() else {
            panic!()
        };
        assert_eq!(back.len(), 1);
    }
    #[::core::prelude::v1::test]
    fn undoing_a_move_brings_back_its_folder() {
        let f = Folder::new("undo");
        let from = f.file("a/b/x.txt", "x");
        let to = f.file("to/other.txt", "").with_file_name("x.txt");
        let done = run(
            Work::Transfer(Action::Move, vec![(from.clone(), to)], None),
            false,
        );
        std::fs::remove_dir_all(f.0.join("a")).unwrap();
        let back = run(done.inverse.unwrap(), true);
        assert!(back.errors.is_empty());
        assert_eq!(f.read("a/b/x.txt"), "x");
        let again = run(back.inverse.unwrap(), false);
        assert!(again.errors.is_empty());
        assert_eq!(f.read("to/x.txt"), "x");
    }
    #[::core::prelude::v1::test]
    fn undo_and_redo_do_not_move_an_unrelated_replacement() {
        for redo in [false, true] {
            let f = Folder::new("undo-replaced");
            let from = f.file("from", "mine");
            let to = f.0.join("to");
            let done = run(
                Work::Transfer(Action::Move, vec![(from.clone(), to.clone())], None),
                false,
            );
            let (work, target) = if redo {
                (run(done.inverse.unwrap(), true).inverse.unwrap(), from)
            } else {
                (done.inverse.unwrap(), to)
            };
            std::fs::rename(&target, f.0.join("elsewhere")).unwrap();
            std::fs::write(&target, "somebody else's").unwrap();
            let out = run(work, !redo);
            assert_eq!(
                std::fs::read_to_string(target).ok().as_deref(),
                Some("somebody else's")
            );
            assert_eq!(out.errors.len(), 1);
            assert!(out.inverse.is_none());
        }
    }
    #[::core::prelude::v1::test]
    fn undo_takes_along_what_was_saved_again() {
        use objc2_foundation::{NSFileManager, NSFileManagerItemReplacementOptions};
        let f = Folder::new("undo-saved");
        let (from, to) = (f.file("from", "first"), f.0.join("to"));
        let items = vec![(from.clone(), to.clone())];
        let done = run(Work::Transfer(Action::Move, items, None), false);
        // How most apps save: a new file takes the place of the old one.
        let new = f.file("new", "edited");
        let url = |p| platform::file_url(p, false).unwrap();
        let before = found_core::sys::file_id(&to.metadata().unwrap());
        NSFileManager::defaultManager()
            .replaceItemAtURL_withItemAtURL_backupItemName_options_resultingItemURL_error(
                &url(&to),
                &url(&new),
                None,
                NSFileManagerItemReplacementOptions::empty(),
                None,
            )
            .unwrap();
        assert_ne!(before, found_core::sys::file_id(&to.metadata().unwrap()));
        let back = run(done.inverse.unwrap(), true);
        assert!(back.errors.is_empty(), "{:?}", back.errors);
        assert_eq!(f.read("from"), "edited");
    }
    #[::core::prelude::v1::test]
    fn a_replaced_item_does_not_prevent_other_moves_being_undone() {
        let f = Folder::new("partial-undo");
        let items = ["a", "b"].map(|n| (f.file(n, n), f.0.join(format!("{n}-moved"))));
        let done = run(Work::Transfer(Action::Move, items.into(), None), false);
        std::fs::rename(f.0.join("b-moved"), f.0.join("saved")).unwrap();
        f.file("b-moved", "other");
        let back = run(done.inverse.unwrap(), true);
        assert_eq!(back.errors.len(), 1);
        assert_eq!(f.read("b-moved"), "other");
        assert_eq!(f.read("a"), "a");
        let again = run(back.inverse.unwrap(), false);
        assert!(again.errors.is_empty());
        assert_eq!(f.read("a-moved"), "a");
    }
    #[::core::prelude::v1::test]
    fn failed_undo_reports_and_offers_nothing() {
        let f = Folder::new("lost");
        let gone = f.0.join("gone.txt");
        let out = run(Work::Rename(vec![(gone, f.0.join("x.txt"))]), true);
        assert_eq!(out.errors.len(), 1);
        assert!(out.inverse.is_none());
    }
    #[::core::prelude::v1::test]
    fn tags_go_only_when_all_have_them() {
        let red = || vec!["Red\n6".to_owned()];
        let some = vec![("/a".into(), red()), ("/b".into(), vec![])];
        let all = toggled(some, 6);
        assert!(all.iter().all(|(_, t)| t.len() == 1));
        assert!(toggled(all, 6).iter().all(|(_, t)| t.is_empty()));
    }
    #[::core::prelude::v1::test]
    fn compress_does_not_clobber_an_existing_temporary_file() {
        let f = Folder::new("zip-temp");
        let temp = format!(
            ".found-{}-{:?}.zip",
            std::process::id(),
            std::thread::current().id()
        );
        f.file(&temp, "mine");
        let out = run(Work::Compress(vec![f.file("note", "note")]), false);
        assert_eq!(f.read(&temp), "mine");
        assert_eq!(out.made, [f.0.join("note.zip")]);
    }
    #[::core::prelude::v1::test]
    fn compress_never_reports_an_incomplete_archive_as_success() {
        let f = Folder::new("zip-missing");
        let items = vec![f.file("one", "a"), f.0.join("missing")];
        let out = run(Work::Compress(items), false);
        assert!(out.made.is_empty());
        assert_eq!(out.errors.len(), 1);
        assert_eq!(std::fs::read_dir(&f.0).unwrap().count(), 1);
        let items = vec![f.0.join("one"), f.file("-two", "b")];
        assert_eq!(run(Work::Compress(items), false).made.len(), 1);
    }
    #[::core::prelude::v1::test]
    fn compressing_leaves_other_archives_alone() {
        let f = Folder::new("zip");
        let a = f.file("a.txt", "a");
        f.file("a.txt.zip", "mine");
        let out = run(Work::Compress(vec![a]), false);
        assert_eq!(out.made, [f.0.join("a.txt 2.zip")]);
        assert_eq!(f.read("a.txt.zip"), "mine");
        let missing = run(Work::Compress(vec![f.0.join("no")]), false);
        assert_eq!(missing.errors.len(), 1);
        assert_eq!(std::fs::read_dir(&f.0).unwrap().count(), 3);
    }
}
