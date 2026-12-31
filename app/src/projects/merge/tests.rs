use super::*;
use crate::projects::tests::{Fixture, inspect, run};
use std::os::unix::fs::symlink;

impl Source {
    fn local(name: &str) -> Self {
        Self {
            name: name.into(),
            remote: false,
        }
    }
}
/// A repository with a branch "side" that is made by `there`, while `here` goes
/// on in main.
struct Two {
    _f: Fixture,
    root: PathBuf,
    id: PathBuf,
}
fn write(root: &Path, name: &str, text: &str) {
    let file = root.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap()
}
fn save(root: &Path, what: &str) {
    run(root, &["add", "-A"]);
    run(root, &["commit", "-q", "--allow-empty", "-m", what])
}
fn said(root: &Path, args: &[&str]) -> String {
    line(output(command(root).args(args)).unwrap())
}
impl Two {
    fn new(here: impl FnOnce(&Path), there: impl FnOnce(&Path)) -> Self {
        let f = Fixture::new();
        let root = f.init();
        run(&root, &["switch", "-q", "-c", "side"]);
        there(&root);
        save(&root, "There");
        run(&root, &["switch", "-q", "main"]);
        here(&root);
        let id = git::common(&root).unwrap();
        Self { _f: f, root, id }
    }
    /// Both change the same line, and each something of its own.
    fn apart() -> Self {
        let there = |root: &Path| {
            write(root, "hello world", "there\n");
            write(root, "new there", "x\n")
        };
        Self::new(
            |root| {
                write(root, "hello world", "here\n");
                write(root, "new here", "x\n");
                save(root, "Here")
            },
            there,
        )
    }
    fn preview(&self) -> Result<Preview> {
        preview(&self.root, &self.id, &Source::local("side"))
    }
    fn merge(&self) -> Result<Outcome> {
        merge(&self.root, &self.id, &self.preview()?)
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(name)).unwrap()
    }
    fn conflicts(&self) -> Vec<Conflict> {
        conflicts(&self.root).unwrap().unwrap()
    }
    /// All that a merge must not touch unless it is done.
    fn state(&self) -> (String, String, String) {
        (
            said(&self.root, &["rev-parse", "HEAD"]),
            said(&self.root, &["status", "--porcelain", "--ignored"]),
            self.read("hello world"),
        )
    }
    /// Why it can't be done, with nothing done.
    fn blocked(&self) -> Blocked {
        let before = self.state();
        let shown = self.preview().unwrap();
        let why = shown.blocked.clone().expect("nothing is in the way");
        assert!(merge(&self.root, &self.id, &shown).is_err());
        assert_eq!(self.state(), before);
        assert!(heads(&self.root).is_none());
        why
    }
    fn refused(&self) -> String {
        let before = self.state();
        let why = self.preview().unwrap_err();
        assert_eq!(self.state(), before);
        why
    }
}

