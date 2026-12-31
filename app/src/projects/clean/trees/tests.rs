//! Every reason for a worktree to stay, and that nothing changes then.
use super::super::tests::{Lab, commit, run, tree};
use super::*;

/// A clone with a worktree on a branch of its own.
struct Pair {
    lab: Lab,
    main: PathBuf,
    case: Case,
}
fn linked(main: &Path, to: &Path, args: &[&str]) -> Case {
    let place = to.to_str().unwrap();
    run(main, &[&["worktree", "add", "-q"], args, &[place]].concat());
    Case {
        id: main.join(".git"),
        root: to.to_owned(),
        title: "app / side".into(),
        days: Some(1),
        seen: 0,
    }
}
impl Pair {
    fn new() -> Self {
        Self::with(&["-b", "side"])
    }
    fn with(args: &[&str]) -> Self {
        let lab = Lab::new();
        let main = lab.cloned("app");
        let case = linked(&main, &lab.0.join("work/linked"), args);
        Self { lab, main, case }
    }
    fn root(&self) -> &Path {
        &self.case.root
    }
    fn write(&self, name: &str, text: &str) {
        let file = self.root().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap()
    }
    /// Its own part of the repository.
    fn git(&self) -> PathBuf {
        git::own_dir(self.root())
    }
    fn take_in(&self, world: &World) -> Kept<Fit> {
        take(&self.case, 7, None, world, || Ok(None))
    }
    fn take(&self) -> Kept<Fit> {
        self.take_in(&self.lab.world())
    }
    fn why_in(&self, world: &World) -> Skip {
        let before = tree(&self.lab.0.join("work"));
        let why = self.take_in(world).unwrap_err();
        assert_eq!(tree(&self.lab.0.join("work")), before);
        why
    }
    fn why(&self) -> Skip {
        self.why_in(&self.lab.world())
    }
}

