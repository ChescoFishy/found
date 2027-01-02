use super::*;
use git::{command, output};

pub(super) struct Fixture(pub PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Fixture {
    pub fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("found git test {} {n}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
    pub fn init(&self) -> PathBuf {
        let root = self.0.join("checkout");
        fs::create_dir(&root).unwrap();
        run(&root, &["init", "-b", "main"]);
        run(&root, &["config", "user.email", "test@example.invalid"]);
        run(&root, &["config", "user.name", "Test"]);
        run(&root, &["config", "commit.gpgsign", "false"]);
        run(&root, &["config", "core.hooksPath", "/dev/null"]);
        fs::write(root.join(".gitignore"), ".env\n").unwrap();
        fs::write(root.join("hello world"), "before\n").unwrap();
        run(&root, &["add", "."]);
        run(&root, &["commit", "-m", "start"]);
        root
    }
}
pub(super) fn run(root: &Path, args: &[&str]) {
    output(command(root).args(args)).unwrap();
}
pub(super) fn inspect(root: &Path) -> Repo {
    git::inspect(root, git::common(root).unwrap()).unwrap()
}

#[::core::prelude::v1::test]
fn lines_are_counted_since_the_last_commit() {
    assert_eq!(git::lines(b"3\t1\ta.rs\0-\t-\tb.png\x0020\t0\tc d.rs\0"), (23, 1));
    let f = Fixture::new();
    let root = f.init();
    fs::write(root.join("hello world"), "one\ntwo\n").unwrap();
    git::stage(&root, &["hello world".into()], true).unwrap();
    fs::write(root.join("hello world"), "one\ntwo\nthree\n").unwrap();
    fs::write(root.join("new"), "not known to Git\n").unwrap();
    let repo = inspect(&root);
    let tree = &repo.trees[0];
    assert_eq!((tree.changes.len(), tree.added, tree.removed), (2, 3, 1));
}
#[::core::prelude::v1::test]
fn a_look_gets_nothing_from_a_remote() {
    let f = Fixture::new();
    let root = f.init();
    let told = f.0.join("ran");
    let program = format!("touch '{}'; git-upload-pack", told.display());
    run(&root, &["remote", "add", "origin", f.0.join("none").to_str().unwrap()]);
    run(&root, &["config", "remote.origin.promisor", "true"]);
    run(&root, &["config", "remote.origin.uploadpack", &program]);
    run(&root, &["config", "extensions.partialClone", "origin"]);
    let remotes = root.join(".git/refs/remotes/origin");
    fs::create_dir_all(&remotes).unwrap();
    fs::write(remotes.join("gone"), format!("{}\n", "1".repeat(40))).unwrap();
    // This is what would have run it.
    let mut asks = command(&root);
    let _ = output(asks.args(["rev-list", "--count", "HEAD", "--not", "--remotes"]));
    assert!(fs::remove_file(&told).is_ok());
    inspect(&root);
    assert!(!told.exists());
}
#[::core::prelude::v1::test]
fn an_added_folder_is_a_project_or_has_some() {
    let f = Fixture::new();
    let root = f.init();
    let empty = f.0.join("empty");
    fs::create_dir(&empty).unwrap();
    let added = Added::sort(vec![root.clone(), f.0.clone(), empty.clone()]);
    assert_eq!(added.projects, [root]);
    assert_eq!(added.roots, std::slice::from_ref(&f.0));
    assert_eq!(added.empty, [empty]);
}
#[::core::prelude::v1::test]
fn groups_linked_worktrees_and_distinguishes_other_clones() {
    let f = Fixture::new();
    let root = f.init();
    let linked = f.0.join("linked tree");
    git::add(&root, "feature/one", Some("main"), &linked).unwrap();
    run(&root, &["branch", "not-in-use"]);
    let repo = inspect(&linked);
    assert_eq!(repo.branches.len(), 3);
    assert_eq!(repo.active_branches(), 2);
    assert_eq!(repo.id, git::common(&root).unwrap());
    assert_eq!(repo.trees.len(), 2);
    assert_eq!(repo.trees[1].branch, "feature/one");
    assert_eq!(repo.trees[1].root, linked);
    let other = f.0.join("clone");
    actions::clone_repo(root.to_str().unwrap(), &other).unwrap();
    assert_ne!(inspect(&other).id, repo.id);
    let (send, rx) = mpsc::channel();
    let (tx, events) = async_channel::unbounded();
    send.send(Request::Scan(1, vec![f.0.clone()], vec![linked]))
        .unwrap();
    drop(send);
    worker(rx, tx);
    assert_eq!(
        std::iter::from_fn(|| events.try_recv().ok())
            .filter(|e| matches!(e, Event::Found(_)))
            .count(),
        2
    );
}

#[::core::prelude::v1::test]
fn rename_worktree_only_changes_the_folder() {
    let f = Fixture::new();
    let root = f.init();
    let linked = f.0.join("linked");
    let id = git::common(&root).unwrap();
    git::add(&root, "feature/one", Some("HEAD"), &linked).unwrap();
    fs::write(linked.join("hello world"), "edited").unwrap();
    for name in ["", ".", "..", "../moved", "dir/file", "/absolute"] {
        assert!(actions::rename_destination(&linked, name).is_err());
    }
    assert!(git::move_worktree(&id, &linked, &root).is_err());
    let renamed = actions::rename_destination(&linked, "new name").unwrap();
    git::move_worktree(&id, &linked, &renamed).unwrap();
    assert!(!linked.exists());
    git::validate(&renamed, &id).unwrap();
    assert_eq!(inspect(&root).trees[1].branch, "feature/one");
    assert_eq!(
        fs::read_to_string(renamed.join("hello world")).unwrap(),
        "edited"
    );
}

#[::core::prelude::v1::test]
fn fork_preserves_index_working_files_and_source() {
    let f = Fixture::new();
    let root = f.init();
    let linked = f.0.join("linked");
    git::add(&root, "feature/one", Some("HEAD"), &linked).unwrap();
    run(&linked, &["commit", "--allow-empty", "-m", "only here"]);
    fs::write(linked.join("hello world"), "staged\n").unwrap();
    fs::write(linked.join("binary"), [0, 1, 2]).unwrap();
    run(&linked, &["add", "."]);
    fs::write(linked.join("hello world"), "unstaged\n").unwrap();
    fs::create_dir(linked.join("nested")).unwrap();
    fs::write(linked.join("nested/new file"), [0, 3, 4]).unwrap();
    std::os::unix::fs::symlink("hello world", linked.join("alias")).unwrap();
    fs::write(linked.join(".env"), "ignored").unwrap();
    let snapshot = |at: &Path| {
        [
            output(command(at).args(["rev-parse", "HEAD"])).unwrap(),
            output(command(at).args(["diff", "--cached", "--binary"])).unwrap(),
            output(command(at).args(["diff", "--binary"])).unwrap(),
            output(command(at).args(["status", "--porcelain", "-uall"])).unwrap(),
        ]
    };
    let before = snapshot(&linked);
    let fork = f.0.join("fork");
    git::fork_worktree(&linked, "feature/one-fork", &fork).unwrap();
    assert_eq!(snapshot(&linked), before);
    assert_eq!(snapshot(&fork), before);
    assert_eq!(fs::read(fork.join("nested/new file")).unwrap(), [0, 3, 4]);
    assert_eq!(
        fs::read_link(fork.join("alias")).unwrap(),
        Path::new("hello world")
    );
    assert!(!fork.join(".env").exists());
    git::check_branch(&fork, "feature/one-fork").unwrap();
    assert!(
        output(command(&root).args(["stash", "list"]))
            .unwrap()
            .is_empty()
    );
}

#[::core::prelude::v1::test]
fn fork_detached_checkout_keeps_the_source_detached() {
    let f = Fixture::new();
    let root = f.init();
    run(&root, &["switch", "--detach"]);
    let fork = f.0.join("fork");
    assert!(git::fork_worktree(&root, "main", &fork).is_err());
    assert!(!fork.exists());
    git::fork_worktree(&root, "fork", &fork).unwrap();
    let repo = inspect(&root);
    assert!(repo.trees[0].detached);
    assert_eq!(repo.trees[0].head, repo.trees[1].head);
    assert_eq!(repo.trees[1].branch, "fork");
    assert!(repo.trees[1].changes.is_empty());
}

#[::core::prelude::v1::test]
fn removal_checks_current_disk_state_including_ignored_files_and_locks() {
    let f = Fixture::new();
    let root = f.init();
    let linked = f.0.join("linked");
    let id = git::common(&root).unwrap();
    git::add(&root, "second", Some("HEAD"), &linked).unwrap();
    assert!(git::remove(&root, &id).is_err());
    assert!(git::remove(&linked, &f.0).is_err());
    for file in ["untracked", ".env"] {
        fs::write(linked.join(file), "contents").unwrap();
        assert!(git::remove(&linked, &id).is_err());
        assert!(linked.join(file).exists());
        fs::remove_file(linked.join(file)).unwrap();
    }
    fs::write(linked.join("hello world"), "changed").unwrap();
    assert!(git::remove(&linked, &id).is_err());
    run(&linked, &["restore", "hello world"]);
    output(command(&id).args(["worktree", "lock", "--"]).arg(&linked)).unwrap();
    assert!(git::remove(&linked, &id).is_err());
    output(command(&id).args(["worktree", "unlock", "--"]).arg(&linked)).unwrap();
    git::remove(&linked, &id).unwrap();
    assert!(!linked.exists());
    assert!(root.exists());
    git::add(&root, "second", None, &linked).unwrap();
    let moved = f.0.join("moved");
    output(
        command(&id)
            .args(["worktree", "move", "--"])
            .arg(&linked)
            .arg(&moved),
    )
    .unwrap();
    assert_eq!(inspect(&root).trees[1].root, moved);
    run(&moved, &["switch", "--detach"]);
    assert!(inspect(&root).trees[1].detached);
    assert_eq!(inspect(&root).active_branches(), 1);
    assert!(git::remove(&moved, &id).is_err());
    fs::remove_dir_all(&moved).unwrap();
    assert!(inspect(&root).trees[1].missing);
}

#[::core::prelude::v1::test]
fn changes_and_diffs_keep_literal_paths_and_both_versions_of_a_rename() {
    let f = Fixture::new();
    let root = f.init();
    let renamed = "src/name\nwith [glob]";
    fs::create_dir(root.join("src")).unwrap();
    run(&root, &["mv", "hello world", renamed]);
    let repo = inspect(&root);
    let tree = &repo.trees[0];
    let change = &tree.changes[0];
    assert_eq!(change.code, "R.");
    assert_eq!(change.from.as_deref(), Some(Path::new("hello world")));
    assert_eq!(change.file, Path::new(renamed));
    assert_eq!(tree.mark(&root.join("src")), Some("●"));
    assert_eq!(tree.mark(&root.join(renamed)), Some("R"));
    assert!(git::diff(&root, change).unwrap().contains("rename from"));
    fs::write(root.join(renamed), "after\n").unwrap();
    assert!(git::diff(&root, change).unwrap().contains("+after"));
    let files = vec![PathBuf::from(renamed), "hello world".into()];
    git::stage(&root, &files, false).unwrap();
    git::stage(&root, &files, true).unwrap();
    let literal = root.join(":(glob)*");
    fs::write(&literal, "x").unwrap();
    fs::write(root.join("extra"), "another").unwrap();
    git::stage(&root, std::slice::from_ref(&literal), true).unwrap();
    let repo = inspect(&root);
    assert_eq!(repo.trees[0].mark(&literal), Some("A"));
    assert_eq!(repo.trees[0].mark(&root.join("extra")), Some("?"));
    git::stage(&root, &[literal], false).unwrap();
}

#[::core::prelude::v1::test]
fn discovery_skips_build_trees_symlinks_and_nested_git_internals() {
    let f = Fixture::new();
    let root = f.init();
    fs::create_dir_all(root.join("nested/.git")).unwrap();
    fs::create_dir_all(f.0.join("node_modules/library/.git")).unwrap();
    std::os::unix::fs::symlink(&root, f.0.join("alias")).unwrap();
    assert_eq!(discover(vec![f.0.clone()]), (vec![root], false));
}

#[::core::prelude::v1::test]
fn creation_refuses_duplicates_invalid_branches_and_env_overwrites() {
    let f = Fixture::new();
    let root = f.init();
    let linked = f.0.join("work");
    for name in ["-b", "../other", "bad name", "@{-1}"] {
        assert!(git::add(&root, name, Some("HEAD"), &linked).is_err());
    }
    assert!(git::add(&root, "main", None, &linked).is_err());
    git::add(&root, "work", Some("HEAD"), &linked).unwrap();
    assert!(git::add(&root, "extra", Some("HEAD"), &linked).is_err());
    fs::write(root.join(".env"), "first").unwrap();
    actions::copy_env(&root, &linked).unwrap();
    fs::write(root.join(".env"), "second").unwrap();
    assert!(actions::copy_env(&root, &linked).is_err());
    assert_eq!(fs::read_to_string(linked.join(".env")).unwrap(), "first");
}

#[::core::prelude::v1::test]
fn remote_links_exclude_credentials_queries_and_local_schemes() {
    for raw in [
        "https://user:token@example.org/team/r.git?secret=1#other",
        "git@example.org:team/r.git",
        "ssh://git@example.org/team/r.git",
    ] {
        assert_eq!(
            git::web_url(raw).as_deref(),
            Some("https://example.org/team/r")
        );
    }
    assert!(git::web_url("file:///tmp/repo").is_none());
    assert!(git::web_url("custom://example.org/app").is_none());
}

#[::core::prelude::v1::test]
fn status_parser_handles_divergence_and_conflicts() {
    let mut tree = Tree::default();
    git::changes(
        &mut tree,
        b"# branch.ab +12 -7\0u UU N... 100644 100644 100644 100644 a b c path with spaces\0",
    );
    assert_eq!((tree.ahead, tree.behind), (12, 7));
    assert_eq!(tree.changes[0].file, Path::new("path with spaces"));
    assert_eq!(tree.changes[0].code, "UU");
}

#[::core::prelude::v1::test]
fn empty_repository_can_stage_and_unstage_before_its_first_commit() {
    let f = Fixture::new();
    run(&f.0, &["init", "-b", "main"]);
    let file = f.0.join("new file");
    fs::write(&file, "new").unwrap();
    git::stage(&f.0, std::slice::from_ref(&file), true).unwrap();
    assert_eq!(inspect(&f.0).trees[0].mark(&file), Some("A"));
    git::stage(&f.0, std::slice::from_ref(&file), false).unwrap();
    assert_eq!(inspect(&f.0).trees[0].mark(&file), Some("?"));
    assert!(file.exists());
}

#[::core::prelude::v1::test]
fn project_settings_and_status_survive_refresh() {
    let f = Fixture::new();
    let root = f.init();
    let env = root.join(".env");
    fs::write(&env, "test").unwrap();
    let repo = inspect(&root);
    let mut prefs = Preferences::default();
    prefs.labels.insert(
        repo.id.clone(),
        Label {
            group: "Samples".into(),
            alias: "Library".into(),
        },
    );
    prefs.pins.push(repo.id.clone());
    let mut index = Index {
        prefs: Arc::new(serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap()),
        repos: vec![Arc::new(repo)],
        ..Default::default()
    };
    index.sort();
    index.reindex();
    assert!(index.has_root(&root));
    assert!(!index.has_root(&root.with_file_name("checkout-sibling")));
    assert_eq!(
        index.destinations().next(),
        Some(("Library  /  main".into(), root.clone()))
    );
    let env_entry = Entry::read(env.clone()).unwrap();
    assert_eq!(index.row_decoration(&env_entry, &root), (true, None));
    assert_eq!(index.for_dir(&root).row_decoration(&env_entry), (true, None));
    let modified = root.join("hello world");
    fs::write(&modified, "edited").unwrap();
    let repo2 = inspect(&root);
    index.repos = vec![Arc::new(repo2)];
    index.reindex();
    let mod_entry = Entry::read(modified).unwrap();
    assert_eq!(index.row_decoration(&mod_entry, &root), (false, Some("M")));
    assert_eq!(index.for_dir(&root).row_decoration(&mod_entry), (false, Some("M")));
    Arc::make_mut(&mut index.prefs).decorations = false;
    assert_eq!(index.row_decoration(&mod_entry, &root), (false, None));
    assert_eq!(index.row_decoration(&env_entry, &root), (true, None));
    Arc::make_mut(&mut index.prefs).dim_ignored = false;
    assert_eq!(index.row_decoration(&env_entry, &root), (false, None));
    assert_eq!(index.repo_state(&root), (true, false));
    assert_eq!(
        index.repo_state(&root.with_file_name("checkout-sibling")),
        (false, false)
    );
    assert!(index.at(&root).unwrap().1.changes.len() == 1);
    assert!(index.at(&root.with_file_name("checkout-sibling")).is_none());
    Arc::make_mut(&mut index.prefs)
        .excluded
        .insert(index.repos[0].id.clone());
    index.reindex();
    assert_eq!(index.destinations().count(), 0);
    assert!(index.at(&root).is_some());
}

#[::core::prelude::v1::test]
fn local_remote_supports_switch_commit_fetch_pull_and_non_forced_push() {
    let f = Fixture::new();
    let root = f.init();
    let upstream = f.0.join("remote.git");
    output(command(&root).args(["clone", "--bare", "."]).arg(&upstream)).unwrap();
    output(
        command(&root)
            .args(["remote", "add", "origin"])
            .arg(&upstream),
    )
    .unwrap();
    run(&root, &["branch", "extra"]);
    run(&root, &["switch", "--", "extra"]);
    assert_eq!(inspect(&root).trees[0].branch, "extra");
    run(&root, &["commit", "--allow-empty", "-m", "never pushed"]);
    // Without anything from the remote there is nothing to compare it with.
    assert_eq!(inspect(&root).trees[0].ahead, 0);
    let before = inspect(&root).refs;
    assert_eq!(inspect(&root).refs, before);
    run(&root, &["fetch"]);
    assert_eq!(inspect(&root).trees[0].ahead, 1);
    assert_ne!(inspect(&root).refs, before);
    assert!(git::check_branch(&root, "main").is_err());
    git::check_branch(&root, "extra").unwrap();
    run(&root, &["switch", "--", "main"]);
    run(&root, &["fetch"]);
    run(&root, &["branch", "--set-upstream-to=origin/main", "main"]);
    let copy = f.0.join("copy");
    actions::clone_repo(upstream.to_str().unwrap(), &copy).unwrap();
    fs::write(root.join("hello world"), "published to local fixture").unwrap();
    git::stage(&root, &["hello world".into()], true).unwrap();
    run(&root, &["commit", "-m", "local test"]);
    assert_eq!(inspect(&root).trees[0].ahead, 1);
    run(&root, &["push", "--no-force"]);
    run(&copy, &["fetch"]);
    assert_eq!(inspect(&copy).trees[0].behind, 1);
    run(&copy, &["pull", "--ff-only"]);
    assert_eq!(inspect(&copy).trees[0].head, inspect(&root).trees[0].head);
}

#[::core::prelude::v1::test]
fn streaming_diff_truncates_on_utf8_boundary_and_respects_cancellation() {
    let f = Fixture::new();
    let root = f.init();
    // Large multi-byte UTF-8 change exceeding the 256 KiB diff budget.
    let big = "éñ日本語🦀 line of text\n".repeat(16_000);
    fs::write(root.join("hello world"), &big).unwrap();
    git::stage(&root, &["hello world".into()], true).unwrap();
    // Also make an unstaged edit; staged already hits CAP so unstaged is skipped.
    fs::write(root.join("hello world"), format!("{big}extra-unstaged-marker\n")).unwrap();
    let repo = inspect(&root);
    let change = &repo.trees[0].changes[0];
    assert!(repo.trees[0].has_staged);
    let out = git::diff(&root, change).unwrap();
    assert!(out.ends_with(&tr("Preview truncated")));
    assert!(!out.contains('\u{FFFD}'));
    assert!(!out.contains("extra-unstaged-marker"));

    // Cancellation stops before spawning git diff.
    let leash = archive::Leash::default();
    let stop = leash.stop();
    drop(leash);
    assert!(git::diff_with_stop(&root, change, &stop).is_err());
}

#[::core::prelude::v1::test]
fn validate_and_multi_worktree_inspect_work_with_merged_rev_parse() {
    let f = Fixture::new();
    let root = f.init();
    let id = git::common(&root).unwrap();
    let sub = root.join("sub");
    fs::create_dir(&sub).unwrap();
    git::validate(&root, &id).unwrap();
    assert!(git::validate(&sub, &id).is_err());
    assert!(git::validate(&root, &f.0).is_err());

    let wt1 = f.0.join("wt1");
    let wt2 = f.0.join("wt2");
    git::add(&root, "b1", Some("HEAD"), &wt1).unwrap();
    git::add(&root, "b2", Some("HEAD"), &wt2).unwrap();
    fs::write(wt1.join("hello world"), "wt1\n").unwrap();
    fs::write(wt2.join("new.txt"), "wt2\n").unwrap();
    let repo = inspect(&root);
    assert_eq!(repo.trees.len(), 3);
    assert!(!repo.trees[0].short_root.is_empty());
    assert_eq!(repo.trees[1].summary(), "1 file");
    assert_eq!(repo.trees[2].summary(), "1 file");
    assert!(!repo.trees[2].has_staged);
}

#[::core::prelude::v1::test]
fn manual_project_order_survives_partial_scans_and_does_not_pin_or_move_folders() {
    let f = Fixture::new();
    let original = f.init();
    let clone = f.0.join("another");
    actions::clone_repo(original.to_str().unwrap(), &clone).unwrap();
    let a = Arc::new(inspect(&original));
    let b = Arc::new(inspect(&clone));
    let mut index = Index {
        repos: vec![b.clone(), a.clone()],
        ..Default::default()
    };
    let order = index.moved_order(&a.id, Some(&b.id));
    let prefs = Preferences {
        order,
        ..Default::default()
    };
    index.prefs = Arc::new(serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap());
    index.repos.clear();
    index.repos.push(b.clone());
    index.sort();
    index.repos.push(a.clone());
    index.sort();
    index.reindex();
    assert_eq!(index.listed().next().unwrap().id, a.id);
    assert!(!index.is_pinned(&a.id));
    assert_eq!(index.moved_order(&a.id, None), [b.id.clone(), a.id.clone()]);
    assert!(clone.is_dir() && original.is_dir());
    Arc::make_mut(&mut index.prefs).pin(b.id.clone(), true);
    index.sort();
    assert_eq!(index.listed().next().unwrap().id, b.id);
}

#[::core::prelude::v1::test]
fn project_results_are_real_checkout_folders_and_filter_by_branch_and_alias() {
    let f = Fixture::new();
    let root = f.init();
    let linked = f.0.join("linked tree");
    git::add(&root, "feature/one", Some("main"), &linked).unwrap();
    let repo = Arc::new(inspect(&root));
    let mut index = Index {
        repos: vec![repo.clone()],
        ..Default::default()
    };
    Arc::make_mut(&mut index.prefs).labels.insert(
        repo.id.clone(),
        Label {
            alias: "Library".into(),
            group: "Tools".into(),
        },
    );
    index.reindex();
    let stop = archive::Stop::default();
    let list = |index: &Index, query: &str, open: &[&PathBuf]| {
        let open = open.iter().map(|p| p.to_path_buf()).collect();
        index.entries(query, &open, None, &stop)
    };
    // A project is one row, with all of its places below it once it is open.
    let paths = |rows: &[Entry]| rows.iter().map(|e| e.path.clone()).collect::<Vec<_>>();
    assert_eq!(paths(&list(&index, "", &[])), std::slice::from_ref(&root));
    let rows = list(&index, "", &[&root]);
    assert_eq!(paths(&rows), [root.clone(), root.clone(), linked.clone()]);
    let parts = |rows: &[Entry]| {
        let part = |j| index.row_of(rows, j).unwrap();
        (0..rows.len()).map(|j| (part(j).part, part(j).nested(&rows[..j], &index))).collect::<Vec<_>>()
    };
    assert_eq!(parts(&rows), [(Part::Title, false), (Part::Place, true), (Part::Place, true)]);
    let kinds: Vec<_> = (0..rows.len())
        .map(|j| index.row_of(&rows, j).unwrap().part.kind())
        .collect();
    assert_eq!(kinds, [tr("Project"), tr("Worktree"), tr("Worktree")]);
    assert_eq!(Part::Alone.kind(), tr("Project"));
    // One that was looked for has no title above it.
    assert_eq!(parts(&rows[2..]), [(Part::Place, false)]);
    assert_eq!(index.row_of(&rows, 0).unwrap().worktrees, 1);
    let title = |path, nested| index.project_title(path, nested).unwrap();
    assert_eq!([title(&linked, true), title(&linked, false)], ["linked tree", "Library  /  linked tree"]);
    assert_eq!([title(&root, true), title(&root, false)], [name(&root), "Library".into()]);
    // The size of a project is that of all its places, each measured once.
    std::fs::write(root.join("large"), vec![7; 300_000]).unwrap();
    std::fs::write(linked.join("large"), vec![7; 200_000]).unwrap();
    assert_eq!(index.unmeasured(&rows), index.unmeasured(&rows[..1]));
    let mut places = vec![root.clone(), linked.clone()];
    places.sort();
    assert_eq!(index.unmeasured(&rows), places);
    let measure = |root: &Path| {
        index.measure(&[root.to_owned()], true, &found_core::job::State::default());
    };
    let nested = linked.join("subdir");
    fs::create_dir(&nested).unwrap();
    let future = std::time::SystemTime::now() + Duration::from_secs(3600);
    fs::File::create(nested.join("changed")).unwrap().set_modified(future).unwrap();
    measure(&linked);
    let half = &index.measured(&rows)[0];
    assert!(half.size_estimated && half.size.unwrap() >= 200_000);
    measure(&root);
    let all = index.measured(&rows);
    assert!(!all[0].size_estimated && index.unmeasured(&rows).is_empty());
    assert_eq!(all[0].size.unwrap(), all[1].size.unwrap() + all[2].size.unwrap());
    assert_eq!(all[0].modified, all[2].modified);
    assert!(all[1].modified < all[2].modified);
    let closed = list(&index, "", &[]);
    assert_eq!(closed[0].modified, all[0].modified);
    assert_eq!(closed[0].size, all[0].size);
    // What is only in a worktree is still a change of the project.
    std::fs::remove_file(root.join("large")).unwrap();
    index.repos = vec![Arc::new(inspect(&root))];
    index.reindex();
    assert_eq!(paths(&list(&index, "git:changed", &[])), std::slice::from_ref(&root));
    assert!(list(&index, "git:clean", &[]).is_empty());
    let entries = list(&index, "LIBRARY tools feature", &[]);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, linked);
    assert_eq!(entries[0].name, "linked tree");
    assert!(entries[0].is_folder());
    Arc::make_mut(&mut index.prefs)
        .excluded
        .insert(repo.id.clone());
    assert!(list(&index, "", &[]).is_empty());
}

#[::core::prelude::v1::test]
fn historical_diffs_use_committed_bytes_even_for_new_and_renamed_files() {
    let fixture = Fixture::new();
    let root = fixture.init();
    let stop = archive::Stop::default();
    let list = |revision: &str| git::commit_files(&root, revision, &stop).unwrap();
    let files = list("HEAD");
    let hello = files
        .iter()
        .find(|f| f.file == Path::new("hello world"))
        .unwrap();
    let patch = git::commit_patch(&root, "HEAD", hello, &stop).unwrap();
    let diff = inspector::parse_commit(&patch, "hello world").unwrap();
    assert_eq!((diff.added, diff.removed), (1, 0));

    let renamed = "literal\t[*]\nname";
    run(&root, &["mv", "hello world", renamed]);
    fs::write(root.join("binary"), b"\0test").unwrap();
    run(&root, &["add", "."]);
    run(&root, &["commit", "-m", "renamed"]);
    let files = list("HEAD");
    assert_eq!(files.len(), 2);
    let moved = files.iter().find(|f| f.file == Path::new(renamed)).unwrap();
    assert_eq!(moved.from.as_deref(), Some(Path::new("hello world")));
    assert_eq!(moved.counts, Some((0, 0)));
    assert!(
        files
            .iter()
            .any(|f| f.file == Path::new("binary") && f.counts.is_none())
    );
    fs::write(root.join(renamed), "after\n").unwrap();
    run(&root, &["commit", "-am", "changed"]);
    fs::write(root.join(renamed), "uncommitted\n").unwrap();
    let files = list("HEAD");
    assert_eq!(files[0].counts, Some((1, 1)));
    let patch = git::commit_patch(&root, "HEAD", &files[0], &stop).unwrap();
    assert!(patch.contains("-before\n+after") && !patch.contains("uncommitted"));
}

#[::core::prelude::v1::test]
fn merge_changes_are_relative_to_the_first_parent() {
    let fixture = Fixture::new();
    let root = fixture.init();
    run(&root, &["switch", "-c", "side"]);
    fs::write(root.join("side"), "other\n").unwrap();
    run(&root, &["add", "."]);
    run(&root, &["commit", "-m", "side"]);
    run(&root, &["switch", "main"]);
    fs::write(root.join("hello world"), "after\n").unwrap();
    run(&root, &["commit", "-am", "main"]);
    run(&root, &["merge", "--no-ff", "-m", "both", "side"]);
    let stop = archive::Stop::default();
    let files = git::commit_files(&root, "HEAD", &stop).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file, Path::new("side"));
    let patch = git::commit_patch(&root, "HEAD", &files[0], &stop).unwrap();
    assert!(patch.contains("+other"));
    run(&root, &["commit", "--allow-empty", "-m", "empty"]);
    assert!(git::commit_files(&root, "HEAD", &stop).unwrap().is_empty());
}

