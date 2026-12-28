//! What a routine must never do, tried on folders of its own. Time is made up
//! here, so nothing has to wait.
use super::*;
use arrivals::{Desk, Ready, Rule, errand, there};
use found_core::ops::Conflict;
use keeper::look;
use operations::Pairs;

struct Folder(PathBuf);
impl Folder {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("found-routine-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
    fn dir(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
    fn file(&self, path: &str, text: &str) -> PathBuf {
        let path = self.0.join(path);
        std::fs::write(&path, text).unwrap();
        path
    }
    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.0.join(path)).ok()
    }
    fn names(&self, dir: &str) -> Vec<String> {
        let all = std::fs::read_dir(self.0.join(dir)).unwrap();
        let mut all: Vec<_> = all.map(|f| name(&f.unwrap().path())).collect();
        all.sort();
        all
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// Routines at work without windows: looks at every folder and moves what is
/// ready, as the app would.
struct Bench {
    saved: Saved,
    desks: HashMap<PathBuf, Option<Desk>>,
    now: Instant,
    held: Vec<Ready>,
}
impl Bench {
    fn new(routines: &[(&str, &Path, &Path)]) -> Self {
        let mut all = Routines::default();
        for (pattern, from, to) in routines {
            all.add(pattern.to_string(), from.to_path_buf(), to.to_path_buf())
        }
        let mut bench = Self {
            saved: all.saved,
            desks: HashMap::new(),
            now: Instant::now(),
            held: vec![],
        };
        // What is there now stays.
        assert!(bench.pass(0).is_none());
        bench
    }
    fn all(&self) -> Routines {
        Routines {
            saved: self.saved.clone(),
            ..Default::default()
        }
    }
    fn ready(&mut self, seconds: u64) -> Vec<Ready> {
        self.now += Duration::from_secs(seconds);
        let mut ready = vec![];
        for dir in self.all().sources() {
            let (id, rules) = self.all().rules(&dir);
            let desk = self.desks.remove(&dir).flatten();
            let mut round = look(&dir, id, &rules, desk, self.now);
            let (go, wait) = round.sort();
            ready.extend(go);
            self.held.extend(wait);
            self.desks.insert(dir, round.desk);
        }
        ready
    }
    fn run(&self, work: Work, undo: bool) -> Outcome {
        let folders = self.all().sources().into_iter().collect();
        staying(work, folders, |work| {
            operations::execute(work, undo, &async_channel::bounded(1).0)
        })
    }
    /// One look and what comes of it.
    fn pass(&mut self, seconds: u64) -> Option<Outcome> {
        let ready = self.ready(seconds);
        let all = self.all();
        let to = |id| all.list().iter().find(|r| r.id == id).map(|r| r.to.clone());
        let work = errand(&ready, to)?;
        let out = self.run(work, false);
        self.saved.did(&Errand::new(&ready), &out);
        Some(out)
    }
    /// Long enough for whatever is going to happen.
    fn settle(&mut self) -> Vec<Outcome> {
        (0..12).filter_map(|_| self.pass(3)).collect()
    }
}
fn moving(items: Pairs) -> Work {
    Work::Transfer(Action::Move, items, None)
}

#[::core::prelude::v1::test]
fn what_arrives_goes_on_and_what_was_there_stays() {
    let f = Folder::new("arrives");
    let (from, to) = (f.dir("in"), f.dir("out"));
    f.file("in/invoice-1.pdf", "old");
    let mut b = Bench::new(&[("invoice-*.pdf", &from, &to)]);
    f.file("in/invoice-2.pdf", "new");
    f.file("in/photo.jpg", "other");
    let out = b.settle();
    assert_eq!(out.len(), 1);
    assert_eq!(f.names("in"), ["invoice-1.pdf", "photo.jpg"]);
    assert_eq!(f.names("out"), ["invoice-2.pdf"]);
    let deed = &b.saved.list[0].done[0];
    assert_eq!((&*deed.name, &deed.error), ("invoice-2.pdf", &None));
    assert_eq!(deed.path, to.join("invoice-2.pdf"));
    // Saved again by the app that made it, it is still the one from before.
    f.file("in/invoice-1.pdf", "old, but longer");
    assert!(b.settle().is_empty());
}
#[::core::prelude::v1::test]
fn several_files_go_together() {
    let f = Folder::new("together");
    let (from, to) = (f.dir("in"), f.dir("out"));
    let mut b = Bench::new(&[("*.pdf", &from, &to)]);
    f.file("in/1.pdf", "1");
    assert!(b.pass(1).is_none());
    f.file("in/2.pdf", "2");
    assert!(b.pass(1).is_none());
    f.file("in/3.pdf", "3");
    let out = b.settle();
    assert_eq!((out.len(), out[0].made.len()), (1, 3));
}
#[::core::prelude::v1::test]
fn a_download_is_left_alone_until_it_is_complete() {
    let f = Folder::new("download");
    let (from, to) = (f.dir("in"), f.dir("out"));
    f.file("in/early.pdf.crdownload", "half");
    let mut b = Bench::new(&[("*", &from, &to)]);
    for end in ["crdownload", "download", "part", "PART"] {
        f.file(&format!("in/a-{end}.pdf.{end}"), "half");
    }
    // An empty one that holds the name for the file beside it.
    f.file("in/b.pdf", "");
    f.file("in/c.pdf", "first");
    f.file("in/c.pdf.part", "rest");
    assert!(b.settle().is_empty());
    assert!(f.names("out").is_empty());
    // Those that end go, each once. Even one from before there was a routine.
    std::fs::rename(from.join("early.pdf.crdownload"), from.join("early.pdf")).unwrap();
    std::fs::rename(from.join("a-part.pdf.part"), from.join("a-part.pdf")).unwrap();
    f.file("in/b.pdf", "whole");
    std::fs::remove_file(from.join("c.pdf.part")).unwrap();
    b.settle();
    assert_eq!(
        f.names("out"),
        ["a-part.pdf", "b.pdf", "c.pdf", "early.pdf"]
    );
}
#[::core::prelude::v1::test]
fn a_file_that_grows_or_is_open_for_writing_waits() {
    use std::io::Write;
    let f = Folder::new("grows");
    let (from, to) = (f.dir("in"), f.dir("out"));
    let mut b = Bench::new(&[("*.mov", &from, &to)]);
    for n in 1..8 {
        f.file("in/long.mov", &"x".repeat(n));
        assert!(b.pass(3).is_none(), "{n}");
    }
    let mut open = std::fs::File::create(from.join("open.mov")).unwrap();
    open.write_all(b"all of it").unwrap();
    b.settle();
    assert_eq!(f.names("out"), ["long.mov"]);
    drop(open);
    // An app that another test starts has it too, until it really begins.
    let closed = || {
        std::thread::sleep(Duration::from_millis(10));
        !platform::writers::is_written(&from.join("open.mov"))
    };
    assert!((0..500).any(|_| closed()));
    b.settle();
    assert_eq!(f.names("out"), ["long.mov", "open.mov"]);
}
#[::core::prelude::v1::test]
fn nothing_is_ever_replaced() {
    let f = Folder::new("replace");
    let (from, to) = (f.dir("in"), f.dir("out"));
    f.file("out/a.pdf", "theirs");
    let mut b = Bench::new(&[("*.pdf", &from, &to)]);
    f.file("in/a.pdf", "mine");
    let out = b.settle();
    assert!(out[0].ask.is_none() && out[0].errors.is_empty());
    assert_eq!(f.read("out/a.pdf").as_deref(), Some("theirs"));
    assert_eq!(f.names("out").len(), 2);
    let new = &b.saved.list[0].done[0].path;
    assert_eq!(std::fs::read_to_string(new).unwrap(), "mine");
    assert!(told(&Errand(vec![(1, from.join("a.pdf"))]), &out[0]).is_some());
}
#[::core::prelude::v1::test]
fn a_file_that_became_another_one_is_left_and_said() {
    let f = Folder::new("another");
    let (from, to) = (f.dir("in"), f.dir("out"));
    let mut b = Bench::new(&[("*.pdf", &from, &to)]);
    f.file("in/a.pdf", "mine");
    let ready: Vec<_> = (0..4).flat_map(|_| b.ready(3)).collect();
    let work = errand(&ready, |_| Some(to.clone())).unwrap();
    std::fs::rename(from.join("a.pdf"), from.join("b.txt")).unwrap();
    f.file("in/a.pdf", "someone else's");
    let out = b.run(work, false);
    assert_eq!((out.moved.len(), out.errors.len()), (0, 1));
    assert!(f.names("out").is_empty());
    b.saved.did(&Errand::new(&ready), &out);
    assert!(b.saved.list[0].done[0].error.is_some());
}
#[::core::prelude::v1::test]
fn routines_that_point_at_each_other_don_t_play_ball() {
    let f = Folder::new("ball");
    let (one, two) = (f.dir("one"), f.dir("two"));
    let mut b = Bench::new(&[("*.pdf", &one, &two), ("*.pdf", &two, &one)]);
    f.file("one/a.pdf", "a");
    assert_eq!(b.settle().len(), 1);
    assert_eq!((f.names("one").len(), f.names("two").len()), (0, 1));
    // The next one of that name is a file like any other.
    f.file("one/a.pdf", "another");
    assert_eq!(b.settle().len(), 1);
    assert_eq!((f.names("one").len(), f.names("two").len()), (0, 2));
}
#[::core::prelude::v1::test]
fn a_folder_does_not_send_files_to_itself() {
    let f = Folder::new("itself");
    let from = f.dir("in");
    // The same folder by another name, which no one sees from the path.
    let link = f.0.join("link");
    std::os::unix::fs::symlink(&from, &link).unwrap();
    for to in [&from, &link] {
        let mut b = Bench::new(&[("*", &from, to)]);
        let (_, rules) = b.all().rules(&from);
        let round = look(&from, None, &rules, None, b.now);
        assert_eq!(round.trouble, [(1, Trouble::Same)]);
        f.file("in/a", "a");
        assert!(b.settle().is_empty());
        assert_eq!((f.names("in").len(), b.held.len()), (1, 1));
        std::fs::remove_file(from.join("a")).unwrap();
    }
}
#[::core::prelude::v1::test]
fn a_missing_folder_pauses_and_is_never_made() {
    let f = Folder::new("missing");
    let from = f.dir("in");
    let to = f.0.join("gone");
    let rule = |to: &Path| Rule {
        id: 7,
        pattern: Pattern::new("*"),
        to: to.into(),
        known: None,
    };
    let look = |from: &Path, to: &Path| look(from, None, &[rule(to)], None, Instant::now());
    assert_eq!(look(&from, &to).trouble, [(7, Trouble::NoTarget)]);
    assert_eq!(look(&to, &from).trouble, [(7, Trouble::NoSource)]);
    let disk = Path::new("/Volumes/Found has no such disk/Invoices");
    let gone = Trouble::NoDisk("Found has no such disk".into());
    assert_eq!(look(&from, disk).trouble, [(7, gone.clone())]);
    assert_eq!(look(disk, &from).trouble, [(7, gone)]);
    assert!(!to.exists() && !disk.exists());
    // Even if it goes away in the last moment.
    let file = f.file("in/a.pdf", "a");
    let ready = Ready {
        routine: 7,
        id: found_core::sys::Identity::read(&file).unwrap(),
        path: file,
    };
    let work = errand(&[ready], |_| Some(to.clone())).unwrap();
    let out = operations::execute(work, false, &async_channel::bounded(1).0);
    assert_eq!((out.moved.len(), out.errors.len()), (0, 1));
    assert!(!to.exists() && f.names("in") == ["a.pdf"]);
}
#[::core::prelude::v1::test]
fn a_folder_that_comes_back_begins_again() {
    let f = Folder::new("back");
    let (from, to) = (f.dir("in"), f.dir("out"));
    let mut b = Bench::new(&[("*.pdf", &from, &to)]);
    std::fs::remove_dir(&from).unwrap();
    assert!(b.settle().is_empty());
    f.dir("in");
    f.file("in/a.pdf", "came with it");
    assert!(b.settle().is_empty());
    f.file("in/b.pdf", "came after it");
    assert_eq!(b.settle().len(), 1);
    assert_eq!(f.names("in"), ["a.pdf"]);
}
#[::core::prelude::v1::test]
fn routines_follow_their_folders() {
    let f = Folder::new("follow");
    let (from, to) = (f.dir("in"), f.dir("papers/out"));
    let mut b = Bench::new(&[("*.pdf", &from, &to)]);
    // Renamed in Found, which says so.
    std::fs::rename(f.0.join("papers"), f.0.join("archive")).unwrap();
    let went = vec![(f.0.join("papers"), f.0.join("archive"))];
    b.saved.moved(&Moves::new(&went, vec![]));
    assert_eq!(b.saved.list[0].to, f.0.join("archive/out"));
    f.file("in/a.pdf", "a");
    assert_eq!(b.settle().len(), 1);
    assert_eq!(f.names("archive/out"), ["a.pdf"]);
    // Renamed by another app, which doesn't.
    let now = f.0.join("archive/out");
    let (known, moved) = (identity::of(&now), f.0.join("elsewhere"));
    std::fs::rename(&now, &moved).unwrap();
    let rule = Rule {
        id: 1,
        pattern: Pattern::new("*.pdf"),
        to: now.clone(),
        known,
    };
    let round = look(&from, None, &[rule], None, b.now);
    assert_eq!(round.moved, [(now, moved)]);
    assert!(round.trouble.is_empty());
}
#[::core::prelude::v1::test]
fn hidden_files_and_folders_are_ignored() {
    let f = Folder::new("hidden");
    let (from, to) = (f.dir("in"), f.dir("out"));
    let mut b = Bench::new(&[("*", &from, &to)]);
    f.file("in/.secret", "a");
    f.file("in/.DS_Store", "a");
    f.dir("in/folder");
    std::os::unix::fs::symlink(&to, from.join("link")).unwrap();
    assert!(b.settle().is_empty());
    assert!(there(&from, &Pattern::new("*")).unwrap().is_empty());
}
#[::core::prelude::v1::test]
fn what_was_undone_stays() {
    let f = Folder::new("undone");
    let (from, to) = (f.dir("in"), f.dir("out"));
    let mut b = Bench::new(&[("*.pdf", &from, &to)]);
    f.file("in/a.pdf", "a");
    let out = b.settle().remove(0);
    let back = b.run(out.inverse.unwrap(), true);
    assert_eq!(back.moved.len(), 1);
    b.saved.retrace(&back.moved, true);
    assert!(b.saved.list[0].done[0].undone);
    assert!(b.settle().is_empty());
    assert_eq!(f.names("in"), ["a.pdf"]);
    // Redone, undone again and saved again: still nothing for a routine.
    let again = b.run(back.inverse.unwrap(), false);
    b.saved.retrace(&again.moved, false);
    assert!(!b.saved.list[0].done[0].undone);
    b.run(again.inverse.unwrap(), true);
    f.file("in/a.pdf", "changed");
    assert!(b.settle().is_empty());
    // Not even if it had been looked at in between, and the name was taken.
    f.file("in/b.pdf", "b");
    let out = b.settle().remove(0);
    b.pass(1);
    f.file("in/b.pdf", "");
    b.run(out.inverse.unwrap(), true);
    assert!(b.settle().is_empty());
}
#[::core::prelude::v1::test]
fn what_someone_takes_back_by_hand_stays_and_the_rest_arrives() {
    let (a, b, c) = (Path::new("/a"), Path::new("/b"), Path::new("/c"));
    let back = |from: &Path, to: &Path| from == b && to == a;
    let bring = |from: &Path| moving(vec![(from.join("1.pdf"), a.join("1.pdf"))]);
    assert!(arrivals::stays(&bring(b), true, back));
    assert!(!arrivals::stays(&bring(c), true, back));
    assert!(arrivals::stays(&bring(c), false, back));
    let twice = vec![(a.join("1.pdf"), a.join("1.pdf"))];
    let twice = Work::Transfer(Action::Copy, twice, Some(Conflict::KeepBoth));
    assert!(arrivals::stays(&twice, true, back));
}
#[::core::prelude::v1::test]
fn a_folder_is_watched_once_and_a_file_given_out_once() {
    let f = Folder::new("once");
    let (from, to) = (f.dir("in"), f.dir("out"));
    let mut b = Bench::new(&[("*.pdf", &from, &to), ("invoice-*", &from, &to)]);
    assert_eq!(b.all().sources().len(), 1);
    f.file("in/invoice-1.pdf", "a");
    let ready: Vec<_> = (0..6).flat_map(|_| b.ready(3)).collect();
    // Both want it. The first one gets it.
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].routine, 1);
    b.saved.list[0].off = true;
    b.saved.list[1].off = true;
    assert!(b.all().sources().is_empty());
}