#[::core::prelude::v1::test]
fn a_look_at_a_merge_changes_nothing() {
    let two = Two::apart();
    let before = two.state();
    let shown = two.preview().unwrap();
    assert_eq!(two.state(), before);
    assert_eq!((shown.target.as_str(), shown.commits, shown.files), ("main", 1, 2));
    assert!(!shown.forward && shown.blocked.is_none());
    assert_eq!(shown.conflicts, Some(vec!["hello world".into()]));
}
#[::core::prelude::v1::test]
fn a_merge_without_conflicts_is_one_commit_with_both() {
    let two = Two::new(
        |root| {
            write(root, "new here", "x\n");
            save(root, "Here")
        },
        |root| write(root, "new there", "x\n"),
    );
    // Work that has nothing to do with it stays as it is.
    write(&two.root, "hello world", "not committed\n");
    write(&two.root, "loose", "x\n");
    assert_eq!(two.preview().unwrap().conflicts, Some(vec![]));
    assert_eq!(two.merge(), Ok(Outcome::Merged));
    assert_eq!(said(&two.root, &["log", "-1", "--format=%s"]), "Merge branch 'side'");
    assert_eq!(said(&two.root, &["log", "-1", "--format=%P"]).split(' ').count(), 2);
    assert_eq!(two.read("hello world"), "not committed\n");
    assert!(two.root.join("new there").exists() && two.root.join("loose").exists());
    let why = two.preview().unwrap_err();
    assert!(why.contains("already has everything"), "{why}");
}
#[::core::prelude::v1::test]
fn a_branch_with_nothing_of_its_own_moves_on() {
    let two = Two::new(|_| {}, |root| write(root, "new there", "x\n"));
    // Staged work is no trouble here, and stays staged.
    write(&two.root, "other", "x\n");
    run(&two.root, &["add", "other"]);
    let shown = two.preview().unwrap();
    assert!(shown.forward && shown.blocked.is_none());
    assert_eq!(two.merge(), Ok(Outcome::Merged));
    assert_eq!(said(&two.root, &["rev-parse", "HEAD"]), said(&two.root, &["rev-parse", "side"]));
    assert_eq!(said(&two.root, &["diff", "--cached", "--name-only"]), "other");
}
#[::core::prelude::v1::test]
fn a_remote_branch_is_named_as_one() {
    let two = Two::new(|_| {}, |root| write(root, "new there", "x\n"));
    let (root, id) = (&two.root, &two.id);
    run(root, &["update-ref", "refs/remotes/origin/side", "side"]);
    run(root, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/side"]);
    run(root, &["commit", "-q", "--allow-empty", "-m", "Here"]);
    let all = sources(root).unwrap();
    let source = Source {
        name: "origin/side".into(),
        remote: true,
    };
    assert_eq!(all.len(), 3);
    assert!(all.contains(&source));
    // The map says only "side" for it, if there is no other.
    let find = |name: &str, here| Wanted { name: name.into(), here }.find(&all);
    assert_eq!(find("side", false), Some(source.clone()));
    assert_eq!(find("origin/side", false), Some(source.clone()));
    assert_eq!(find("side", true), Some(Source::local("side")));
    assert_eq!(find("gone", false), None);
    let shown = preview(root, id, &source).unwrap();
    assert_eq!(merge(root, id, &shown), Ok(Outcome::Merged));
    let says = said(root, &["log", "-1", "--format=%s"]);
    assert_eq!(says, "Merge remote-tracking branch 'origin/side'");
}
#[::core::prelude::v1::test]
fn changes_that_would_be_overwritten_stop_a_merge() {
    let two = Two::apart();
    write(&two.root, "hello world", "work\n");
    assert_eq!(two.blocked().files, [PathBuf::from("hello world")]);
}
#[::core::prelude::v1::test]
fn staged_changes_stop_a_merge() {
    let two = Two::apart();
    write(&two.root, "other", "x\n");
    run(&two.root, &["add", "other"]);
    assert_eq!(two.blocked().files, [PathBuf::from("other")]);
}
#[::core::prelude::v1::test]
fn files_git_does_not_know_are_not_overwritten() {
    let there = |root: &Path| {
        write(root, "loose", "there\n");
        write(root, "deep/er/file", "there\n")
    };
    let two = Two::new(|_| {}, there);
    write(&two.root, "loose", "mine\n");
    assert_eq!(two.blocked().files, [PathBuf::from("loose")]);
    fs::remove_file(two.root.join("loose")).unwrap();
    // A file that is where a folder has to be.
    write(&two.root, "deep", "mine\n");
    assert_eq!(two.blocked().files, [PathBuf::from("deep")]);
}
#[::core::prelude::v1::test]
fn ignored_files_are_not_overwritten() {
    let there = |root: &Path| {
        write(root, ".env", "theirs\n");
        run(root, &["add", "-f", ".env"])
    };
    let two = Two::new(|_| {}, there);
    // Git would do it without a word.
    write(&two.root, ".env", "secret\n");
    assert_eq!(two.blocked().files, [PathBuf::from(".env")]);
    assert_eq!(two.read(".env"), "secret\n");
}
#[::core::prelude::v1::test]
fn files_git_does_not_look_at_are_not_overwritten() {
    let two = Two::apart();
    run(&two.root, &["update-index", "--skip-worktree", "hello world"]);
    write(&two.root, "hello world", "mine\n");
    assert_eq!(two.blocked().files, [PathBuf::from("hello world")]);
}
#[::core::prelude::v1::test]
fn there_is_nothing_to_merge_into_without_a_branch() {
    let two = Two::apart();
    run(&two.root, &["switch", "-q", "--detach"]);
    assert!(two.refused().contains("No branch is checked out"));
}
#[::core::prelude::v1::test]
fn something_else_that_was_begun_comes_first() {
    let two = Two::apart();
    fs::create_dir(two.root.join(".git/rebase-merge")).unwrap();
    assert!(two.refused().contains("rebase is in progress"));
    let tree = &inspect(&two.root).trees[0];
    assert_eq!((tree.doing, tree.merging.as_ref()), (Some("Rebase"), None));
}
#[::core::prelude::v1::test]
fn branches_that_never_met_are_not_merged() {
    let two = Two::new(
        |_| {},
        |root| {
            run(root, &["switch", "-q", "--orphan", "other"]);
            write(root, "x", "x")
        },
    );
    let other = Source::local("other");
    let why = preview(&two.root, &two.id, &other).unwrap_err();
    assert!(why.contains("no commit in common"), "{why}");
    let own = preview(&two.root, &two.id, &Source::local("main"));
    assert!(own.is_err());
    let gone = preview(&two.root, &two.id, &Source::local("gone")).unwrap_err();
    assert!(gone.contains("not there anymore"), "{gone}");
}
#[::core::prelude::v1::test]
fn only_what_was_shown_is_merged() {
    let two = Two::new(|_| {}, |root| write(root, "new there", "x\n"));
    let shown = two.preview().unwrap();
    run(&two.root, &["commit", "-q", "--allow-empty", "-m", "Meanwhile"]);
    let before = two.state();
    assert!(merge(&two.root, &two.id, &shown).is_err());
    assert_eq!(two.state(), before);
}
#[::core::prelude::v1::test]
fn settings_of_git_do_not_make_another_thing_of_a_merge() {
    let two = Two::new(
        |root| {
            write(root, "new here", "x\n");
            save(root, "Here")
        },
        |root| write(root, "new there", "x\n"),
    );
    run(&two.root, &["config", "branch.main.mergeOptions", "--squash --no-commit"]);
    run(&two.root, &["config", "merge.autostash", "true"]);
    assert_eq!(two.merge(), Ok(Outcome::Merged));
    assert_eq!(said(&two.root, &["log", "-1", "--format=%P"]).split(' ').count(), 2);
}
#[::core::prelude::v1::test]
fn conflicts_are_resolved_and_the_merge_finished() {
    let two = Two::apart();
    assert_eq!(two.merge(), Ok(Outcome::Conflicts));
    let tree = &inspect(&two.root).trees[0];
    assert_eq!((tree.doing, tree.merging.as_deref()), (Some("Merge"), Some("side")));
    assert_eq!(tree.changes.iter().filter(|c| c.is_unmerged()).count(), 1);
    let all = two.conflicts();
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].sides, all[0].standing), (Sides::BothChanged, Standing::Marked(1)));
    // Another one can't begin, nor this one end.
    assert!(two.refused().contains("already in progress"));
    assert!(finish(&two.root, &two.id).is_err());
    for stage in [true, false] {
        assert!(refuse_conflicts(&two.root, &[".".into(), "hello world".into()], stage).is_err());
        assert!(refuse_conflicts(&two.root, &["new there".into()], stage).is_ok());
    }
    assert!(heads(&two.root).is_some());
    write(&two.root, "hello world", "both\n");
    assert_eq!(two.conflicts()[0].standing, Standing::Ready);
    assert_eq!(finish(&two.root, &two.id), Ok(()));
    assert_eq!(conflicts(&two.root), Ok(None));
    assert_eq!(said(&two.root, &["show", "HEAD:hello world"]), "both");
    // Nothing is left of what Git notes about conflicts in the message.
    assert_eq!(said(&two.root, &["log", "-1", "--format=%B"]), "Merge branch 'side'");
    assert_eq!(said(&two.root, &["status", "--porcelain"]), "");
}
#[::core::prelude::v1::test]
fn a_file_as_it_was_here_has_to_be_marked() {
    let two = Two::apart();
    assert_eq!(two.merge(), Ok(Outcome::Conflicts));
    write(&two.root, "hello world", "here\n");
    assert_eq!(two.conflicts()[0].standing, Standing::Asks);
    let why = finish(&two.root, &two.id).unwrap_err();
    assert!(why.contains("marked as resolved"), "{why}");
    assert_eq!(resolve(&two.root, &two.id, Path::new("hello world")), Ok(()));
    assert_eq!(two.conflicts(), []);
    assert_eq!(finish(&two.root, &two.id), Ok(()));
}
#[::core::prelude::v1::test]
fn marks_that_are_left_are_not_resolved_by_saying_so() {
    let two = Two::apart();
    assert_eq!(two.merge(), Ok(Outcome::Conflicts));
    assert!(resolve(&two.root, &two.id, Path::new("hello world")).is_err());
    assert_eq!(two.conflicts().len(), 1);
}
#[::core::prelude::v1::test]
fn a_file_deleted_on_one_side_is_asked_about() {
    let two = Two::new(
        |root| {
            write(root, "hello world", "here\n");
            save(root, "Here")
        },
        |root| fs::remove_file(root.join("hello world")).unwrap(),
    );
    assert_eq!(two.merge(), Ok(Outcome::Conflicts));
    let all = two.conflicts();
    assert_eq!((all[0].sides, all[0].standing), (Sides::DeletedThere, Standing::Asks));
    assert!(finish(&two.root, &two.id).is_err());
    // It goes, and saying so is enough.
    fs::remove_file(two.root.join("hello world")).unwrap();
    assert!(!two.conflicts()[0].there);
    assert_eq!(resolve(&two.root, &two.id, Path::new("hello world")), Ok(()));
    assert_eq!(finish(&two.root, &two.id), Ok(()));
    assert!(output(command(&two.root).args(["show", "HEAD:hello world"])).is_err());
}
#[::core::prelude::v1::test]
fn pictures_and_links_in_conflict_are_asked_about() {
    let made = |byte: u8, to: &'static str| {
        move |root: &Path| {
            fs::write(root.join("a.png"), [0, byte, 0]).unwrap();
            symlink(to, root.join("link")).unwrap();
            save(root, "One")
        }
    };
    let two = Two::new(made(1, "hello world"), made(2, ".gitignore"));
    assert_eq!(two.merge(), Ok(Outcome::Conflicts));
    let all = two.conflicts();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|c| c.sides == Sides::BothAdded && c.standing == Standing::Asks));
}
#[::core::prelude::v1::test]
fn a_merge_that_is_stopped_leaves_everything_as_it_was() {
    let two = Two::apart();
    write(&two.root, "loose", "x\n");
    let before = two.state();
    assert_eq!(two.merge(), Ok(Outcome::Conflicts));
    assert_eq!(abort(&two.root, &two.id), Ok(()));
    assert_eq!(two.state(), before);
    assert!(abort(&two.root, &two.id).is_err());
}
#[::core::prelude::v1::test]
fn stopping_a_merge_does_not_take_other_work_along() {
    let two = Two::apart();
    assert_eq!(two.merge(), Ok(Outcome::Conflicts));
    write(&two.root, "mine", "work\n");
    run(&two.root, &["add", "mine"]);
    let why = abort(&two.root, &two.id).unwrap_err();
    assert!(why.contains("mine"), "{why}");
    assert!(two.root.join("mine").exists() && heads(&two.root).is_some());
    run(&two.root, &["restore", "--staged", "mine"]);
    assert_eq!(abort(&two.root, &two.id), Ok(()));
    assert_eq!(two.read("mine"), "work\n");
}
#[::core::prelude::v1::test]
fn a_merge_begun_in_a_terminal_is_known_in_its_worktree() {
    let two = Two::apart();
    let linked = two.root.with_file_name("linked");
    run(&two.root, &["worktree", "add", "-q", "-b", "work", linked.to_str().unwrap()]);
    let merged = output(command(&linked).args(["merge", "side", "-m", "In my own words"]));
    assert!(merged.is_err());
    let repo = inspect(&two.root);
    let tree = |root: &Path| repo.trees.iter().find(|t| t.root == root).unwrap();
    assert_eq!(tree(&two.root).doing, None);
    let linked = linked.canonicalize().unwrap();
    assert_eq!(tree(&linked).doing, Some("Merge"));
    // Without a name of a branch there is still the commit.
    let tip = said(&two.root, &["rev-parse", "--short=8", "side"]);
    assert_eq!(tree(&linked).merging.as_ref(), Some(&tip));
    assert_eq!(conflicts(&linked).unwrap().unwrap().len(), 1);
    assert_eq!(conflicts(&two.root), Ok(None));
    assert_eq!(abort(&linked, &two.id), Ok(()));
}
#[::core::prelude::v1::test]
fn a_heading_is_not_taken_for_a_conflict() {
    let f = Fixture::new();
    let file = f.0.join("text");
    let count = |text: &str| {
        fs::write(&file, text).unwrap();
        marks(&file)
    };
    assert_eq!(count("Title\n=======\n<<<<<<<< not one\n>>> quoted\n"), Some(0));
    assert_eq!(count("<<<<<<< HEAD\r\na\r\n=======\r\nb\r\n>>>>>>> side\r\n"), Some(1));
    assert_eq!(count("a\n=======\nb\n>>>>>>> side"), Some(1));
    assert_eq!(count("a\0<<<<<<< HEAD\n"), None);
}
#[::core::prelude::v1::test]
fn a_message_says_what_is_merged() {
    let head = "0123456789abcdef0123456789abcdef01234567\n";
    assert_eq!(named_in("Merge branch 'a/b' into c\n\n# x", head), "a/b");
    assert_eq!(named_in("Merge remote-tracking branch 'origin/a'", head), "origin/a");
    assert_eq!(named_in("It's what 'they' said", head), "01234567");
    assert_eq!(named_in("", head), "01234567");
}
#[::core::prelude::v1::test]
fn untrusted_merge_driver_does_not_run_during_preview_or_abort() {
    let two = Two::apart();
    let marker = two._f.0.join("driver-ran");
    write(&two.root, ".gitattributes", "* merge=evil\n");
    save(&two.root, "attrs");
    run(
        &two.root,
        &[
            "config",
            "merge.evil.driver",
            &format!("touch '{}' && false", marker.display()),
        ],
    );
    let _ = two.preview().unwrap();
    assert!(!marker.exists(), "repo-local merge driver ran during preview");
    // Start a merge without triggering the driver (bypassing custom driver),
    // then verify abort() does not trigger it during rehearse either.
    let _ = output(
        command(&two.root)
            .args(["-c", "merge.evil.driver=", "merge", "--no-edit", "side"]),
    );
    assert!(heads(&two.root).is_some());
    assert_eq!(abort(&two.root, &two.id), Ok(()));
    assert!(!marker.exists(), "repo-local merge driver ran during abort");
}
#[::core::prelude::v1::test]
fn refuse_conflicts_blocks_absolute_paths_parent_dirs_and_dot() {
    let two = Two::apart();
    assert_eq!(two.merge(), Ok(Outcome::Conflicts));
    let abs_file = two.root.join("hello world");
    let abs_root = two.root.clone();
    let abs_clean = two.root.join("new there");
    for stage in [true, false] {
        assert!(refuse_conflicts(&two.root, std::slice::from_ref(&abs_file), stage).is_err());
        assert!(refuse_conflicts(&two.root, std::slice::from_ref(&abs_root), stage).is_err());
        assert!(refuse_conflicts(&two.root, &[".".into()], stage).is_err());
        assert!(refuse_conflicts(&two.root, std::slice::from_ref(&abs_clean), stage).is_ok());
    }
}
#[::core::prelude::v1::test]
fn merge_ff_config_does_not_break_or_contradict_preview() {
    // merge.ff = false must still fast-forward when preview promised forward
    // (including with unrelated staged changes).
    let ff = Two::new(|_| {}, |root| write(root, "new there", "x\n"));
    run(&ff.root, &["config", "merge.ff", "false"]);
    write(&ff.root, "other", "x\n");
    run(&ff.root, &["add", "other"]);
    let shown = ff.preview().unwrap();
    assert!(shown.forward && shown.blocked.is_none());
    assert_eq!(merge(&ff.root, &ff.id, &shown), Ok(Outcome::Merged));
    assert_eq!(said(&ff.root, &["rev-parse", "HEAD"]), said(&ff.root, &["rev-parse", "side"]));

    // merge.ff = only must still allow a non-FF merge commit.
    let three_way = Two::new(
        |root| {
            write(root, "new here", "x\n");
            save(root, "Here")
        },
        |root| write(root, "new there", "x\n"),
    );
    run(&three_way.root, &["config", "merge.ff", "only"]);
    let shown = three_way.preview().unwrap();
    assert!(!shown.forward && shown.blocked.is_none());
    assert_eq!(merge(&three_way.root, &three_way.id, &shown), Ok(Outcome::Merged));
    assert_eq!(said(&three_way.root, &["log", "-1", "--format=%P"]).split(' ').count(), 2);
}
#[::core::prelude::v1::test]
fn diff3_base_marker_and_dash_branch_and_rename_conflicts_work_safely() {
    let f = Fixture::new();
    let file = f.0.join("diff3");
    fs::write(&file, "a\n||||||| merged common ancestors\nbase\n=======\nb\n").unwrap();
    assert_eq!(marks(&file), Some(1));

    // Branch name starting with `-`.
    let dash = Two::new(|_| {}, |root| write(root, "dash-file", "x\n"));
    run(&dash.root, &["update-ref", "refs/heads/-weird", "side"]);
    let src = Source::local("-weird");
    let shown = preview(&dash.root, &dash.id, &src).unwrap();
    assert_eq!(merge(&dash.root, &dash.id, &shown), Ok(Outcome::Merged));
    assert!(dash.root.join("dash-file").exists());

    // Rename/delete conflict is detected, marked, and finished cleanly.
    let rd = Two::new(
        |root| {
            run(root, &["rm", "-q", "hello world"]);
            save(root, "delete")
        },
        |root| {
            run(root, &["mv", "hello world", "moved.txt"]);
        },
    );
    assert_eq!(rd.merge(), Ok(Outcome::Conflicts));
    let all = rd.conflicts();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].file, PathBuf::from("moved.txt"));
    assert_eq!(all[0].standing, Standing::Asks);
    assert!(finish(&rd.root, &rd.id).is_err());
    assert_eq!(resolve(&rd.root, &rd.id, Path::new("moved.txt")), Ok(()));
    assert_eq!(finish(&rd.root, &rd.id), Ok(()));
}
#[::core::prelude::v1::test]
fn failing_pre_merge_hook_returns_error_and_allows_abort() {
    use std::os::unix::fs::PermissionsExt;
    let two = Two::new(
        |root| {
            write(root, "new here", "x\n");
            save(root, "Here")
        },
        |root| write(root, "new there", "x\n"),
    );
    let hooks = two.root.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("pre-merge-commit");
    fs::write(&hook, "#!/bin/sh\necho 'hook blocked' >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    run(&two.root, &["config", "--unset", "core.hooksPath"]);
    let err = two.merge().unwrap_err();
    assert!(err.contains("hook blocked"), "{err}");
    assert!(heads(&two.root).is_some());
    assert_eq!(two.conflicts(), []);
    assert_eq!(abort(&two.root, &two.id), Ok(()));
    assert!(heads(&two.root).is_none());
}