#[::core::prelude::v1::test]
fn changes_are_push_pull_files_and_lines_in_this_order() {
    use ui::{Mark::*, Sum};
    let sum = Sum {
        files: 5,
        added: 8,
        removed: 2,
        ahead: 3,
        behind: 1,
    };
    assert_eq!(sum.marks().collect::<Vec<_>>(), [Push(3), Pull(1), Files(5), Added(8), Removed(2)]);
    let sum = Sum { ahead: 0, removed: 0, ..sum };
    assert_eq!(sum.marks().collect::<Vec<_>>(), [Pull(1), Files(5), Added(8)]);
    assert_eq!(Sum::default().marks().count(), 0);
    let carrots = Sum { files: 1, removed: 5, ..Default::default() };
    assert_eq!(carrots.marks().collect::<Vec<_>>(), [Files(1), Removed(5)]);
    let roblox = Sum { files: 6, added: 49, removed: 2, ..Default::default() };
    assert_eq!(roblox.marks().collect::<Vec<_>>(), [Files(6), Added(49), Removed(2)]);
}

#[::core::prelude::v1::test]
fn counts_over_the_list_include_what_is_to_pull() {
    let f = Fixture::new();
    let root = f.init();
    let other = f.0.join("other");
    actions::clone_repo(root.to_str().unwrap(), &other).unwrap();
    run(&root, &["commit", "--allow-empty", "-m", "theirs"]);
    run(&other, &["config", "user.email", "test@example.invalid"]);
    run(&other, &["config", "user.name", "Test"]);
    run(&other, &["config", "commit.gpgsign", "false"]);
    run(&other, &["commit", "--allow-empty", "-m", "ours"]);
    run(&other, &["fetch"]);
    let mut index = Index {
        repos: vec![Arc::new(inspect(&other))],
        ..Default::default()
    };
    index.reindex();
    let counts = index.counts();
    let all: Vec<_> = counts.iter().map(|c| (c.sign, c.n)).collect();
    assert_eq!(
        all,
        [(ui::PROJECTS, 1), (ui::BRANCH, 1), ("↑", 1), ("↓", 1)]
    );
}