#[::core::prelude::v1::test]
fn only_the_folder_goes_and_can_be_made_again() {
    let pair = Pair::new();
    let root = pair.root();
    commit(root, "a", "1");
    let head = run(root, &["rev-parse", "HEAD"]);
    // What tools made again does not hold it back.
    pair.write("node_modules/x/index.js", "x");
    pair.write("target/debug/app", "x");
    let fit = pair.take().unwrap();
    assert_eq!((fit.last, fit.branch.as_deref()), (7, Some("side")));
    assert!(!root.exists() && pair.main.join("src/main.rs").exists());
    assert_eq!(run(&pair.main, &["rev-parse", "side"]), head);
    assert_eq!(run(&pair.main, &["worktree", "list"]).lines().count(), 1);
    let mut gone = Removed {
        id: pair.case.id.clone(),
        root: root.to_owned(),
        branch: fit.branch,
        ..Default::default()
    };
    restore(&gone).unwrap();
    assert_eq!(run(root, &["rev-parse", "HEAD"]), head);
    assert_eq!(run(root, &["branch", "--show-current"]), "side");
    // Not over something else, and not without a branch.
    assert!(restore(&gone).is_err());
    gone.root = pair.lab.0.join("work/other");
    gone.branch = None;
    assert!(restore(&gone).is_err() && !gone.root.exists());
}
#[::core::prelude::v1::test]
fn the_main_checkout_stays() {
    let mut pair = Pair::new();
    pair.case.root = pair.main.clone();
    assert_eq!(pair.why(), Skip::Main);
}
#[::core::prelude::v1::test]
fn a_locked_worktree_stays() {
    let pair = Pair::new();
    let place = pair.root().to_str().unwrap();
    run(&pair.main, &["worktree", "lock", place]);
    assert_eq!(pair.why(), Skip::Kept);
    run(&pair.main, &["worktree", "unlock", place]);
    assert!(pair.take().is_ok());
}
#[::core::prelude::v1::test]
fn one_with_changes_stays() {
    let pair = Pair::new();
    let root = pair.root();
    let before = fs::read_to_string(root.join("src/main.rs")).unwrap();
    pair.write("src/main.rs", "changed");
    assert_eq!(pair.why(), Skip::Changed(1));
    run(root, &["add", "."]);
    assert_eq!(pair.why(), Skip::Changed(1));
    run(root, &["reset", "-q"]);
    // Also if Git was told not to look.
    run(root, &["update-index", "--assume-unchanged", "src/main.rs"]);
    assert_eq!(pair.why(), Skip::Hidden("src/main.rs".into()));
    run(root, &["update-index", "--no-assume-unchanged", "src/main.rs"]);
    pair.write("src/main.rs", &before);
    pair.write("new", "x");
    assert_eq!(pair.why(), Skip::Untracked(1));
    run(root, &["config", "status.showUntrackedFiles", "no"]);
    assert_eq!(pair.why(), Skip::Untracked(1));
}
#[::core::prelude::v1::test]
fn one_with_ignored_files_that_are_only_there_stays() {
    let pair = Pair::new();
    pair.write(".env", "SECRET=1");
    assert_eq!(pair.why(), Skip::Ignored(".env".into()));
    fs::remove_file(pair.root().join(".env")).unwrap();
    // Next to what was built, but nothing builds it again.
    pair.write("target/debug/app", "x");
    pair.write("target/dev.sqlite", "mine");
    assert_eq!(pair.why(), Skip::Ignored("target/dev.sqlite".into()));
    fs::remove_file(pair.root().join("target/dev.sqlite")).unwrap();
    pair.write("local/notes", "mine");
    assert_eq!(pair.why(), Skip::Ignored("local/notes".into()));
}
#[::core::prelude::v1::test]
fn one_with_commits_of_no_branch_stays() {
    let pair = Pair::with(&["--detach"]);
    let root = pair.root();
    commit(root, "a", "1");
    commit(root, "b", "1");
    assert_eq!(pair.why(), Skip::Loose(2));
    // A tag is no branch.
    run(root, &["tag", "kept"]);
    assert_eq!(pair.why(), Skip::Loose(2));
    run(root, &["branch", "kept"]);
    let fit = pair.take().unwrap();
    assert_eq!(fit.branch, None);
}
#[::core::prelude::v1::test]
fn one_with_names_of_its_own_stays() {
    let pair = Pair::new();
    run(pair.root(), &["update-ref", "refs/worktree/mine", "HEAD"]);
    assert_eq!(pair.why(), Skip::Loose(1));
}
#[::core::prelude::v1::test]
fn one_without_commits_stays() {
    let pair = Pair::new();
    run(pair.root(), &["switch", "-q", "--orphan", "empty"]);
    assert_eq!(pair.why(), Skip::NoCommits);
}
#[::core::prelude::v1::test]
fn one_in_the_middle_of_something_stays() {
    let pair = Pair::new();
    for (file, what) in [
        ("MERGE_HEAD", "Merge"),
        ("rebase-merge", "Rebase"),
        ("CHERRY_PICK_HEAD", "Cherry-pick"),
        ("REVERT_HEAD", "Revert"),
        ("BISECT_LOG", "Bisect"),
    ] {
        fs::write(pair.git().join(file), "").unwrap();
        assert_eq!(pair.why(), Skip::Unfinished(what));
        fs::remove_file(pair.git().join(file)).unwrap()
    }
    fs::write(pair.git().join("index.lock"), "").unwrap();
    assert_eq!(pair.why(), Skip::Locked);
}
#[::core::prelude::v1::test]
fn one_that_is_open_or_in_use_stays() {
    let pair = Pair::new();
    let mut world = pair.lab.world();
    world.free = Arc::new(|_| Err(Skip::Open));
    assert_eq!(pair.why_in(&world), Skip::Open);
    let mut inside = std::process::Command::new("/bin/sleep")
        .arg("60")
        .current_dir(pair.root())
        .spawn()
        .unwrap();
    let why = pair.why();
    inside.kill().unwrap();
    inside.wait().unwrap();
    assert_eq!(why, Skip::Using("sleep".into()));
    assert!(pair.take().is_ok());
}
#[::core::prelude::v1::test]
fn one_with_something_else_in_it_stays() {
    let pair = Pair::new();
    let mut world = pair.lab.world();
    world.places = vec![pair.root().join("projects")];
    assert_eq!(pair.why_in(&world), Skip::Protected);
    // Another worktree in a folder that Git ignores.
    let inner = pair.root().join("local/inner");
    linked(&pair.main, &inner, &["-b", "inner"]);
    assert_eq!(pair.why(), Skip::Nested("local/inner".into()));
}
#[::core::prelude::v1::test]
fn one_with_a_submodule_stays() {
    let pair = Pair::new();
    let hub = pair.lab.0.join("hub/app");
    let root = pair.root();
    run(root, &["submodule", "--quiet", "add", hub.to_str().unwrap(), "mod"]);
    run(root, &["commit", "-q", "-m", "mod"]);
    assert_eq!(pair.why(), Skip::HasModule("mod".into()));
}
#[::core::prelude::v1::test]
fn what_is_no_worktree_of_the_project_stays() {
    let pair = Pair::new();
    let mut other = Pair::new();
    other.case.id = pair.case.id.clone();
    assert_eq!(other.why(), Skip::Odd);
    // One that Git does not know anymore.
    fs::remove_dir_all(pair.git()).unwrap();
    assert_eq!(pair.why(), Skip::Odd);
}
#[::core::prelude::v1::test]
fn one_that_changes_while_it_is_looked_at_stays() {
    let pair = Pair::new();
    let world = pair.lab.world();
    let meanwhile = |act: &dyn Fn()| {
        let still = || {
            act();
            Ok(None)
        };
        take(&pair.case, 7, None, &world, still).unwrap_err()
    };
    let switch = || drop(run(pair.root(), &["switch", "-q", "-c", "another"]));
    assert_eq!(meanwhile(&switch), Skip::Moved);
    assert_eq!(meanwhile(&|| commit(pair.root(), "adv", "1")), Skip::Moved);
    assert_eq!(meanwhile(&|| pair.write("new", "x")), Skip::Untracked(1));
    assert!(pair.root().join("new").exists());
}
#[::core::prelude::v1::test]
fn its_time_has_to_come() {
    let mut pair = Pair::new();
    // The folder was made a moment ago.
    assert!(matches!(due(&pair.case, &[]), Err(Skip::Recent(_, 1))));
    let world = pair.lab.world();
    assert!(matches!(remove(&pair.case, &[], &world), Err(Skip::Recent(..))));
    pair.case.days = None;
    assert_eq!(remove(&pair.case, &[], &world), Err(Skip::Never));
    assert!(pair.root().exists());
}
#[::core::prelude::v1::test]
fn rules_are_off_and_ask_again_when_they_change() {
    let mut rules = Rules::default();
    assert!(!rules.on && !rules.agreed);
    // Those of a version that knew nothing of them.
    let old: super::super::Rules = serde_json::from_str(r#"{"on":true,"agreed":true}"#).unwrap();
    assert!(old.on && old.agreed && old.trees == rules);
    let id = Path::new("/a/.git");
    assert_eq!(rules.of(id), Some(30));
    rules.agreed = true;
    rules.change(|_| {});
    assert!(rules.agreed);
    rules.change(|r| r.days = 45);
    assert!(!rules.agreed);
    assert_eq!(rules.of(id), Some(45));
    rules.agreed = true;
    rules.change(|r| r.own.entry(id.into()).or_default().days = Some(0));
    assert!(!rules.agreed);
    // A file somebody edited may say 0, which would be right away.
    assert_eq!(rules.of(id), Some(1));
    rules.change(|r| r.own.entry(id.into()).or_default().never = true);
    assert_eq!(rules.of(id), None);
    assert_eq!(rules.of(Path::new("/b/.git")), Some(45));
    // The rules for repositories were agreed on by themselves.
    let mut all = super::super::Rules { agreed: true, ..Default::default() };
    all.trees.change(|r| r.on = true);
    all.change(|_| {});
    assert!(all.agreed && !all.trees.agreed);
}
#[::core::prelude::v1::test]
fn a_time_is_a_number_of_days_weeks_or_months() {
    use super::super::ui::days_in;
    assert_eq!(days_in(" 10 ", 0), Ok(10));
    assert_eq!(days_in("3", 1), Ok(21));
    assert_eq!(days_in("2", 2), Ok(60));
    for wrong in ["", "0", "-1", "1.5", "week", "4294967295"] {
        assert!(days_in(wrong, 2).is_err(), "{wrong}");
    }
    assert!(days_in("3651", 0).is_err());
}
#[::core::prelude::v1::test]
fn uninitialized_submodule_with_files_or_stored_history_stays() {
    let pair = Pair::new();
    let hub = pair.lab.0.join("hub/app");
    // Add the submodule on main, then create a fresh linked worktree where
    // `mod` is declared in the index (160000) but not initialized.
    run(&pair.main, &["submodule", "--quiet", "add", hub.to_str().unwrap(), "mod"]);
    run(&pair.main, &["commit", "-q", "-m", "add mod"]);
    let wt = linked(&pair.main, &pair.lab.0.join("work/sub-uninit"), &["-b", "sub-uninit"]);
    fs::write(wt.root.join("mod/secret.txt"), "keep").unwrap();
    let world = pair.lab.world();
    assert_eq!(
        take(&wt, 7, None, &world, || Ok(None)),
        Err(Skip::HasModule("mod".into()))
    );
    assert!(wt.root.join("mod/secret.txt").exists());
    // Even after emptying `mod/`, a stored submodule gitdir inside this
    // worktree's own git dir keeps it from being deleted.
    fs::remove_file(wt.root.join("mod/secret.txt")).unwrap();
    let stored = git::own_dir(&wt.root).join("modules/mod");
    fs::create_dir_all(&stored).unwrap();
    fs::write(stored.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    assert_eq!(
        take(&wt, 7, None, &world, || Ok(None)),
        Err(Skip::HasModule("mod".into()))
    );
}
#[::core::prelude::v1::test]
fn paths_ending_in_newline_are_not_truncated_or_deleted() {
    let pair = Pair::new();
    // Alongside a generated `target/` directory, an ignored file named
    // `"target\n"` must not be stripped to `"target"` and discarded.
    pair.write("target/debug/app", "bin");
    fs::write(pair.root().join(".gitignore"), "target\ntarget*\n").unwrap();
    run(pair.root(), &["add", ".gitignore"]);
    run(pair.root(), &["commit", "-q", "-m", "ignore"]);
    fs::write(pair.root().join("target\n"), "precious").unwrap();
    assert_eq!(pair.why(), Skip::Ignored("target\n".into()));
    assert!(pair.root().join("target\n").exists());
    fs::remove_file(pair.root().join("target\n")).unwrap();
    // A tracked skip-worktree file ending in `\n` must also be recognized.
    fs::write(pair.root().join("note\n"), "keep").unwrap();
    run(pair.root(), &["add", "note\n"]);
    run(pair.root(), &["commit", "-q", "-m", "note"]);
    run(pair.root(), &["update-index", "--skip-worktree", "note\n"]);
    assert_eq!(pair.why(), Skip::Hidden("note\n".into()));
}
#[::core::prelude::v1::test]
fn worktree_specific_config_and_bisect_and_common_locks_stay() {
    let pair = Pair::new();
    run(&pair.main, &["config", "extensions.worktreeConfig", "true"]);
    run(pair.root(), &["config", "--worktree", "user.email", "wt@example.com"]);
    assert_eq!(pair.why(), Skip::OwnConfig);
    fs::remove_file(pair.git().join("config.worktree")).unwrap();

    fs::write(pair.git().join("BISECT_START"), "main\n").unwrap();
    assert_eq!(pair.why(), Skip::Unfinished("Bisect"));
    fs::remove_file(pair.git().join("BISECT_START")).unwrap();

    fs::write(pair.case.id.join("packed-refs.lock"), "").unwrap();
    assert_eq!(pair.why(), Skip::Locked);
    fs::remove_file(pair.case.id.join("packed-refs.lock")).unwrap();
    assert!(pair.take().is_ok());
}
#[::core::prelude::v1::test]
fn untrusted_repo_filter_does_not_run_during_worktree_removal() {
    let pair = Pair::new();
    let marker = pair.lab.0.join("filter-ran");
    pair.write(".gitattributes", "*.rs filter=evil\n");
    run(pair.root(), &["add", ".gitattributes"]);
    run(pair.root(), &["commit", "-q", "-m", "attrs"]);
    run(
        pair.root(),
        &[
            "config",
            "filter.evil.clean",
            &format!("touch '{}' && cat", marker.display()),
        ],
    );
    assert!(pair.take().is_ok());
    assert!(!marker.exists(), "repo-local clean filter executed during removal");
}
#[::core::prelude::v1::test]
fn process_is_detected_through_symlinked_ancestor() {
    let pair = Pair::new();
    let link = pair.lab.0.join("alias");
    std::os::unix::fs::symlink(pair.lab.0.join("work"), &link).unwrap();
    let aliased_root = link.join("linked");
    let mut inside = std::process::Command::new("/bin/sleep")
        .arg("60")
        .current_dir(pair.root())
        .spawn()
        .unwrap();
    let live = using::program(&aliased_root).unwrap();
    let snap = using::snapshot(&[aliased_root.as_path()]).unwrap();
    inside.kill().unwrap();
    inside.wait().unwrap();
    assert_eq!(live.as_deref(), Some("sleep"));
    assert_eq!(snap.get(&aliased_root).and_then(|s| s.as_deref()), Some("sleep"));
}
#[::core::prelude::v1::test]
fn rules_policy_check_detects_changes_and_ignores_agreement() {
    let mut a = Rules {
        on: true,
        days: 30,
        agreed: false,
        own: HashMap::new(),
    };
    let mut b = a.clone();
    b.agreed = true;
    assert!(a.same_policy(&b));
    // Re-applying default per-project settings does not invalidate agreement.
    b.change(|r| {
        let own = r.own.entry(PathBuf::from("/p/.git")).or_default();
        own.never = false;
        own.days = None;
    });
    assert!(b.agreed);
    assert!(a.same_policy(&b));
    // Changing days invalidates both agreement and policy match.
    a.change(|r| r.days = 14);
    assert!(!a.same_policy(&b));
}
