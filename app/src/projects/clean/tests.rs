//! Only with throwaway repositories in a temporary folder. A folder on this
//! disk stands in for GitHub, and another one for the Trash.
use super::keep::Stage;
use super::look::{local, whole_look};
use super::*;
use flow::{Case, News, is_due, judge};
use git::{command, output};
use std::os::unix::fs::PermissionsExt;

const FILES: &[&str] = &["protocol.file.allow=always"];

pub(super) struct Lab(pub PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub(super) fn run(root: &Path, args: &[&str]) -> String {
    let mut cmd = command(root);
    cmd.args(["-c", "protocol.file.allow=always"]).args(args);
    String::from_utf8(output(&mut cmd).unwrap())
        .unwrap()
        .trim()
        .to_owned()
}
fn set_up(root: &Path) {
    run(root, &["config", "user.email", "test@example.invalid"]);
    run(root, &["config", "user.name", "Test"]);
    run(root, &["config", "commit.gpgsign", "false"]);
    run(root, &["config", "core.hooksPath", "/dev/null"]);
}
pub(super) fn commit(root: &Path, file: &str, text: &str) {
    fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
    fs::write(root.join(file), text).unwrap();
    run(root, &["add", "-f", "--", file]);
    run(root, &["commit", "-q", "-m", file]);
}
/// A Trash of its own, beside the repository's folder.
fn bin(path: &Path) -> Result<Option<PathBuf>, String> {
    let lab = path.ancestors().find(|p| p.join("bin").is_dir()).unwrap();
    let to = lab.join("bin").join(path.file_name().unwrap());
    fs::rename(path, &to).map_err(|e| e.to_string())?;
    Ok(Some(to))
}
impl Lab {
    pub fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("found clean {} {n}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let lab = Self(dir.canonicalize().unwrap());
        for part in ["hub", "bin", "work"] {
            fs::create_dir(lab.0.join(part)).unwrap()
        }
        lab
    }
    pub fn world(&self) -> World {
        World {
            store: self.0.join("store"),
            others: vec![],
            alternates: None,
            places: vec![],
            // Everything in this folder counts as GitHub.
            github: |_, url| Path::new(url).parent().is_some_and(|p| p.ends_with("hub")),
            trash: bin,
            free: Arc::new(|_| Ok(())),
            extra: FILES,
            patience: Duration::from_secs(20),
        }
    }
    /// A repository on "GitHub" with a few commits, and a clone of it.
    pub fn cloned(&self, name: &str) -> PathBuf {
        let seed = self.0.join(format!("seed-{name}"));
        fs::create_dir(&seed).unwrap();
        run(&seed, &["init", "-q", "-b", "main"]);
        set_up(&seed);
        commit(
            &seed,
            ".gitignore",
            ".env\n*.sqlite\nnode_modules/\ntarget/\nlocal/\n",
        );
        commit(&seed, "Cargo.toml", "[package]\n");
        commit(&seed, "src/main.rs", "fn main() {}\n");
        let hub = self.0.join("hub").join(name);
        run(
            &seed,
            &["clone", "-q", "--bare", ".", hub.to_str().unwrap()],
        );
        self.clone(name, name)
    }
    fn clone(&self, name: &str, to: &str) -> PathBuf {
        let root = self.0.join("work").join(to);
        let hub = self.0.join("hub").join(name);
        run(
            &self.0,
            &["clone", "-q", hub.to_str().unwrap(), root.to_str().unwrap()],
        );
        set_up(&root);
        root
    }
    fn clean(&self, root: &Path) -> Result<Record, Skip> {
        self.clean_as(root, Mode::BackedUp, false)
    }
    fn clean_as(&self, root: &Path, mode: Mode, direct: bool) -> Result<Record, Skip> {
        let rule = Rule {
            days: Some(1),
            mode,
            direct,
        };
        keep::clean(
            root,
            &root.join(".git"),
            "repo".into(),
            9,
            rule,
            &self.world(),
        )
    }
    fn why(&self, root: &Path) -> Skip {
        let before = tree(root);
        let why = self.clean(root).unwrap_err();
        // Whatever the reason, nothing changed and nothing is left behind.
        assert_eq!(tree(root), before);
        assert_eq!(keep::recover(&self.world().store).len(), 0);
        why
    }
}
/// Every file with what is in it.
pub(super) fn tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut all = vec![];
    let mut queue = vec![root.to_owned()];
    while let Some(dir) = queue.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                queue.push(path)
            } else {
                let text = fs::read(&path).unwrap_or_default();
                all.push((path.strip_prefix(root).unwrap().to_owned(), text))
            }
        }
    }
    all.sort();
    all
}