#[::core::prelude::v1::test]
fn counts_lose_their_words_one_by_one_from_the_end() {
    // With words and without, and 14 points between two of them.
    let worded = |room| ui::worded(&[(60., 20.), (80., 30.), (50., 25.)], room);
    assert_eq!(worded(218.), 3);
    assert_eq!(worded(217.), 2);
    assert_eq!(worded(193.), 2);
    assert_eq!(worded(192.), 1);
    assert_eq!(worded(143.), 1);
    assert_eq!(worded(142.), 0);
    assert_eq!(worded(10.), 0);
}

fn come_across(home: &Path, others: &[PathBuf]) -> Vec<find::Candidate> {
    let mut all = vec![];
    find::look_through(home, others, |news| {
        if let find::News::Found(one) = news {
            all.push(one)
        }
        true
    });
    all
}
#[::core::prelude::v1::test]
fn a_search_of_the_home_reads_what_git_would_say() {
    let f = Fixture::new();
    let root = f.init();
    let deep = f.0.join("Documents/a/b/c/d/e/f/deep");
    for skipped in ["Library/x", "node_modules/y", ".cache/z", "Tool.app/w"] {
        fs::create_dir_all(f.0.join(skipped).join(".git")).unwrap();
        fs::write(f.0.join(skipped).join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    }
    fs::create_dir_all(&deep).unwrap();
    run(&deep, &["init", "-b", "topic/one"]);
    // Only the top of the home has a Library that is none of ours.
    fs::create_dir_all(f.0.join("Documents/Library")).unwrap();
    run(&f.0.join("Documents/Library"), &["init", "-b", "main"]);
    let work = f.0.join("Aside/work");
    fs::create_dir_all(f.0.join("Aside")).unwrap();
    git::add(&root, "side", Some("HEAD"), &work).unwrap();
    let mut all = come_across(&f.0, &[root.clone(), f.0.join("not there")]);
    all.sort_by(|a, b| a.root.cmp(&b.root));
    let found: Vec<_> = all
        .iter()
        .map(|c| (c.root.clone(), c.branch.as_deref().unwrap(), c.worktrees))
        .collect();
    assert_eq!(found.len(), 3, "{found:?}");
    assert_eq!(found[0], (f.0.join("Documents/Library"), "main", 0));
    assert_eq!(found[1], (deep, "topic/one", 0));
    // Once, for the project, whichever of its folders came first.
    assert_eq!((&found[2].0, found[2].2), (&root, 1));
    for one in &all {
        assert_eq!(one.id, git::common(&one.root).unwrap());
    }
    let from_work = find::candidate(&work).unwrap();
    assert_eq!((from_work.root, from_work.branch.as_deref()), (root.clone(), Some("side")));
    fs::remove_dir_all(&work).unwrap();
    assert_eq!(find::candidate(&root).unwrap().worktrees, 0);
}
#[::core::prelude::v1::test]
fn a_search_ends_when_told_and_believes_no_strange_file() {
    let f = Fixture::new();
    f.init();
    let mut told = 0;
    find::look_through(&f.0, &[], |_| {
        told += 1;
        false
    });
    assert_eq!(told, 1);
    let strange = f.0.join("strange");
    fs::create_dir(&strange).unwrap();
    for text in ["", "gitdir: ../nowhere", "gitdir: /", &"x".repeat(9000)] {
        fs::write(strange.join(".git"), text).unwrap();
        assert_eq!(find::candidate(&strange), None, "{}", text.len());
    }
    assert_eq!(come_across(&f.0, &[]).len(), 1);
}
#[::core::prelude::v1::test]
fn everything_found_is_chosen_until_taken_out() {
    let one = |n: &str| find::Candidate {
        id: n.into(),
        root: n.into(),
        branch: None,
        worktrees: 0,
    };
    let mut search = find::Search::default();
    search.found = vec![one("a"), one("b"), one("c")];
    assert_eq!(search.chosen(), 3);
    search.toggle(Path::new("b"));
    assert_eq!(search.chosen(), 2);
    search.toggle_all();
    assert_eq!(search.chosen(), 3);
    search.toggle_all();
    assert_eq!(search.chosen(), 0);
}

#[::core::prelude::v1::test]
fn branch_lifecycle_stage_all_discard_and_part_diffs() {
    let f = Fixture::new();
    let root = f.init();
    // Create, rename, and safely delete a local branch.
    git::create_branch(&root, "feature/ux", "HEAD").unwrap();
    assert_eq!(inspect(&root).trees[0].branch, "feature/ux");
    git::rename_branch(&root, "feature/ux", "feature/interconnected").unwrap();
    assert_eq!(inspect(&root).trees[0].branch, "feature/interconnected");
    run(&root, &["switch", "--", "main"]);
    git::delete_branch(&root, "feature/interconnected").unwrap();
    assert!(!inspect(&root)
        .branches
        .iter()
        .any(|b| b == "feature/interconnected"));

    // Checkout a remote-only branch creates a tracking local branch.
    let hub = f.0.join("hub.git");
    run(&root, &["branch", "remote-only"]);
    run(&root, &["clone", "--bare", ".", hub.to_str().unwrap()]);
    run(&root, &["branch", "-D", "remote-only"]);
    run(&root, &["remote", "add", "origin", hub.to_str().unwrap()]);
    run(&root, &["fetch"]);
    let local = git::checkout_remote(&root, "origin/remote-only").unwrap();
    assert_eq!(local, "remote-only");
    assert_eq!(inspect(&root).trees[0].branch, "remote-only");

    // Stage all, unstage all, partial staged/unstaged diff, and discard tracked edits.
    fs::write(root.join("hello world"), "staged line\n").unwrap();
    git::stage_all(&root, true).unwrap();
    fs::write(root.join("hello world"), "staged line\nunstaged line\n").unwrap();
    fs::write(root.join("brand-new.txt"), "untracked\n").unwrap();
    let repo = inspect(&root);
    let tree = &repo.trees[0];
    let hw = tree
        .changes
        .iter()
        .find(|c| c.file == Path::new("hello world"))
        .unwrap();
    assert!(hw.is_staged() && hw.is_unstaged());
    assert_eq!((hw.staged_mark(), hw.unstaged_mark()), ("M", "M"));
    let stop = archive::Stop::default();
    let staged_diff = git::diff_part_with_stop(&root, hw, true, &stop).unwrap();
    let unstaged_diff = git::diff_part_with_stop(&root, hw, false, &stop).unwrap();
    assert!(staged_diff.contains("+staged line") && !staged_diff.contains("+unstaged line"));
    assert!(unstaged_diff.contains("+unstaged line"));

    // Untracked files cannot be discarded; tracked unstaged changes can.
    let new_file = tree
        .changes
        .iter()
        .find(|c| c.file == Path::new("brand-new.txt"))
        .unwrap();
    assert!(new_file.is_untracked());
    assert!(git::discard_file(&root, new_file).is_err());
    git::discard_file(&root, hw).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("hello world")).unwrap(),
        "staged line\n"
    );
    git::stage_all(&root, false).unwrap();
    assert!(!inspect(&root).trees[0].has_staged);
}

