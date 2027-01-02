use super::*;
use git::{command, output};
use locale::trf;

pub(super) fn absolute(value: &str) -> git::Result<PathBuf> {
    let list = paths::candidates(value, None);
    // Prefer an existing path first, otherwise the unescaped shell candidate.
    list.iter()
        .find(|p| p.exists())
        .cloned()
        .or_else(|| list.into_iter().last())
        .ok_or_else(|| tr("Enter an absolute folder path."))
}

pub(super) fn rename_destination(root: &Path, folder: &str) -> git::Result<PathBuf> {
    if matches!(folder, "" | "." | "..") || folder.contains(['/', '\0']) || root.parent().is_none()
    {
        return Err(tr("Enter a single folder name."));
    }
    Ok(root.with_file_name(folder))
}

pub(super) fn destination(
    parent: &Path,
    root: &Path,
    branch: &str,
    custom: Option<&Path>,
) -> PathBuf {
    let directory = custom
        .map(Path::to_owned)
        .unwrap_or_else(|| parent.join(root.file_name().unwrap_or_default()));
    directory.join(branch.replace('/', "-"))
}

pub(super) fn copy_env(root: &Path, to: &Path) -> git::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = root.join(".env");
    let copy = || -> std::io::Result<()> {
        let mut src = fs::File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(file)?;
        if !src.metadata()?.is_file() {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        let mut dst = fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(to.join(".env"))?;
        std::io::copy(&mut src, &mut dst)?;
        Ok(())
    };
    copy().map_err(|e| trf("Worktree created. Could not copy .env (%@).", &[&e]))
}

pub(super) fn clone_repo(url: &str, dest: &Path) -> git::Result<()> {
    let valid = url.starts_with("git@")
        || url.starts_with('/')
        || url::Url::parse(url)
            .is_ok_and(|u| matches!(u.scheme(), "https" | "ssh" | "http" | "file"));
    if !valid {
        return Err(tr("Use an HTTPS or SSH URL, or a local path."));
    }
    if fs::symlink_metadata(dest).is_ok() {
        return Err(tr("Choose a new folder that does not exist yet."));
    }
    output(command(&home()).args(["clone", "--", url]).arg(dest))?;
    Ok(())
}

impl Browser {
    pub(super) fn open_tree(&mut self, to: PathBuf, mode: &str, w: &mut Window, cx: &mut Cx) {
        let current = self.pane().path().to_owned();
        let relative = self
            .projects
            .index
            .at(&current)
            .and_then(|(r, t)| {
                (r.trees.iter().any(|other| other.root == to) && t.root != to)
                    .then(|| current.strip_prefix(&t.root).ok())
                    .flatten()
            })
            .map(Path::to_owned);
        self.dismiss(w, cx);
        if mode == "beside" {
            self.run(
                if self.panes.len() == 1 {
                    "Two Panes"
                } else {
                    "Other Pane"
                },
                w,
                cx,
            );
        }
        if mode == "tab" {
            return self.new_tab(to, cx);
        }
        if mode == "behind" {
            return self.new_tab_behind(to, cx);
        }
        if let Some(path) = relative.filter(|p| !p.as_os_str().is_empty()) {
            let ticket = self.pane().ticket;
            let task = cx.background_executor().spawn(async move {
                let child = to.join(path);
                if child.is_dir() { child } else { to }
            });
            cx.spawn(async move |this, cx| {
                let path = task.await;
                this.update(cx, |app, cx| {
                    if app.pane().ticket == ticket {
                        app.go(path, cx)
                    }
                })
                .ok();
            })
            .detach();
        } else {
            self.go(to, cx)
        }
    }

    pub(super) fn target_tree(&mut self, path: &Path) {
        self.projects.target = path.to_owned();
        self.projects.id = self
            .projects
            .index
            .at(path)
            .map_or_default(|(r, _)| r.id.clone());
    }