#[::core::prelude::v1::test]
fn comes_back_as_it_was_with_what_was_only_here() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    commit(&root, "feature", "one");
    run(&root, &["switch", "-q", "-c", "work/two"]);
    commit(&root, "feature", "two");
    run(&root, &["tag", "local"]);
    run(&root, &["push", "-q", "-u", "origin", "main", "work/two"]);
    let head = run(&root, &["rev-parse", "HEAD"]);
    fs::write(root.join(".env"), "SECRET=1").unwrap();
    fs::set_permissions(root.join(".env"), fs::Permissions::from_mode(0o600)).unwrap();
    fs::create_dir_all(root.join("local/empty")).unwrap();
    fs::write(root.join("local/data.sqlite"), [0u8, 1, 2]).unwrap();
    std::os::unix::fs::symlink("data.sqlite", root.join("local/link")).unwrap();
    fs::create_dir_all(root.join("node_modules/x")).unwrap();
    fs::write(root.join("node_modules/x/index.js"), "x").unwrap();
    fs::create_dir_all(root.join("target/debug")).unwrap();
    fs::write(root.join("target/debug/app"), "x").unwrap();
    fs::write(root.join("target/dev.sqlite"), "mine").unwrap();
    fs::write(root.join(".git/hooks/pre-commit"), "#!/bin/sh\n").unwrap();
    run(&root, &["config", "found.test", "kept"]);

    let mut record = lab.clean(&root).unwrap();
    assert!(!root.exists());
    assert_eq!(record.stage, Stage::Gone);
    assert!(record.is_in_trash());
    let keep: Vec<_> = record.keep.iter().map(|p| p.to_str().unwrap()).collect();
    assert_eq!(
        keep,
        [
            ".env",
            "local/data.sqlite",
            "local/empty",
            "local/link",
            "target/dev.sqlite"
        ]
    );
    // It is all on the disk: the next start knows as much.
    let again = keep::recover(&lab.world().store);
    assert_eq!(again.len(), 1);
    assert_eq!(
        (&again[0].root, &again[0].branch),
        (&root, &Some("work/two".into()))
    );

    assert_eq!(record.restore(&lab.world()).unwrap(), Vec::<String>::new());
    assert_eq!(run(&root, &["rev-parse", "HEAD"]), head);
    assert_eq!(run(&root, &["branch", "--show-current"]), "work/two");
    assert_eq!(
        run(&root, &["rev-parse", "main@{upstream}"]),
        run(&root, &["rev-parse", "main"])
    );
    assert_eq!(run(&root, &["rev-parse", "local"]), head);
    assert_eq!(run(&root, &["config", "found.test"]), "kept");
    assert_eq!(run(&root, &["status", "--porcelain"]), "");
    assert_eq!(fs::read_to_string(root.join(".env")).unwrap(), "SECRET=1");
    let rights = root.join(".env").metadata().unwrap().permissions().mode();
    assert_eq!(rights & 0o777, 0o600);
    assert_eq!(fs::read(root.join("local/data.sqlite")).unwrap(), [0, 1, 2]);
    assert_eq!(
        fs::read_link(root.join("local/link")).unwrap(),
        Path::new("data.sqlite")
    );
    assert!(root.join("local/empty").is_dir());
    assert_eq!(
        fs::read_to_string(root.join("target/dev.sqlite")).unwrap(),
        "mine"
    );
    assert!(root.join(".git/hooks/pre-commit").is_file());
    assert!(!root.join("node_modules").exists());
    assert!(!root.join("target/debug").exists());
    assert_eq!(keep::recover(&lab.world().store).len(), 0);
    // Nothing is left beside it either.
    assert_eq!(fs::read_dir(lab.0.join("work")).unwrap().count(), 1);
    // And it can go again.
    fs::remove_dir_all(lab.0.join("bin/app")).unwrap();
    lab.clean(&root).unwrap();
}

#[::core::prelude::v1::test]
fn stays_with_anything_that_is_only_here() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    let main = root.join("src/main.rs");
    let before = fs::read_to_string(&main).unwrap();

    fs::write(&main, "changed").unwrap();
    assert_eq!(lab.why(&root), Skip::Changed(1));
    run(&root, &["add", "."]);
    assert_eq!(lab.why(&root), Skip::Changed(1));
    run(&root, &["stash", "-q"]);
    assert_eq!(lab.why(&root), Skip::Stashes(1));
    run(&root, &["stash", "drop", "-q"]);

    fs::write(root.join("new"), "x").unwrap();
    // Even if Git was told not to mention them.
    run(&root, &["config", "status.showUntrackedFiles", "no"]);
    assert_eq!(lab.why(&root), Skip::Untracked(1));
    fs::remove_file(root.join("new")).unwrap();

    run(
        &root,
        &["update-index", "--assume-unchanged", "src/main.rs"],
    );
    fs::write(&main, "changed").unwrap();
    assert_eq!(lab.why(&root), Skip::Hidden("src/main.rs".into()));
    run(
        &root,
        &["update-index", "--no-assume-unchanged", "src/main.rs"],
    );
    run(&root, &["update-index", "--skip-worktree", "src/main.rs"]);
    assert_eq!(lab.why(&root), Skip::Hidden("src/main.rs".into()));
    run(
        &root,
        &["update-index", "--no-skip-worktree", "src/main.rs"],
    );
    fs::write(&main, before).unwrap();

    fs::write(root.join(".git/MERGE_HEAD"), "").unwrap();
    assert_eq!(lab.why(&root), Skip::Unfinished("Merge"));
    fs::remove_file(root.join(".git/MERGE_HEAD")).unwrap();
    fs::write(root.join(".git/index.lock"), "").unwrap();
    assert_eq!(lab.why(&root), Skip::Locked);
    fs::remove_file(root.join(".git/index.lock")).unwrap();

    // A branch that is not the one in use.
    run(&root, &["switch", "-q", "-c", "side"]);
    commit(&root, "a", "1");
    commit(&root, "a", "2");
    run(&root, &["switch", "-q", "main"]);
    assert_eq!(lab.why(&root), Skip::Unsaved("side".into(), 2));
    // Only a tag still has them.
    run(&root, &["tag", "old", "side"]);
    run(&root, &["branch", "-q", "-D", "side"]);
    assert_eq!(lab.why(&root), Skip::Unsaved("old".into(), 2));
    // Only the place it is at.
    run(&root, &["switch", "-q", "--detach", "old"]);
    run(&root, &["tag", "-d", "old"]);
    assert_eq!(lab.why(&root), Skip::Unsaved("HEAD".into(), 2));
    run(&root, &["switch", "-q", "main"]);
    // Words on a tag are on no commit.
    run(&root, &["tag", "-a", "-m", "notes", "v1"]);
    assert_eq!(lab.why(&root), Skip::Unsaved("v1".into(), 1));
    run(&root, &["push", "-q", "origin", "v1"]);

    fs::write(root.join(".git/info/attributes"), "*.bin filter=lfs\n").unwrap();
    assert_eq!(lab.why(&root), Skip::Filters);
    fs::remove_file(root.join(".git/info/attributes")).unwrap();
    lab.clean(&root).unwrap();
}