#[::core::prelude::v1::test]
fn one_that_is_off_moves_nothing() {
    let f = Folder::new("off");
    let (from, to) = (f.dir("in"), f.dir("out"));
    let mut b = Bench::new(&[("*.pdf", &from, &to)]);
    f.file("in/a.pdf", "a");
    let mut ready: Vec<_> = (0..4).flat_map(|_| b.ready(3)).collect();
    assert_eq!(ready.len(), 1);
    // Turned off in the last moment, with the file already found.
    b.saved.list[0].off = true;
    b.all().keep_wanted(&mut ready);
    assert!(ready.is_empty());
    f.file("in/b.pdf", "b");
    assert!(b.settle().is_empty());
    // On again, it leaves alone what came in between.
    b.desks.clear();
    b.saved.list[0].off = false;
    assert!(b.settle().is_empty());
    assert_eq!(f.names("in"), ["a.pdf", "b.pdf"]);
    f.file("in/c.pdf", "c");
    assert_eq!(b.settle().len(), 1);
    assert_eq!(f.names("out"), ["c.pdf"]);
}
#[::core::prelude::v1::test]
fn an_offer_alone_looks_after_no_folder() {
    let (from, to) = (Path::new("/in"), Path::new("/out"));
    let mut all = Routines::default();
    for n in ["invoice-1.pdf", "invoice-2.pdf", "invoice-3.pdf"] {
        hand(&mut all.saved, from, to, &[n])
    }
    all.offer = Some(Offer {
        what: all.saved.suggest(|_, _| Some(0)).unwrap(),
        window: WeakEntity::new_invalid(),
        number: 0,
    });
    assert!(all.list().is_empty() && all.sources().is_empty());
    all.refuse(false);
    assert!(all.list().is_empty() && all.sources().is_empty());
}