    pub(super) fn form(
        &mut self,
        action: &'static str,
        detail: String,
        first: (&'static str, String),
        second: (&'static str, String),
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let s = &mut self.projects;
        s.branch = s.index.at(&s.target).map(|(_, tree)| tree.branch.clone());
        s.action = action;
        s.description = detail;
        s.input = first.0;
        s.other = second.0;
        s.existing = false;
        s.copy_env = false;
        s.destination = None;
        s.open_editor = false;
        self.panel = "Git Form";
        if !second.0.is_empty() {
            self.other.update(cx, |input, cx| {
                input.hint(tr(second.0));
                input.set(second.1, 0, w, cx)
            });
        }
        if !first.0.is_empty() {
            self.prompt("Git Form", first.1, w, cx);
            self.input.update(cx, |input, _| input.hint(tr(first.0)));
        } else {
            w.focus(&self.focus, cx)
        }
        cx.notify()
    }

    pub fn project_action(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) -> bool {
        let no = ("", String::new());
        match cmd {
            "Projects" => self.browse_projects(w, cx),
            "Refresh Projects" => refresh(cx),
            "Find Projects" => cx.defer(intro::find),
            changed::ONLY => self.only_action(cx),
            "Show Hidden Projects" => self.configure(cx, |p| p.excluded.clear()),
            "Developer Settings" => cx.defer(|cx| Browser::open_settings("Git", cx)),
            "Add Project" => self.choose_folders(true, w, cx, |app, folders, cx| {
                app.add_projects(folders, cx)
            }),
            "Add Scan Folder" => self.choose_folders(true, w, cx, |app, folders, cx| {
                app.configure(cx, |p| {
                    for dir in folders {
                        if !p.roots.contains(&dir) {
                            p.roots.push(dir);
                        }
                    }
                });
                refresh(cx);
            }),
            "Clone Repository" => self.form(
                cmd,
                tr("Leave the destination empty to use the default projects folder."),
                ("Repository URL", String::new()),
                ("Destination", String::new()),
                w,
                cx,
            ),
            "Initialize Repository" => {
                if self.pane().find.projects {
                    return true;
                }
                let path = self.pane().path().to_owned();
                self.target_tree(&path);
                self.form(cmd, paths::short(&path), no.clone(), no, w, cx)
            }
            "Developer Folders" => {
                let p = &self.projects.index.prefs;
                self.form(
                    cmd,
                    String::new(),
                    ("Projects folder", paths::short(&p.projects)),
                    ("Worktrees folder", paths::short(&p.worktrees)),
                    w,
                    cx,
                )
            }
            "Developer Apps" => {
                let p = &self.projects.index.prefs;
                self.form(
                    cmd,
                    String::new(),
                    ("Editor", p.editor.clone()),
                    ("Terminal", p.terminal.clone()),
                    w,
                    cx,
                )
            }
            "Target Commit" => self.tree_action("Commit Staged", w, cx),
            "Target History" => self.tree_action("Git History", w, cx),
            "Target Changes" => self.tree_action("Git Changes", w, cx),
            "Git Apply" => self.submit_git(w, cx),
            "Open in Editor" => {
                if let Some(path) = self.git_path() {
                    platform::open_with(
                        self.projects.index.prefs.editor.clone().into(),
                        vec![path.to_owned()],
                    )
                }
            }
            "New Worktree" | "New Branch" | "Rename Branch" | "Switch Branch"
            | "Git Changes" | "Git History" | "Copy Relative Path" | "Open Remote"
            | "Commit Staged" | "Fetch" | "Pull" | "Push" | "Stage Selection"
            | "Unstage Selection" | "Stage All" | "Unstage All" => {
                if self.pane().find.projects
                    && matches!(cmd, "Stage Selection" | "Unstage Selection")
                {
                    return true;
                }
                let Some((_, t)) = self
                    .git_path()
                    .and_then(|path| self.projects.index.at(path))
                else {
                    return true;
                };
                let root = t.root.clone();
                self.target_tree(&root);
                self.tree_action(cmd, w, cx);
            }
            _ => return self.clean_action(cmd, w, cx),
        }
        cx.notify();
        true
    }

    /// A chosen folder is a project, or has some in it, and is then looked
    /// through from now on. One with neither is not kept.
    pub fn add_projects(&mut self, folders: Vec<PathBuf>, cx: &mut Cx) {
        let task = cx
            .background_executor()
            .spawn(async move { Added::sort(folders) });
        cx.spawn(async move |this, cx| {
            let added = task.await;
            this.update(cx, |app, cx| {
                let shown: Vec<_> = added
                    .projects
                    .iter()
                    .filter_map(|p| Some(app.projects.index.at(p)?.0.id.clone()))
                    .collect();
                app.configure(cx, |p| {
                    p.excluded.retain(|id| !shown.contains(id));
                    for dir in &added.roots {
                        if !p.roots.contains(dir) {
                            p.roots.push(dir.clone())
                        }
                    }
                });
                for path in &added.projects {
                    let requests = &cx.global::<Library>().requests;
                    let _ = requests.send(Request::Visit(path.clone()));
                }
                if !added.roots.is_empty() {
                    refresh(cx)
                }
                let (text, icon) = match (&added.empty[..], added.projects.len()) {
                    ([dir, ..], _) => (
                        trf("No Git repositories in “%@”", &[&name(dir)]),
                        "exclamationmark.triangle",
                    ),
                    ([], 1) if added.roots.is_empty() => (
                        trf("“%@” is in Projects", &[&name(&added.projects[0])]),
                        "checkmark",
                    ),
                    _ => (tr("Projects added"), "checkmark"),
                };
                app.announce(text, icon, cx)
            })
            .ok();
        })
        .detach()
    }

    pub(super) fn tree_action(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) {
        let root = self.projects.target.clone();
        let Some((repo, tree)) = self.projects.index.at(&root) else {
            return;
        };
        let detail = format!(
            "{}  /  {}\n{}",
            self.projects.index.prefs.title(repo),
            tree.branch,
            paths::short(&root)
        );
        let no = ("", String::new());
        match cmd {
            "Open Remote" => {
                if let Some(remote) = &repo.remote {
                    cx.open_url(remote)
                }
            }
            "Copy Relative Path" => {
                let mut paths = self.pane().paths();
                if paths.is_empty() {
                    paths.push(self.pane().path().to_owned())
                }
                let lines = paths
                    .iter()
                    .filter_map(|p| p.strip_prefix(&root).ok())
                    .map(|p| {
                        if p.as_os_str().is_empty() {
                            ".".into()
                        } else {
                            p.display().to_string()
                        }
                    })
                    .collect::<Vec<_>>();
                self.copy_text(lines.join("\n"), cx)
            }
            "Git Changes" => {
                self.panel = cmd;
                w.focus(&self.focus, cx);
                visit(&root, cx)
            }
            "Git History" => self.read_git(None, w, cx),
            "Edit Project" => {
                let label = self
                    .projects
                    .index
                    .prefs
                    .labels
                    .get(&repo.id)
                    .cloned()
                    .unwrap_or_default();
                self.form(
                    cmd,
                    paths::short(repo.root()),
                    ("Display name", label.alias),
                    ("Group", label.group),
                    w,
                    cx,
                )
            }
            "New Branch" => self.form(
                cmd,
                detail,
                ("Branch", String::new()),
                ("Base revision", "HEAD".into()),
                w,
                cx,
            ),
            "Rename Branch" => {
                if tree.detached {
                    return;
                }
                self.projects.branch_target = Some(tree.branch.clone());
                self.form(cmd, detail, ("New name", tree.branch.clone()), no, w, cx)
            }
            "New Worktree" => self.form(
                cmd,
                detail,
                ("Branch", String::new()),
                ("Base revision", "HEAD".into()),
                w,
                cx,
            ),
            "Rename Worktree" => {
                let folder = root
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let hint = tr("Renames the worktree folder and keeps the branch name.");
                self.form(
                    cmd,
                    format!("{detail}\n{hint}"),
                    ("New name", folder),
                    no,
                    w,
                    cx,
                )
            }
            "Fork Worktree" => {
                let source = if tree.detached {
                    format!("worktree-{}", tree.head.chars().take(8).collect::<String>())
                } else {
                    tree.branch.clone()
                };
                let mut branch = format!("{source}-fork");
                let mut n = 2;
                while repo.branches.contains(&branch) {
                    branch = format!("{source}-fork-{n}");
                    n += 1;
                }
                let hint = tr(
                    "Creates a local branch at this commit and copies staged, unstaged and untracked changes. Ignored files stay here.",
                );
                self.form(
                    cmd,
                    format!("{detail}\n{hint}"),
                    ("Branch", branch),
                    no,
                    w,
                    cx,
                )
            }
            "Move Worktree" => {
                self.form(cmd, detail, ("Destination", paths::short(&root)), no, w, cx)
            }
            "Switch Branch" => self.form(cmd, detail, ("Local branch", String::new()), no, w, cx),
            "Commit Staged" => self.form(cmd, detail, ("Commit message", String::new()), no, w, cx),
            "Stage Selection" | "Unstage Selection" => {
                self.projects.selection = self.pane().paths();
                self.submit_action(cmd, String::new(), String::new(), w, cx);
            }
            "Stage All" | "Unstage All" | "Fetch" => {
                self.submit_action(cmd, String::new(), String::new(), w, cx);
            }
            "Remove Worktree" => {
                let warning = tr(
                    "Remove this folder and its checkout? The branch will be kept. This cannot be undone.",
                );
                self.form(cmd, format!("{detail}\n{warning}"), no.clone(), no, w, cx)
            }
            "Lock Worktree" | "Unlock Worktree" | "Pull" | "Push" => {
                self.form(cmd, detail, no.clone(), no, w, cx)
            }
            _ => {}
        }
        cx.notify()
    }

    pub(super) fn pick_git_folder(&self, second: bool, w: &Window, cx: &mut Cx) {
        let action = self.projects.action;
        let response = cx.prompt_for_paths(PathPromptOptions {
            directories: true,
            files: false,
            multiple: false,
            prompt: Some(tr("Choose Folder…").into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = response.await
                && let Some(path) = paths.first()
            {
                this.update_in(cx, |a, w, cx| {
                    if a.panel != "Git Form" || a.projects.action != action {
                        return;
                    }
                    if matches!(action, "New Worktree" | "Fork Worktree") {
                        a.projects.destination = Some(path.clone())
                    } else {
                        let field = if second { &a.other } else { &a.input };
                        field.update(cx, |input, cx| input.set(paths::short(path), 0, w, cx));
                    }
                    cx.notify()
                })
                .ok();
            }
        })
        .detach();
    }
    pub fn git_two_fields(&self) -> bool {
        self.panel == "Git Form" && !self.projects.other.is_empty() && !self.projects.existing
    }
    pub fn submit_git(&mut self, w: &mut Window, cx: &mut Cx) {
        if is_busy(cx) {
            return;
        }
        let first = self.input.read(cx).content.trim().to_owned();
        let second = self.other.read(cx).content.trim().to_owned();
        let cmd = self.projects.action;
        if !self.projects.input.is_empty() && first.is_empty() && cmd != "Edit Project" {
            return;
        }
        if matches!(
            cmd,
            "New Worktree" | "New Branch" | "Developer Folders" | "Developer Apps"
        ) && self.git_two_fields()
            && second.is_empty()
        {
            return;
        }
        let result = (|| -> git::Result<bool> {
            match cmd {
                "Developer Folders" => {
                    let (a, b) = (absolute(&first)?, absolute(&second)?);
                    self.configure(cx, |p| {
                        p.projects = a;
                        p.worktrees = b
                    })
                }
                "Developer Apps" => {
                    if second.is_empty() {
                        return Err(tr("Enter both application names."));
                    }
                    self.configure(cx, |p| {
                        p.editor = first.clone();
                        p.terminal = second.clone()
                    })
                }
                "Edit Project" => {
                    let id = self.projects.id.clone();
                    self.configure(cx, |p| {
                        p.labels.insert(
                            id,
                            Label {
                                alias: first.clone(),
                                group: second.clone(),
                            },
                        );
                    });
                }
                "Cleanup Time" => self.accept_clean_time(&first, cx)?,
                _ => return Ok(false),
            }
            Ok(true)
        })();
        match result {
            Ok(true) => {
                self.dismiss(w, cx);
                if cmd == "Cleanup Time" {
                    self.run(clean::PANEL, w, cx)
                }
            }
            Err(e) => {
                self.dismiss(w, cx);
                self.fail(tr(cmd), e)
            }
            Ok(false) => self.submit_action(cmd, first, second, w, cx),
        }
    }

    pub(super) fn submit_action(
        &mut self,
        cmd: &'static str,
        first: String,
        second: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if is_busy(cx) {
            return;
        }
        let root = self.projects.target.clone();
        let id = self.projects.id.clone();
        let prefs = self.projects.index.prefs.clone();
        let existing = self.projects.existing;
        let env = self.projects.copy_env;
        let custom = self.projects.destination.clone();
        let editor = (matches!(cmd, "New Worktree" | "Fork Worktree") && self.projects.open_editor)
            .then(|| prefs.editor.clone());
        let files = std::mem::take(&mut self.projects.selection);
        let branch_target = self.projects.branch_target.take();
        let discard_target = self.projects.discard_target.take();
        let base = root.clone();
        let from = self.panel;
        let expected = if from == "Git Form" {
            self.projects.branch.clone()
        } else {
            None
        };
        let ticket = self.pane().ticket;
        self.dismiss(w, cx);
        cx.global_mut::<Library>().busy = true;
        if cmd == "Fetch" {
            self.projects.fetching = Some(root.clone());
        }
        self.announce(format!("{}…", tr(cmd)), "arrow.triangle.2.circlepath", cx);
        let chosen_label = first.clone();
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                if cmd == "Clone Repository" {
                    let dest = if second.is_empty() {
                        let part = first
                            .trim_end_matches('/')
                            .rsplit(['/', ':'])
                            .next()
                            .unwrap_or("")
                            .trim_end_matches(".git");
                        if matches!(part, "" | "." | "..") {
                            return Err(tr("Enter a destination."));
                        }
                        prefs.projects.join(part)
                    } else {
                        absolute(&second)?
                    };
                    clone_repo(&first, &dest)?;
                    return Ok(Some(dest));
                }
                if cmd == "Initialize Repository" {
                    // Check the entry Git will create, so the snapshot guard
                    // resolves the folder itself even when it is a symlink.
                    #[cfg(feature = "snapshots")]
                    if crate::snap::outside([root.join(".git").as_path()]).is_some() {
                        return Err("Not in the made-up home".into());
                    }
                    if root.join(".git").exists() {
                        return Err(tr("Already a Git repository."));
                    }
                    output(command(&root).arg("init"))?;
                    return Ok(Some(root));
                }
                git::validate(&root, &id)?;
                let trees = if expected.is_some()
                    || matches!(cmd, "New Worktree" | "Fork Worktree" | "Remove Worktree")
                {
                    Some(git::list_worktrees(&root)?)
                } else {
                    None
                };
                if let (Some(expected), Some(trees)) = (expected, trees.as_deref()) {
                    git::check_branch_in(trees, &root, &expected)?;
                }
                match cmd {
                    "New Worktree" | "Fork Worktree" => {
                        let dest = destination(
                            &prefs.worktrees,
                            name_root_in(trees.as_deref().unwrap_or(&[]))?,
                            &first,
                            custom.as_deref(),
                        );
                        if cmd == "Fork Worktree" {
                            git::fork_worktree(&root, &first, &dest)?;
                        } else {
                            git::add(&root, &first, (!existing).then_some(second.as_str()), &dest)?;
                            if env {
                                copy_env(&root, &dest)?
                            }
                        }
                        return Ok(Some(dest));
                    }
                    "Move Worktree" | "Rename Worktree" => {
                        let dest = if cmd == "Rename Worktree" {
                            rename_destination(&root, &first)?
                        } else {
                            absolute(&first)?
                        };
                        git::move_worktree(&id, &root, &dest)?;
                        return Ok(Some(dest));
                    }
                    "Remove Worktree" => {
                        let trees = trees.as_deref().unwrap_or(&[]);
                        let fallback = surviving_tree_in(trees, &root);
                        git::remove_checked(&root, &id, trees)?;
                        return Ok(fallback);
                    }
                    "Lock Worktree" | "Unlock Worktree" => {
                        output(
                            command(&id)
                                .args([
                                    "worktree",
                                    if cmd == "Lock Worktree" {
                                        "lock"
                                    } else {
                                        "unlock"
                                    },
                                    "--",
                                ])
                                .arg(&root),
                        )?;
                    }
                    "Switch Branch" => {
                        output(command(&root).args([
                            "show-ref",
                            "--verify",
                            "--quiet",
                            &format!("refs/heads/{first}"),
                        ]))
                        .map_err(|_| tr("Choose an existing local branch."))?;
                        output(command(&root).args(["switch", "--", &first]))?;
                    }
                    "New Branch" => {
                        git::create_branch(&root, &first, &second)?;
                    }
                    "Checkout Remote" => {
                        git::checkout_remote(&root, &first)?;
                    }
                    "Rename Branch" => {
                        let old = branch_target
                            .ok_or_else(|| tr("Choose an existing local branch."))?;
                        git::rename_branch(&root, &old, &first)?;
                    }
                    "Delete Branch" => {
                        let branch = branch_target
                            .ok_or_else(|| tr("Choose an existing local branch."))?;
                        git::delete_branch(&root, &branch)?;
                    }
                    "Discard Changes" => {
                        let change = discard_target
                            .ok_or_else(|| tr("Select files first."))?;
                        git::discard_file(&root, &change)?;
                    }
                    "Stage Selection" | "Unstage Selection" => {
                        git::stage(&root, &files, cmd == "Stage Selection")?
                    }
                    "Stage All" | "Unstage All" => {
                        git::stage_all(&root, cmd == "Stage All")?
                    }
                    "Commit Staged" => {
                        output(command(&root).args(["commit", "-m", &first]))?;
                    }
                    "Fetch" => {
                        output(command(&root).arg("fetch"))?;
                    }
                    "Pull" => {
                        output(command(&root).args(["pull", "--ff-only"]))?;
                    }
                    "Push" => {
                        output(command(&root).args(["push", "--no-force"]))?;
                    }
                    _ => return Err(tr("Unknown Git operation")),
                }
                Ok(None)
            }))
            .unwrap_or_else(|_| Err(tr("Unknown Git operation")))
        });
        let clear_commit = cmd == "Commit Staged";
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let renamed = match &result {
                Ok(Some(path)) if cmd == "Rename Worktree" => Some(load::Moves::new(
                    &vec![(base.clone(), path.clone())],
                    vec![],
                )),
                _ => None,
            };
            let _ = cx.update(|_, cx| {
                cx.global_mut::<Library>().busy = false;
                if let Some(moves) = &renamed {
                    jobs::follow_moves(moves, cx);
                    for other in cx.global::<jobs::Jobs>().windows.clone() {
                        if other != this {
                            other
                                .update(cx, |app, cx| app.changed_elsewhere(moves, cx))
                                .ok();
                        }
                    }
                }
                let path = result
                    .as_ref()
                    .ok()
                    .and_then(|p| p.as_ref())
                    .unwrap_or(&base);
                let _ = cx
                    .global::<Library>()
                    .requests
                    .send(Request::Visit(path.clone()));
            });
            this.update_in(cx, |app, w, cx| {
                if cmd == "Fetch" && app.projects.fetching.as_deref() == Some(base.as_path()) {
                    app.projects.fetching = None;
                }
                match result {
                    Err(e) if app.panel.is_empty() => app.fail(tr(cmd), e),
                    Err(e) => {
                        app.announce(format!("{} • {e}", tr(cmd)), "exclamationmark.triangle", cx)
                    }
                    Ok(to) => {
                        if clear_commit
                            && let Some(input) = app.projects.commit_input.clone()
                        {
                            input.update(cx, |input, cx| input.set(String::new(), 0, w, cx));
                        }
                        if cmd == "Remove Worktree" {
                            platform::sound::play(platform::sound::Sound::Empty);
                            app.project_left(&base, false, cx)
                        }
                        if let Some(path) = to {
                            if let Some(editor) = editor {
                                platform::open_with(editor.into(), vec![path.clone()])
                            }
                            if let Some(moves) = &renamed {
                                for i in app.follow_moves(moves, cx) {
                                    app.load(i, cx);
                                }
                            } else if matches!(
                                cmd,
                                "Clone Repository" | "New Worktree" | "Fork Worktree"
                            ) {
                                if app.pane().ticket == ticket && app.panel.is_empty() {
                                    app.new_tab(path, cx)
                                } else {
                                    app.new_tab_behind(path, cx)
                                }
                            } else if app.panel.is_empty() && app.pane().path().starts_with(&base) {
                                app.go(path, cx)
                            }
                        }
                        if from == "Git Changes"
                            && app.panel.is_empty()
                            && app.pane().ticket == ticket
                            && app.projects.target == base
                        {
                            app.panel = from
                        }
                        let toast = match cmd {
                            "Switch Branch" | "New Branch" => {
                                trf("Switched to “%@”", &[&chosen_label])
                            }
                            "Checkout Remote" => {
                                let short = chosen_label
                                    .split_once('/')
                                    .map_or(chosen_label.as_str(), |(_, b)| b);
                                trf("Switched to “%@”", &[&short])
                            }
                            _ => format!("{} ✓", tr(cmd)),
                        };
                        app.announce(toast, "checkmark", cx)
                    }
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }

    pub(super) fn read_git(&mut self, change: Option<git::Change>, w: &mut Window, cx: &mut Cx) {
        let root = self.projects.target.clone();
        let id = self.projects.id.clone();
        self.panel = if change.is_some() {
            "Git Diff"
        } else {
            "Git History"
        };
        w.focus(&self.focus, cx);
        self.projects.serial += 1;
        let serial = self.projects.serial;
        let leash = archive::Leash::default();
        let stop = leash.stop();
        self.projects.preview_leash = Some(leash);
        self.projects.preview = Arc::new(vec![SharedString::from(tr("Loading…"))]);
        self.projects.preview_list = Some(
            ListState::new(1, ListAlignment::Top, px(160.)).with_uniform_item_height(px(17.)),
        );
        let task = cx.background_executor().spawn(async move {
            let value = (|| -> git::Result<String> {
                git::validate(&root, &id)?;
                let Some(change) = change else {
                    return output(git::passive(&root).args([
                        "log",
                        "--no-show-signature",
                        "-100",
                        "--format=%h   %as   %an   %s",
                    ]))
                    .map(|s| String::from_utf8_lossy(&s).into_owned());
                };
                git::diff_with_stop(&root, &change, &stop)
            })()
            .unwrap_or_else(|e| e);
            let mut lines: Vec<SharedString> = Vec::new();
            for line in value.lines() {
                if lines.len() == 3000 {
                    lines.push(tr("Preview truncated").into());
                    break;
                }
                lines.push(line.to_owned().into());
            }
            if lines.is_empty() {
                lines.push(tr("Working tree clean").into());
            }
            Arc::new(lines)
        });
        cx.spawn(async move |this, cx| {
            let lines = task.await;
            this.update(cx, |app, cx| {
                if serial == app.projects.serial {
                    let count = lines.len();
                    app.projects.preview = lines;
                    app.projects.preview_list = Some(
                        ListState::new(count, ListAlignment::Top, px(160.))
                            .with_uniform_item_height(px(17.)),
                    );
                    cx.notify()
                }
            })
            .ok();
        })
        .detach()
    }
}

fn name_root_in(trees: &[Tree]) -> git::Result<&Path> {
    trees
        .first()
        .map(|t| t.root.as_path())
        .ok_or_else(|| tr("No worktrees found"))
}

fn surviving_tree_in(trees: &[Tree], removed: &Path) -> Option<PathBuf> {
    trees
        .iter()
        .find(|t| t.available() && t.root != removed)
        .map(|t| t.root.clone())
}

impl Browser {
    pub fn project_terminal(&self, dir: PathBuf) {
        let app = &self.projects.index.prefs.terminal;
        if app == "Terminal" {
            platform::terminal(dir)
        } else {
            platform::open_with(app.into(), vec![dir])
        }
    }
    pub fn git_accepts_return(&self) -> bool {
        !matches!(
            self.projects.action,
            "Remove Worktree" | "Delete Branch" | "Discard Changes"
        )
    }

    /// Direct 1-click branch switch (no modal dialog). If `branch` is checked out
    /// in another worktree, opens that worktree instead.
    pub(super) fn switch_branch_now(
        &mut self,
        root: PathBuf,
        branch: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if let Some((repo, _)) = self.projects.index.at(&root)
            && let Some(other) = repo.checkout_of(&branch)
            && other.root != root
        {
            let to = other.root.clone();
            self.open_tree(to, "here", w, cx);
            return;
        }
        self.target_tree(&root);
        self.submit_action("Switch Branch", branch, String::new(), w, cx);
    }

    pub(super) fn checkout_remote_now(
        &mut self,
        root: PathBuf,
        remote_ref: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let local = remote_ref
            .split_once('/')
            .map_or(remote_ref.as_str(), |(_, b)| b);
        if let Some((repo, _)) = self.projects.index.at(&root)
            && let Some(other) = repo.checkout_of(local)
            && other.root != root
        {
            let to = other.root.clone();
            self.open_tree(to, "here", w, cx);
            return;
        }
        self.target_tree(&root);
        self.submit_action("Checkout Remote", remote_ref, String::new(), w, cx);
    }

    pub(super) fn fetch_now(&mut self, root: PathBuf, w: &mut Window, cx: &mut Cx) {
        self.target_tree(&root);
        self.submit_action("Fetch", String::new(), String::new(), w, cx);
    }

    pub(super) fn stage_files_now(
        &mut self,
        root: PathBuf,
        files: Vec<PathBuf>,
        stage: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.target_tree(&root);
        self.projects.selection = files;
        self.submit_action(
            if stage {
                "Stage Selection"
            } else {
                "Unstage Selection"
            },
            String::new(),
            String::new(),
            w,
            cx,
        );
    }

    pub(super) fn stage_all_now(&mut self, root: PathBuf, stage: bool, w: &mut Window, cx: &mut Cx) {
        self.target_tree(&root);
        self.submit_action(
            if stage { "Stage All" } else { "Unstage All" },
            String::new(),
            String::new(),
            w,
            cx,
        );
    }

    pub(super) fn commit_now(
        &mut self,
        root: PathBuf,
        message: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let message = message.trim().to_owned();
        if message.is_empty() {
            return;
        }
        self.target_tree(&root);
        self.submit_action("Commit Staged", message, String::new(), w, cx);
    }

    pub(super) fn new_branch_from(
        &mut self,
        root: PathBuf,
        base: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.target_tree(&root);
        let Some((repo, tree)) = self.projects.index.at(&root) else {
            return;
        };
        let detail = format!(
            "{}  /  {}\n{}",
            self.projects.index.prefs.title(repo),
            tree.branch,
            paths::short(&root)
        );
        self.form(
            "New Branch",
            detail,
            ("Branch", String::new()),
            ("Base revision", base),
            w,
            cx,
        );
    }

    pub(super) fn new_worktree_from(
        &mut self,
        root: PathBuf,
        branch_or_base: String,
        existing_local: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.target_tree(&root);
        let Some((repo, tree)) = self.projects.index.at(&root) else {
            return;
        };
        let detail = format!(
            "{}  /  {}\n{}",
            self.projects.index.prefs.title(repo),
            tree.branch,
            paths::short(&root)
        );
        if existing_local {
            self.form(
                "New Worktree",
                detail,
                ("Branch", branch_or_base),
                ("Base revision", "HEAD".into()),
                w,
                cx,
            );
            self.projects.existing = true;
            cx.notify();
        } else {
            self.form(
                "New Worktree",
                detail,
                ("Branch", String::new()),
                ("Base revision", branch_or_base),
                w,
                cx,
            );
        }
    }

    pub(super) fn delete_branch_prompt(
        &mut self,
        root: PathBuf,
        branch: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.target_tree(&root);
        let Some((repo, _)) = self.projects.index.at(&root) else {
            return;
        };
        self.projects.branch_target = Some(branch.clone());
        let detail = format!(
            "{}  /  {}\n{}",
            self.projects.index.prefs.title(repo),
            branch,
            tr("Delete this local branch? Git refuses if it has unmerged commits.")
        );
        self.form("Delete Branch", detail, ("", String::new()), ("", String::new()), w, cx);
    }

    pub(super) fn discard_change_prompt(
        &mut self,
        root: PathBuf,
        change: git::Change,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if change.is_untracked() {
            return;
        }
        self.target_tree(&root);
        let detail = format!(
            "{}\n{}",
            change.file.display(),
            tr("Discard the changes to this file that are not staged? This cannot be undone.")
        );
        self.projects.discard_target = Some(change);
        self.form(
            "Discard Changes",
            detail,
            ("", String::new()),
            ("", String::new()),
            w,
            cx,
        );
    }

    /// Open a project checkout in the inspector on a specific tab (`Map`, `History`, `Contents`, `Changes`).
    /// Falls back to modal sheets if the window is too narrow for Info.
    pub(super) fn open_inspector_tab(
        &mut self,
        i: usize,
        root: PathBuf,
        tab: ProjectTab,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.activate(i, cx);
        self.dismiss(w, cx);
        if self.panes[i].find.projects {
            if let Some(j) = self.panes[i]
                .rows
                .iter()
                .position(|e| e.path == root)
            {
                self.panes[i].select(j, Modifiers::default());
                self.follow(cx);
            }
        } else if self.panes[i].path() != root.as_path() {
            // If we're browsing inside the checkout, clear selection so Info inspects the checkout itself;
            // otherwise jump into the checkout root.
            if self.panes[i].path().starts_with(&root) {
                self.panes[i].selected.clear();
                self.follow(cx);
            } else {
                self.go(root.clone(), cx);
            }
        } else {
            self.panes[i].selected.clear();
            self.follow(cx);
        }
        if self.fits_info(w) {
            self.configure(cx, |p| p.set_project_tab(tab));
            if !self.inspector {
                self.inspector = true;
                self.persist(cx);
            }
            cx.notify();
        } else {
            self.target_tree(&root);
            match tab {
                ProjectTab::Changes => self.tree_action("Git Changes", w, cx),
                ProjectTab::History | ProjectTab::Map => self.tree_action("Git History", w, cx),
                ProjectTab::Contents => self.open_tree(root, "here", w, cx),
            }
        }
    }
}