#[::core::prelude::v1::test]
fn believes_github_and_not_what_was_fetched_from_it() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    let hub = lab.0.join("hub/app");
    commit(&root, "a", "1");
    run(&root, &["push", "-q"]);
    // Someone threw the last commit away over there. Here it still says that
    // everything was pushed.
    run(&hub, &["update-ref", "refs/heads/main", "main~1"]);
    assert_eq!(
        run(&root, &["rev-list", "--count", "@{upstream}..HEAD"]),
        "0"
    );
    assert_eq!(lab.why(&root), Skip::Unsaved("main".into(), 1));
    run(&root, &["push", "-q"]);
    // And when others went on from it, the commits are there without this Mac
    // knowing the newest ones. That is found out without changing a thing.
    let other = lab.clone("app", "other");
    commit(&other, "b", "2");
    run(&other, &["push", "-q"]);
    let fetched = run(&root, &["rev-parse", "origin/main"]);
    let before = tree(&root);
    whole_look(&root, &root.join(".git"), Mode::BackedUp, &lab.world()).unwrap();
    assert_eq!(tree(&root), before);
    assert_eq!(run(&root, &["rev-parse", "origin/main"]), fetched);
    // Rewritten over there: what is here is on no branch of it.
    run(&other, &["commit", "-q", "--amend", "-m", "again"]);
    run(&other, &["push", "-q", "--force"]);
    lab.clean(&root).unwrap();
}

#[::core::prelude::v1::test]
fn a_branch_that_was_merged_and_deleted_is_safe_with_its_request() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    run(&root, &["switch", "-q", "-c", "fix"]);
    commit(&root, "a", "1");
    let sha = run(&root, &["rev-parse", "HEAD"]);
    run(&root, &["push", "-q", "origin", "HEAD:refs/pull/7/head"]);
    let mut record = lab.clean(&root).unwrap();
    assert!(record.restore(&lab.world()).unwrap().is_empty());
    assert_eq!(run(&root, &["rev-parse", "fix"]), sha);
}

#[::core::prelude::v1::test]
fn no_answer_means_no() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    let hub = lab.0.join("hub/app");
    fs::rename(&hub, lab.0.join("away")).unwrap();
    let why = lab.why(&root);
    assert!(matches!(why, Skip::Unreachable(_)), "{why:?}");
    fs::rename(lab.0.join("away"), &hub).unwrap();

    // One that never answers.
    let deaf = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/hub/app", deaf.local_addr().unwrap());
    run(&root, &["remote", "set-url", "origin", &url]);
    let mut world = lab.world();
    world.patience = Duration::from_millis(300);
    let start = Instant::now();
    let why = whole_look(&root, &root.join(".git"), Mode::BackedUp, &world).unwrap_err();
    assert!(matches!(why, Skip::Unreachable(_)), "{why:?}");
    assert!(start.elapsed() < Duration::from_secs(30));

    run(&root, &["remote", "rename", "origin", "other"]);
    let elsewhere = lab.0.join("elsewhere");
    run(
        &root,
        &["remote", "set-url", "other", elsewhere.to_str().unwrap()],
    );
    assert_eq!(lab.why(&root), Skip::NotGitHub);
    run(&root, &["remote", "remove", "other"]);
    assert_eq!(lab.why(&root), Skip::NoRemote);
    let empty = lab.0.join("work/empty");
    fs::create_dir(&empty).unwrap();
    run(&empty, &["init", "-q"]);
    assert_eq!(lab.why(&empty), Skip::NoCommits);
}

#[::core::prelude::v1::test]
fn stays_while_somebody_needs_the_folder() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    let id = root.join(".git");
    let everything = |world: &World| whole_look(&root, &id, Mode::Everything, world).map(drop);

    let linked = lab.0.join("linked");
    git::add(&root, "second", Some("HEAD"), &linked).unwrap();
    assert_eq!(everything(&lab.world()), Err(Skip::Worktrees(1)));
    // It counts although its disk is not there.
    fs::rename(&linked, lab.0.join("away")).unwrap();
    assert_eq!(everything(&lab.world()), Err(Skip::Worktrees(1)));
    fs::rename(lab.0.join("away"), &linked).unwrap();
    git::remove(&linked, &id).unwrap();
    run(&root, &["branch", "-q", "-D", "second"]);

    let mut child = std::process::Command::new("/bin/sleep")
        .arg("60")
        .current_dir(root.join("src"))
        .spawn()
        .unwrap();
    assert_eq!(everything(&lab.world()), Err(Skip::Using("sleep".into())));
    child.kill().unwrap();
    child.wait().unwrap();
    let open = fs::File::open(root.join("Cargo.toml")).unwrap();
    let mut child = std::process::Command::new("/bin/sleep")
        .arg("60")
        .stdin(open)
        .spawn()
        .unwrap();
    assert_eq!(everything(&lab.world()), Err(Skip::Using("sleep".into())));
    child.kill().unwrap();
    child.wait().unwrap();
    let mut child = std::process::Command::new("/usr/bin/tail")
        .args(["-f", "/dev/null"])
        .arg(root.join("not there"))
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert_eq!(everything(&lab.world()), Err(Skip::Using("tail".into())));
    child.kill().unwrap();
    child.wait().unwrap();

    for why in [Skip::Open, Skip::Working] {
        let mut world = lab.world();
        let says = why.clone();
        world.free = Arc::new(move |_| Err(says.clone()));
        assert_eq!(everything(&world), Err(why));
    }
    let nested = root.join("local/other");
    fs::create_dir_all(nested.join(".git")).unwrap();
    assert_eq!(
        everything(&lab.world()),
        Err(Skip::Nested("local/other".into()))
    );
    fs::remove_dir_all(root.join("local")).unwrap();

    let borrower = lab.0.join("work/borrower");
    run(
        &lab.0,
        &[
            "clone",
            "-q",
            "--shared",
            root.to_str().unwrap(),
            borrower.to_str().unwrap(),
        ],
    );
    let mut world = lab.world();
    world.others = vec![root.clone(), borrower.clone()];
    assert_eq!(everything(&world), Err(Skip::Lent(borrower)));

    let mut world = lab.world();
    world.places = vec![root.clone()];
    assert_eq!(everything(&world), Ok(()));
    world.places = vec![root.join("src")];
    assert_eq!(everything(&world), Err(Skip::Protected));
    world = lab.world();
    world.store = root.join("store");
    assert_eq!(everything(&world), Err(Skip::Protected));

    // Not the repository someone meant, or not a plain one.
    let other = whole_look(&root, &lab.0, Mode::Everything, &lab.world());
    assert_eq!(other.unwrap_err(), Skip::Odd);
    let link = lab.0.join("work/link");
    std::os::unix::fs::symlink(&root, &link).unwrap();
    let other = whole_look(&link, &id, Mode::Everything, &lab.world());
    assert_eq!(other.unwrap_err(), Skip::Odd);
}