fn hand(saved: &mut Saved, from: &Path, to: &Path, names: &[&str]) {
    saved.moves.add(Move {
        at: now(),
        from: from.into(),
        to: to.into(),
        names: names.iter().map(|n| n.to_string()).collect(),
    })
}
#[::core::prelude::v1::test]
fn a_pattern_that_would_take_what_was_left_is_not_offered() {
    let f = Folder::new("left");
    let (from, to) = (f.dir("in"), f.dir("out"));
    let mut saved = Saved::default();
    for n in ["invoice-1.pdf", "invoice-2.pdf", "invoice-3.pdf"] {
        hand(&mut saved, &from, &to, &[n])
    }
    let there = |dir: &Path, p: &Pattern| Some(there(dir, p).ok()?.len());
    // Other files there have nothing to do with it.
    (0..9).for_each(|n| drop(f.file(&format!("in/manual {n}.pdf"), "a")));
    let what = saved.suggest(there).unwrap();
    assert_eq!(what.pattern, "invoice-*.pdf");
    assert!(question(&what).contains("invoice-*.pdf"));
    (0..9).for_each(|n| drop(f.file(&format!("in/invoice-0{n}.pdf"), "a")));
    assert_eq!(saved.suggest(there), None);
}
#[::core::prelude::v1::test]
fn what_was_answered_is_not_asked_again() {
    let (from, to) = (Path::new("/in"), Path::new("/out"));
    let mut all = Routines::default();
    let offer = |all: &mut Routines| {
        for n in ["invoice-1.pdf", "invoice-2.pdf", "invoice-3.pdf"] {
            if !all.saved.is_settled(from, to, n) {
                hand(&mut all.saved, from, to, &[n])
            }
        }
        let what = all.saved.suggest(|_, _| Some(0))?;
        all.offer = Some(Offer {
            what,
            window: WeakEntity::new_invalid(),
            number: 0,
        });
        Some(())
    };
    assert!(offer(&mut all).is_some());
    all.refuse(false);
    assert!(all.offer.is_none() && all.saved.moves.0.is_empty());
    assert!(offer(&mut all).is_none());
    // After a while it can be asked again, unless it was never to be.
    all.saved.refused[0].until = Some(now() - 1);
    all.saved.prune();
    assert!(offer(&mut all).is_some());
    all.refuse(true);
    all.saved.prune();
    assert!(offer(&mut all).is_none());
    // A routine for them says the same.
    all.saved.refused.clear();
    all.add("*.pdf".into(), from.into(), to.into());
    assert!(offer(&mut all).is_none());
}
#[::core::prelude::v1::test]
fn a_routine_that_turns_another_around_is_not_offered() {
    let (from, to) = (Path::new("/in"), Path::new("/out"));
    let mut all = Routines::default();
    all.add("*.pdf".into(), to.into(), from.into());
    for n in ["invoice-1.pdf", "invoice-2.pdf", "invoice-3.pdf"] {
        hand(&mut all.saved, from, to, &[n])
    }
    assert_eq!(all.saved.suggest(|_, _| Some(0)), None);
}
#[::core::prelude::v1::test]
fn without_suggestions_nothing_is_remembered() {
    let mut all = Routines::default();
    hand(&mut all.saved, "/in".as_ref(), "/out".as_ref(), &["1.pdf"]);
    let refusal = |until| Refusal {
        from: "/in".into(),
        to: "/out".into(),
        pattern: "*.pdf".into(),
        until,
    };
    all.saved.refused = vec![refusal(None), refusal(Some(now() + 9))];
    all.silence(true);
    assert!(all.saved.moves.0.is_empty());
    // Only what someone never wants to be asked stays, for when it is on again.
    assert_eq!(all.saved.refused, [refusal(None)]);
}
#[::core::prelude::v1::test]
fn only_files_anyone_can_see_are_learned_from() {
    let f = Folder::new("learn");
    f.dir("out");
    f.dir("out/folder");
    f.file("out/a.pdf", "a");
    f.file("out/.hidden", "a");
    let pair = |n: &str| (f.0.join("in").join(n), f.0.join("out").join(n));
    let all = ["a.pdf", ".hidden", "folder", "taken back.pdf"].map(pair);
    let learned = files(all.into());
    assert_eq!(learned.len(), 1);
    assert_eq!(learned[0].names, ["a.pdf"]);
    let within = vec![(f.0.join("out/b.pdf"), f.0.join("out/a.pdf"))];
    assert!(files(within).is_empty());
}
#[::core::prelude::v1::test]
fn what_is_kept_is_little_and_reads_back() {
    let mut all = Routines::default();
    all.add("*.pdf".into(), "/in".into(), "/out".into());
    for n in 0..30 {
        let path = PathBuf::from(format!("/in/{n}.pdf"));
        let out = Outcome {
            moved: vec![(path.clone(), format!("/out/{n}.pdf").into())],
            ..Default::default()
        };
        all.saved.did(&Errand(vec![(1, path)]), &out);
    }
    let done = &all.saved.list[0].done;
    assert_eq!((done.len(), &*done[0].name), (DEEDS, "29.pdf"));
    all.saved.list[0].done[1].at = now() - AGE;
    all.saved.prune();
    assert_eq!(all.saved.list[0].done.len(), DEEDS - 1);
    let text = serde_json::to_vec(&all.saved).unwrap();
    assert_eq!(serde_json::from_slice::<Saved>(&text).unwrap(), all.saved);
    // From a version that knew less.
    assert_eq!(
        serde_json::from_str::<Saved>("{}").unwrap(),
        Saved::default()
    );
}
#[::core::prelude::v1::test]
fn renamed_known_file_stays_and_partial_sidecars_work_with_indexed_known() {
    let f = Folder::new("known-index");
    let (from, to) = (f.dir("in"), f.dir("out"));
    f.file("in/original.pdf", "kept");
    let mut b = Bench::new(&[("*.pdf", &from, &to)]);
    // Renaming a known file keeps its inode, so it still stays.
    std::fs::rename(from.join("original.pdf"), from.join("renamed.pdf")).unwrap();
    assert!(b.settle().is_empty());
    assert_eq!(f.names("in"), ["renamed.pdf"]);
    // A partial sidecar (even as a directory) holds back the matching file.
    f.file("in/waiting.pdf", "data");
    f.dir("in/waiting.pdf.PART");
    assert!(b.settle().is_empty());
    std::fs::remove_dir(from.join("waiting.pdf.PART")).unwrap();
    assert_eq!(b.settle().len(), 1);
    assert_eq!(f.names("out"), ["waiting.pdf"]);
}
#[::core::prelude::v1::test]
fn complete_names_and_count_up_to_skip_incomplete_and_stop_early() {
    let f = Folder::new("count-up-to");
    let dir = f.dir("in");
    f.file("in/doc-1.pdf", "a");
    f.file("in/doc-2.pdf", "a");
    f.file("in/doc-10.pdf", "a");
    f.file("in/doc-empty.pdf", "");
    f.file("in/doc-dl.pdf", "half");
    f.file("in/doc-dl.pdf.crdownload", "half");
    f.file("in/.doc-hidden.pdf", "hidden");
    let sorted = arrivals::complete_names(&dir).unwrap();
    assert_eq!(sorted, ["doc-1.pdf", "doc-2.pdf", "doc-10.pdf"]);
    let pat = Pattern::new("doc-*.pdf");
    assert_eq!(arrivals::count_up_to(&sorted, &pat, 1), 2);
    assert_eq!(arrivals::count_up_to(&sorted, &pat, 5), 3);
}
#[::core::prelude::v1::test]
fn saved_mutators_report_whether_anything_changed() {
    let mut all = Routines::default();
    all.add("*.pdf".into(), "/a/in".into(), "/a/out".into());
    let unrelated = Moves::new(&vec![("/z/one".into(), "/z/two".into())], vec![]);
    assert!(!all.saved.moved(&unrelated));
    let related = Moves::new(&vec![("/a".into(), "/b".into())], vec![]);
    assert!(all.saved.moved(&related));
    assert_eq!(all.saved.list[0].from, Path::new("/b/in"));
    assert!(!all.saved.prune());
    assert!(!all.saved.retrace(&vec![("/z/1".into(), "/z/2".into())], true));
}