#[::core::prelude::v1::test]
fn commit_urls_and_project_tabs_behave_consistently() {
    assert_eq!(
        git::commit_url("https://github.com/org/repo", "abcdef123456").as_deref(),
        Some("https://github.com/org/repo/commit/abcdef123456")
    );
    assert_eq!(
        git::commit_url("https://gitlab.com/org/repo", "abcdef123456").as_deref(),
        Some("https://gitlab.com/org/repo/-/commit/abcdef123456")
    );
    assert_eq!(
        git::commit_url("https://bitbucket.org/org/repo", "abcdef123456").as_deref(),
        Some("https://bitbucket.org/org/repo/commits/abcdef123456")
    );
    assert_eq!(git::commit_url("https://github.com/org/repo", "not-hex!"), None);

    let mut prefs = Preferences::default();
    assert_eq!(prefs.project_tab(), ProjectTab::Map);
    for tab in [
        ProjectTab::History,
        ProjectTab::Contents,
        ProjectTab::Changes,
        ProjectTab::Map,
    ] {
        prefs.set_project_tab(tab);
        assert_eq!(prefs.project_tab(), tab);
    }
}
/// How long the real home takes: cargo test the_real_home -- --ignored --nocapture
#[::core::prelude::v1::test]
#[ignore]
fn the_real_home_is_quick() {
    let start = Instant::now();
    let (mut folders, mut found) = (0, 0);
    find::look_through(&home(), &[home().join(".t3/projects")], |news| {
        match news {
            find::News::Looking(_) => folders += 1,
            find::News::Found(one) => {
                println!("{}", one.root.display());
                found += 1
            }
        }
        true
    });
    println!("{found} projects in {folders} folders, {:?}", start.elapsed());
}