#[::core::prelude::v1::test]
fn submodules_count_as_much_as_the_rest() {
    let lab = Lab::new();
    lab.cloned("part");
    let root = lab.cloned("app");
    let url = lab.0.join("hub/part");
    run(
        &root,
        &["submodule", "add", "-q", url.to_str().unwrap(), "libs/part"],
    );
    run(&root, &["commit", "-q", "-m", "part"]);
    run(&root, &["push", "-q"]);
    let part = root.join("libs/part");
    set_up(&part);
    let inside = |why| Skip::Module("libs/part".into(), Box::new(why));

    fs::write(part.join("new"), "x").unwrap();
    assert_eq!(lab.why(&root), inside(Skip::Untracked(1)));
    fs::remove_file(part.join("new")).unwrap();
    fs::write(part.join("Cargo.toml"), "x").unwrap();
    assert_eq!(lab.why(&root), inside(Skip::Changed(1)));
    run(&part, &["stash", "-q"]);
    assert_eq!(lab.why(&root), inside(Skip::Stashes(1)));
    run(&part, &["stash", "drop", "-q"]);
    run(&part, &["branch", "-q", "side"]);
    run(&part, &["switch", "-q", "side"]);
    commit(&part, "a", "1");
    run(&part, &["switch", "-q", "main"]);
    assert_eq!(lab.why(&root), inside(Skip::Unsaved("side".into(), 1)));
    run(&part, &["branch", "-q", "-D", "side"]);
    fs::write(part.join(".env"), "PART=1").unwrap();

    let mut record = lab.clean(&root).unwrap();
    assert_eq!(record.keep, [PathBuf::from("libs/part/.env")]);
    assert_eq!(record.restore(&lab.world()).unwrap(), Vec::<String>::new());
    assert!(part.join("src/main.rs").is_file());
    assert_eq!(fs::read_to_string(part.join(".env")).unwrap(), "PART=1");
    assert_eq!(run(&root, &["status", "--porcelain"]), "");

    // Taken out, its history is still here and maybe nowhere else.
    fs::remove_dir_all(lab.0.join("bin/app")).unwrap();
    run(&root, &["submodule", "deinit", "-q", "-f", "libs/part"]);
    assert_eq!(
        lab.why(&root),
        Skip::Module("libs/part".into(), Box::new(Skip::Odd))
    );
}

#[::core::prelude::v1::test]
fn everything_goes_to_the_trash_and_says_what_is_lost() {
    let lab = Lab::new();
    let root = lab.0.join("work/alone");
    fs::create_dir(&root).unwrap();
    run(&root, &["init", "-q", "-b", "main"]);
    set_up(&root);
    commit(&root, "a", "1");
    fs::write(root.join("new"), "x").unwrap();
    let look = whole_look(&root, &root.join(".git"), Mode::Everything, &lab.world()).unwrap();
    assert_eq!(look.risk, Some(Skip::Untracked(1)));
    let before = tree(&root);
    // Never past the Trash, whatever a file of settings may say.
    let rules = Rules {
        mode: Mode::Everything,
        direct: true,
        ..Default::default()
    };
    assert!(!rules.of(&root).direct);
    let mut record = lab.clean_as(&root, Mode::Everything, false).unwrap();
    assert!(!root.exists());
    assert!(!record.is_cloneable());
    assert!(record.restore(&lab.world()).is_err());
    assert!(record.is_in_trash());
    fs::create_dir(&root).unwrap();
    assert!(record.put_back().is_err());
    fs::remove_dir(&root).unwrap();
    record.put_back().unwrap();
    assert_eq!(tree(&root), before);
    assert!(keep::recover(&lab.world().store).is_empty());
}

#[::core::prelude::v1::test]
fn deleting_right_away_leaves_the_way_back() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    fs::write(root.join(".env"), "A=1").unwrap();
    // As Go leaves its modules.
    fs::create_dir_all(root.join("node_modules/x")).unwrap();
    fs::write(root.join("node_modules/x/y"), "").unwrap();
    fs::set_permissions(
        root.join("node_modules/x"),
        fs::Permissions::from_mode(0o500),
    )
    .unwrap();
    let mut record = lab.clean_as(&root, Mode::BackedUp, true).unwrap();
    assert_eq!(fs::read_dir(lab.0.join("work")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(lab.0.join("bin")).unwrap().count(), 0);
    assert!(record.trash.is_none());
    record.restore(&lab.world()).unwrap();
    assert_eq!(fs::read_to_string(root.join(".env")).unwrap(), "A=1");
}

#[::core::prelude::v1::test]
fn never_writes_over_what_is_in_its_place() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    fs::write(root.join(".env"), "A=1").unwrap();
    let mut record = lab.clean(&root).unwrap();
    fs::write(&root, "a file").unwrap();
    assert!(record.restore(&lab.world()).is_err());
    assert_eq!(fs::read_to_string(&root).unwrap(), "a file");
    fs::remove_file(&root).unwrap();
    // A link to nowhere is something too.
    std::os::unix::fs::symlink("/nowhere", &root).unwrap();
    assert!(record.restore(&lab.world()).is_err());
    fs::remove_file(&root).unwrap();

    // Without an answer everything stays ready for another try.
    let hub = lab.0.join("hub/app");
    fs::rename(&hub, lab.0.join("away")).unwrap();
    assert!(record.restore(&lab.world()).is_err());
    assert_eq!(fs::read_dir(lab.0.join("work")).unwrap().count(), 0);
    assert_eq!(keep::recover(&lab.world().store)[0].stage, Stage::Gone);
    fs::rename(lab.0.join("away"), &hub).unwrap();

    // The file is on GitHub by now. The one that was kept goes beside it.
    let other = lab.clone("app", "other");
    commit(&other, ".env", "THEIRS=1");
    run(&other, &["push", "-q", "--force"]);
    let head = run(&other, &["rev-parse", "HEAD"]);
    let mut raw: serde_json::Value =
        serde_json::from_slice(&fs::read(only(&lab.world().store).join("record.json")).unwrap())
            .unwrap();
    raw["refs"][0]["sha"] = head.clone().into();
    raw["head"] = head.into();
    fs::write(
        only(&lab.world().store).join("record.json"),
        raw.to_string(),
    )
    .unwrap();
    let mut record = keep::recover(&lab.world().store).remove(0);
    assert_eq!(record.restore(&lab.world()).unwrap(), [".env"]);
    assert_eq!(fs::read_to_string(root.join(".env")).unwrap(), "THEIRS=1");
    assert_eq!(fs::read_to_string(root.join(".env.kept")).unwrap(), "A=1");
}
fn only(dir: &Path) -> PathBuf {
    let mut all = fs::read_dir(dir).unwrap();
    let one = all.next().unwrap().unwrap().path();
    assert!(all.next().is_none());
    one
}
/// Write a record as it is in the middle of something.
fn at_stage(record: &Record, lab: &Lab, stage: &str, beside: Option<&Path>) {
    let file = only(&lab.world().store).join("record.json");
    let mut raw = serde_json::to_value(record).unwrap();
    raw["stage"] = stage.into();
    raw["beside"] = serde_json::to_value(beside).unwrap();
    raw["trash"] = serde_json::Value::Null;
    fs::write(file, raw.to_string()).unwrap();
}

#[::core::prelude::v1::test]
fn quitting_halfway_leaves_the_repository_or_the_way_back() {
    let lab = Lab::new();
    let store = lab.world().store;
    let root = lab.cloned("app");
    fs::write(root.join(".env"), "A=1").unwrap();
    let whole = tree(&root);
    let record = lab.clean(&root).unwrap();
    let trash = record.trash.clone().unwrap();
    let copy = lab.0.join("copy");
    std::process::Command::new("/bin/cp")
        .arg("-R")
        .arg(&store)
        .arg(&copy)
        .status()
        .unwrap();
    let reset = || {
        fs::remove_dir_all(&store).unwrap();
        std::process::Command::new("/bin/cp")
            .arg("-R")
            .arg(&copy)
            .arg(&store)
            .status()
            .unwrap();
    };

    // Before it went: the repository is whole, so there is nothing to tell.
    fs::rename(&trash, &root).unwrap();
    for stage in ["Keeping", "Removing"] {
        at_stage(&record, &lab, stage, None);
        assert!(keep::recover(&store).is_empty(), "{stage}");
        assert_eq!(tree(&root), whole);
        assert_eq!(fs::read_dir(&store).unwrap().count(), 0);
        reset()
    }
    // Set aside but not deleted yet: it goes back.
    let aside = root.with_file_name(".app.found-cleaning-x");
    fs::rename(&root, &aside).unwrap();
    at_stage(&record, &lab, "Removing", Some(&aside));
    assert!(keep::recover(&store).is_empty());
    assert_eq!(tree(&root), whole);
    reset();
    // Half deleted: the rest goes, and it can be cloned.
    fs::rename(&root, &aside).unwrap();
    fs::remove_dir_all(aside.join(".git")).unwrap();
    at_stage(&record, &lab, "Deleting", Some(&aside));
    let mut all = keep::recover(&store);
    assert!(!aside.exists() && all.len() == 1);
    assert_eq!(all[0].stage, Stage::Gone);
    all[0].restore(&lab.world()).unwrap();
    assert_eq!(fs::read_to_string(root.join(".env")).unwrap(), "A=1");
    // Another folder by that name is nobody's to delete.
    reset();
    fs::create_dir(&aside).unwrap();
    at_stage(&record, &lab, "Deleting", Some(&aside));
    assert_eq!(keep::recover(&store).len(), 1);
    assert!(aside.is_dir());
    // It went to the Trash, but there was no time to write that down. By now
    // there is another repository in its place.
    reset();
    at_stage(&record, &lab, "Removing", None);
    let all = keep::recover(&store);
    assert_eq!((all.len(), all[0].stage), (1, Stage::Gone));
    assert!(root.join(".git").is_dir());

    // Half cloned: that half goes, and the record stays.
    fs::rename(&root, lab.0.join("again")).unwrap();
    let key = name(&only(&store));
    let half = root.with_file_name(format!(".app.found-returning-{key}"));
    fs::create_dir_all(half.join(".git")).unwrap();
    at_stage(&record, &lab, "Returning", Some(&half));
    let mut all = keep::recover(&store);
    assert!(!half.exists() && all.len() == 1);
    all[0].restore(&lab.world()).unwrap();
    assert_eq!(
        tree(&root)
            .iter()
            .filter(|(p, _)| p == Path::new(".env"))
            .count(),
        1
    );
}

#[::core::prelude::v1::test]
fn what_changes_at_the_last_moment_stays() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    // Between the first look and the last one, someone writes a file.
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut world = lab.world();
    let file = root.join("src/late.rs");
    world.free = Arc::new(move |_| {
        if count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 1 {
            fs::write(&file, "late").unwrap()
        }
        Ok(())
    });
    let rule = Rule {
        days: Some(1),
        mode: Mode::BackedUp,
        direct: false,
    };
    let clean = |world: &World| {
        keep::clean(&root, &root.join(".git"), "app".into(), 0, rule, world).map(drop)
    };
    assert_eq!(clean(&world), Err(Skip::Untracked(1)));
    assert!(root.join("src/late.rs").is_file());
    assert!(keep::recover(&world.store).is_empty());
    fs::remove_file(root.join("src/late.rs")).unwrap();
    // macOS says no.
    let mut world = lab.world();
    world.trash = |_| Err("no".into());
    assert_eq!(clean(&world), Err(Skip::Doubt("no".into())));
    assert!(root.join(".git").is_dir());
    assert!(keep::recover(&world.store).is_empty());
}

#[::core::prelude::v1::test]
fn only_after_nobody_used_it_for_long_enough() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    let mut case = Case {
        id: root.join(".git"),
        root: root.clone(),
        title: "app".into(),
        rule: Rule {
            days: Some(30),
            mode: Mode::BackedUp,
            direct: false,
        },
        seen: 0,
    };
    // Cloned a moment ago.
    assert!(matches!(is_due(&case, &[]), Err(Skip::Recent(..))));
    let age = |root: &Path| {
        let all = std::process::Command::new("/usr/bin/find")
            .arg(root)
            .args([
                "-exec",
                "/usr/bin/touch",
                "-h",
                "-t",
                "202001010000",
                "{}",
                "+",
            ])
            .status();
        assert!(all.unwrap().success())
    };
    age(&root);
    // The folder itself arrived today, which counts: it may just have been
    // moved here, or taken out of the Trash.
    let made = look::last_use(&root, &[], 0).unwrap();
    assert!(now() - made < 60);
    // So the clock goes on instead.
    let later = |case: &Case, visits: &[(PathBuf, u64)], last: u64| {
        let used = look::last_use(&case.root, visits, case.seen).unwrap();
        assert_eq!(used, last.max(made));
    };
    let soon = now() + 1000;
    later(&case, &[(root.join("src"), soon)], soon);
    later(&case, &[(root.with_file_name("app-two"), soon)], 0);
    case.seen = soon;
    later(&case, &[], soon);
    case.seen = 0;
    let touch = |file: &str| {
        let file = root.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "x").unwrap();
        let time = std::time::UNIX_EPOCH + Duration::from_secs(soon);
        let times = fs::FileTimes::new().set_modified(time);
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_times(times)
            .unwrap()
    };
    // What a tool made says nothing about people.
    touch("node_modules/x/index.js");
    touch("target/debug/app");
    later(&case, &[], 0);
    touch(".git/logs/HEAD");
    later(&case, &[], soon);
    fs::remove_file(root.join(".git/logs/HEAD")).unwrap();
    touch("src/main.rs");
    later(&case, &[], soon);

    case.rule.days = None;
    assert_eq!(is_due(&case, &[]), Err(Skip::Never));
    let world = lab.world();
    assert_eq!(judge(&case, &[], false, &world), News::Stays(Skip::Never));
    // By hand it is only a question of what is in it.
    assert_eq!(
        judge(&case, &[], true, &world),
        News::Stays(Skip::Changed(1))
    );
    run(&root, &["restore", "."]);
    fs::write(root.join(".env"), "12345").unwrap();
    let News::Fits(fit) = judge(&case, &[], true, &world) else {
        panic!()
    };
    assert_eq!(
        (fit.keep, fit.kept, fit.risk),
        (vec![".env".into()], 5, None)
    );
}

#[::core::prelude::v1::test]
fn rules_are_off_until_someone_agrees_to_them() {
    let rules = Rules::default();
    assert!(!rules.on && !rules.agreed && !rules.direct);
    assert_eq!(rules.mode, Mode::BackedUp);
    // Settings from before there was a cleanup.
    let old: Preferences = serde_json::from_str("{}").unwrap();
    assert_eq!(old.cleaning, rules);

    let (a, b) = (Path::new("/a/.git"), Path::new("/b/.git"));
    let mut rules = Rules {
        on: true,
        agreed: true,
        ..Default::default()
    };
    rules.change(|r| r.days = 60);
    assert!(rules.agreed);
    rules.change(|r| r.own.entry(a.into()).or_default().mode = Some(Mode::Everything));
    assert!(!rules.agreed, "a rule that takes more has to be agreed on");
    assert_eq!(
        (rules.of(a).mode, rules.of(b).mode),
        (Mode::Everything, Mode::BackedUp)
    );
    rules.change(|r| r.own.entry(a.into()).or_default().days = Some(7));
    assert_eq!((rules.of(a).days, rules.of(b).days), (Some(7), Some(60)));
    rules.change(|r| r.own.entry(a.into()).or_default().never = true);
    assert_eq!(rules.of(a).days, None);
    rules.change(|r| *r.own.get_mut(a).unwrap() = Own::default());
    assert!(rules.own.is_empty());
    rules.days = 0;
    assert_eq!(rules.of(b).days, Some(1));
    let text = serde_json::to_string(&rules).unwrap();
    assert_eq!(serde_json::from_str::<Rules>(&text).unwrap(), rules);
}

#[::core::prelude::v1::test]
fn knows_the_addresses_of_github() {
    let root = std::env::temp_dir();
    for url in [
        "https://github.com/a/b.git",
        "https://user:token@github.com/a/b",
        "git@github.com:a/b.git",
        "ssh://git@ssh.github.com:443/a/b.git",
        "https://github.example.com/a/b",
    ] {
        assert!(look::is_github(&root, url), "{url}");
    }
    for url in [
        "https://gitlab.com/github.com/b",
        "https://github.com.evil.example/a/b",
        "https://notgithub.com/a/b",
        "/Users/x/github.com/repo",
        "file:///github.com/a",
        "-oProxyCommand=x:a/b",
    ] {
        assert!(!look::is_github(&root, url), "{url}");
    }
}

#[::core::prelude::v1::test]
fn generated_folders_need_a_sign_of_their_tool() {
    let lab = Lab::new();
    let dir = |path: &str| {
        let dir = lab.0.join(path);
        fs::create_dir_all(&dir).unwrap();
        dir
    };
    assert!(look::is_generated(&dir("a/node_modules")));
    // A folder may be called like that for other reasons.
    for name in [
        "build", "dist", "target", "vendor", "out", "coverage", "bin",
    ] {
        assert!(!look::is_generated(&dir(&format!("a/{name}"))), "{name}");
    }
    fs::write(lab.0.join("a/package.json"), "{}").unwrap();
    assert!(look::is_generated(&dir("a/build")));
    assert!(!look::is_generated(&dir("a/target")));
    let env = dir("a/env");
    assert!(!look::is_generated(&env));
    fs::write(env.join("pyvenv.cfg"), "").unwrap();
    assert!(look::is_generated(&env));
}

#[::core::prelude::v1::test]
fn a_shallow_clone_can_be_checked_and_comes_back() {
    let lab = Lab::new();
    lab.cloned("app");
    let root = lab.0.join("work/shallow");
    let url = format!("file://{}", lab.0.join("hub/app").display());
    run(
        &lab.0,
        &["clone", "-q", "--depth", "1", &url, root.to_str().unwrap()],
    );
    set_up(&root);
    let mut world = lab.world();
    world.github = |_, url| url.starts_with("file://");
    let look = |world| whole_look(&root, &root.join(".git"), Mode::BackedUp, world).map(drop);
    assert_eq!(look(&world), Ok(()));
    commit(&root, "a", "1");
    assert_eq!(look(&world), Err(Skip::Unsaved("main".into(), 1)));
    run(&root, &["push", "-q"]);
    let rule = Rule {
        days: Some(1),
        mode: Mode::BackedUp,
        direct: false,
    };
    let head = run(&root, &["rev-parse", "HEAD"]);
    let mut record = keep::clean(&root, &root.join(".git"), "s".into(), 0, rule, &world).unwrap();
    assert!(record.restore(&world).unwrap().is_empty());
    assert_eq!(run(&root, &["rev-parse", "HEAD"]), head);
    local(&root, Mode::BackedUp).unwrap();
}

#[::core::prelude::v1::test]
fn looking_runs_nothing_a_repository_names() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    // Someone else pushed, so the history has to be asked for too.
    let other = lab.clone("app", "other");
    commit(&root, "here", "one");
    run(&root, &["push", "-q", "origin", "main:side"]);
    run(&other, &["fetch", "-q"]);
    run(&other, &["merge", "-q", "--ff-only", "origin/side"]);
    commit(&other, "there", "two");
    run(&other, &["push", "-q", "origin", "main", ":side"]);
    run(&root, &["branch", "-q", "--unset-upstream"]);
    let ran = lab.0.join("ran");
    let tool = lab.0.join("tool");
    let script = format!(
        "#!/bin/sh\ntouch '{}'\nexec git-upload-pack \"$@\"\n",
        ran.display()
    );
    fs::write(&tool, script).unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    let tool = format!("'{}'", tool.display());
    for key in [
        "remote.origin.uploadpack",
        "core.sshCommand",
        "core.gitProxy",
        "core.alternateRefsCommand",
        "core.fsmonitor",
        "credential.helper",
    ] {
        run(&root, &["config", key, &tool]);
    }
    assert!(whole_look(&root, &root.join(".git"), Mode::BackedUp, &lab.world()).is_ok());
    assert!(!ran.exists());
    for key in ["clean", "process", "smudge"] {
        run(&root, &["config", &format!("filter.a=b.{key}"), &tool]);
    }
    run(&root, &["config", "filter.a=b.required", "true"]);
    fs::write(root.join(".git/info/attributes"), "* filter=a=b\n").unwrap();
    // The same words, so only a comparison can tell.
    fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    assert_eq!(lab.why(&root), Skip::Filters);
    assert!(!ran.exists());
}
#[::core::prelude::v1::test]
fn how_to_get_in_is_never_up_to_the_repository() {
    let said = |raw: &str| look::trusted(raw.as_bytes());
    assert_eq!(said("global\0ssh -i a\0local\0evil\0"), "ssh -i a");
    assert_eq!(said("system\0a\0global\0b\0"), "b");
    assert_eq!(said("local\0evil\0worktree\0evil\0"), "");
    assert_eq!(said(""), "");
}

#[::core::prelude::v1::test]
fn batched_using_snapshot_detects_cwd_fd_and_argv_across_roots() {
    let lab = Lab::new();
    let r1 = lab.cloned("one");
    let r2 = lab.cloned("two");
    let r3 = lab.cloned("three");
    let r4 = lab.cloned("four");

    let c1 = std::process::Command::new("/bin/sleep")
        .arg("60")
        .current_dir(r1.join("src"))
        .spawn()
        .unwrap();
    let open = fs::File::open(r2.join("Cargo.toml")).unwrap();
    let c2 = std::process::Command::new("/bin/sleep")
        .arg("60")
        .stdin(open)
        .spawn()
        .unwrap();
    let c3 = std::process::Command::new("/usr/bin/tail")
        .args(["-f", "/dev/null"])
        .arg(r3.join("missing"))
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();

    let snap = using::snapshot(&[r1.as_path(), r2.as_path(), r3.as_path(), r4.as_path()]).unwrap();
    assert_eq!(snap.get(&r1), Some(&Some("sleep".into())));
    assert_eq!(snap.get(&r2), Some(&Some("sleep".into())));
    assert_eq!(snap.get(&r3), Some(&Some("tail".into())));
    assert_eq!(snap.get(&r4), Some(&None));

    for mut c in [c1, c2, c3] {
        let _ = c.kill();
        let _ = c.wait();
    }
    assert!(using::snapshot(&[]).unwrap().is_empty());
}

#[::core::prelude::v1::test]
fn prepared_alternates_detects_lending_without_rereading() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    let borrower = lab.0.join("work/borrower");
    run(
        &lab.0,
        &[
            "clone",
            "-q",
            "--shared",
            root.to_str().unwrap(),
            borrower.to_str().unwrap(),
        ],
    );
    let mut world = lab.world();
    world.others = vec![root.clone(), borrower.clone()];
    world.prepare_alternates();
    assert!(world.alternates.as_ref().is_some_and(|a| a.len() == 1));
    assert_eq!(
        whole_look(&root, &root.join(".git"), Mode::Everything, &world).map(drop),
        Err(Skip::Lent(borrower.clone()))
    );
    // Quoted and commented alternates entries must also be detected.
    let alt_path = borrower.join(".git/objects/info/alternates");
    let target = root.join(".git/objects");
    fs::write(
        &alt_path,
        format!("# comment\n\"{}\"\r\n", target.display()),
    )
    .unwrap();
    world.prepare_alternates();
    assert_eq!(
        whole_look(&root, &root.join(".git"), Mode::Everything, &world).map(drop),
        Err(Skip::Lent(borrower))
    );
}

#[::core::prelude::v1::test]
fn last_use_short_circuits_walk_within_24h() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    let (quick, walked) = look::last_use_with_walk(&root, &[], now(), true).unwrap();
    assert!(now().saturating_sub(quick) < 86400);
    assert!(walked.is_none(), "should skip walk(root) when used within 24h");
    let (_, full) = look::last_use_with_walk(&root, &[], 0, false).unwrap();
    assert!(full.is_some());
}

#[::core::prelude::v1::test]
fn copy_one_clones_and_verified_fallback_preserves_invariants() {
    let lab = Lab::new();
    let src_dir = lab.0.join("copy_src");
    let dst_dir = lab.0.join("copy_dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    // Regular read-only-ish file with specific permissions (0o600).
    let src = src_dir.join(".env");
    fs::write(&src, "TOKEN=secret\n").unwrap();
    fs::set_permissions(&src, fs::Permissions::from_mode(0o600)).unwrap();

    let dst = dst_dir.join(".env");
    let mut bufs = None;
    keep::copy_one(&src, &dst, &mut bufs).unwrap();
    assert_eq!(fs::read_to_string(&dst).unwrap(), "TOKEN=secret\n");
    assert_eq!(dst.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    // Never overwrites an existing file.
    assert!(keep::copy_one(&src, &dst, &mut bufs).is_err());

    // Never overwrites a dangling symlink.
    let dangling = dst_dir.join("dangling");
    std::os::unix::fs::symlink("/nowhere", &dangling).unwrap();
    assert!(keep::copy_one(&src, &dangling, &mut bufs).is_err());

    // Never follows a source symlink.
    let link_src = src_dir.join("link");
    std::os::unix::fs::symlink(".env", &link_src).unwrap();
    let link_dst = dst_dir.join("link");
    keep::copy_one(&link_src, &link_dst, &mut bufs).unwrap();
    assert_eq!(fs::read_link(&link_dst).unwrap(), Path::new(".env"));

    // Verified fallback path reuses 64 KiB buffers and preserves contents.
    let meta = src.symlink_metadata().unwrap();
    let fb1 = dst_dir.join("fb1");
    let fb2 = dst_dir.join("fb2");
    keep::copy_verified(&src, &fb1, &meta, &mut bufs).unwrap();
    assert!(bufs.is_some());
    let ptr_before = bufs.as_ref().unwrap().0.as_ptr();
    keep::copy_verified(&src, &fb2, &meta, &mut bufs).unwrap();
    assert_eq!(bufs.as_ref().unwrap().0.as_ptr(), ptr_before);
    assert_eq!(fs::read_to_string(&fb2).unwrap(), "TOKEN=secret\n");
    assert!(keep::copy_verified(&src, &fb2, &meta, &mut bufs).is_err());
}

#[::core::prelude::v1::test]
fn gather_keeps_case_insensitive_personal_files_inside_generated_target() {
    let lab = Lab::new();
    let root = lab.cloned("app");
    fs::create_dir_all(root.join("target/debug")).unwrap();
    fs::write(root.join("target/CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55\n").unwrap();
    fs::write(root.join("target/debug/app"), "bin").unwrap();
    fs::write(root.join("target/.ENV.local"), "A=1").unwrap();
    fs::write(root.join("target/debug/DATA.SQLITE"), "db").unwrap();
    // A nested python venv inside local/ (not built) should be skipped completely.
    fs::create_dir_all(root.join("local/venv")).unwrap();
    fs::write(root.join("local/venv/pyvenv.cfg"), "home = /usr/bin\n").unwrap();
    fs::write(root.join("local/venv/.env"), "ignore").unwrap();

    let looked = local(&root, Mode::BackedUp).unwrap();
    let keep: Vec<_> = looked.keep.iter().map(|p| p.to_str().unwrap()).collect();
    assert_eq!(keep, ["target/.ENV.local", "target/debug/DATA.SQLITE"]);
}
