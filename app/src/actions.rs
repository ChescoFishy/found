//! The commands that work on files. Those that change something become `Work`
//! and go through `perform`, the only way anything on the disk is touched.
use super::*;
use found_core::ops::{Action, Conflict};
use jobs::Then;
use locale::{count, trf};
use operations::Work;
use platform::tags;

/// Let a frame and the keyboard go first.
async fn pause(cx: &mut AsyncApp) {
    let moment = std::time::Duration::from_millis(1);
    cx.background_executor().timer(moment).await
}
impl Browser {
    /// The clipboard may have changed in another app.
    pub fn check_clip(&mut self, cx: &mut Cx) {
        let clip = platform::clipboard();
        if clip.stamp != self.clip.stamp {
            self.cut.clear()
        }
        self.clip = clip;
        cx.notify();
    }
    pub fn copy_text(&mut self, text: String, cx: &mut Cx) {
        self.put_text(text, cx);
        self.announce(tr("Path copied"), "link", cx)
    }
    pub fn copy_commit(&mut self, id: String, cx: &mut Cx) {
        self.put_text(id, cx);
        self.announce(tr("Commit ID copied"), "doc.on.doc", cx)
    }
    /// For what is not the plain path: says what it is.
    pub(crate) fn copy_told(&mut self, lines: Vec<String>, cx: &mut Cx) {
        let said = match &lines[..] {
            [one] => trf("Copied “%@”", &[one]),
            _ => tr("Paths copied"),
        };
        self.put_text(lines.join("\n"), cx);
        self.announce(said, "link", cx)
    }
    fn copy_from_project(&mut self, all: Vec<PathBuf>, cx: &mut Cx) {
        // Whatever is copied while a slow disk looks for the project is newer.
        self.check_clip(cx);
        let stamp = self.clip.stamp;
        self.copying += 1;
        let turn = self.copying;
        let task = cx.background_executor().spawn(async move {
            let root = paths::project(all.first()?)?;
            Some(all.iter().map(|p| paths::between(&root, p)).collect())
        });
        cx.spawn(async move |this, cx| {
            let lines = task.await;
            let _ = this.update(cx, |app, cx| match lines {
                _ if platform::clipboard().stamp != stamp || app.copying != turn => {}
                Some(lines) => app.copy_told(lines, cx),
                None => app.announce(
                    tr("This is not inside a project"),
                    "questionmark.folder",
                    cx,
                ),
            });
        })
        .detach()
    }
    #[cfg(feature = "snapshots")]
    pub fn copied_elsewhere(&mut self, text: String, cx: &mut Cx) {
        self.put_text(text, cx);
        self.clip.text = true
    }
    fn put_text(&mut self, text: String, cx: &mut Cx) {
        platform::claim();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.check_clip(cx)
    }
    pub(crate) fn copy_files(&mut self, files: Vec<(PathBuf, bool)>, cut: bool, cx: &mut Cx) {
        let n = count(files.len());
        // Only for those that take long enough to read it.
        let wait = (files.len() > 2000).then(|| trf("Preparing %@…", &[&n]));
        self.cut = if cut {
            files.iter().map(|(p, _)| p.clone()).collect()
        } else {
            HashSet::new()
        };
        let done = move |app: &mut Self, cx: &mut Cx| {
            app.check_clip(cx);
            let (words, icon) = if cut {
                ("%@ ready to move", "scissors")
            } else {
                ("Copied %@", "doc.on.doc")
            };
            app.announce(trf(words, &[&n]), icon, cx)
        };
        let mut writing = platform::Writing::new(files, cut);
        self.clip = writing.clip;
        if let Some(all) = writing.step() {
            drop(writing);
            return if all {
                done(self, cx)
            } else {
                self.check_clip(cx)
            };
        }
        if let Some(wait) = wait {
            self.announce(wait, "doc.on.doc", cx)
        }
        cx.spawn(async move |this, cx| {
            let all = loop {
                pause(cx).await;
                if let Some(all) = writing.step() {
                    break all;
                }
            };
            drop(writing);
            if all {
                this.update(cx, done).ok();
            } else {
                this.update(cx, |app, cx| app.check_clip(cx)).ok();
            }
        })
        .detach();
        cx.notify()
    }
    pub fn paste_into(&mut self, dir: PathBuf, cx: &mut Cx) {
        self.paste(dir, None, false, cx)
    }
    /// `beside` is where it goes if `dir` itself is what was copied.
    fn paste(&mut self, dir: PathBuf, beside: Option<PathBuf>, moving: bool, cx: &mut Cx) {
        self.check_clip(cx);
        let clip = self.clip;
        if clip.files == 0 {
            return;
        }
        let take = move |app: &mut Self, paths: Vec<PathBuf>, cx: &mut Cx| {
            app.check_clip(cx);
            if paths.is_empty() || app.clip.stamp != clip.stamp {
                return;
            }
            let dir = beside.filter(|_| paths.contains(&dir)).unwrap_or(dir);
            let then = Then {
                cut: clip.cut.then_some(clip.stamp),
                ..Default::default()
            };
            app.transfer(paths, dir, moving || clip.cut, then, cx)
        };
        let coming = platform::coming();
        let mut reading = None;
        if coming.is_none() {
            reading = platform::Reading::new();
            if let Some(paths) = reading.as_mut().and_then(|r| r.step()) {
                return platform::with_stored(paths, self, cx, take);
            }
        }
        cx.spawn(async move |this, cx| {
            if let Some(coming) = coming {
                let _ = coming.recv().await;
                reading = platform::Reading::new()
            }
            let Some(mut reading) = reading else { return };
            let paths = loop {
                if let Some(paths) = reading.step() {
                    break paths;
                }
                pause(cx).await
            };
            this.update(cx, |app, cx| platform::with_stored(paths, app, cx, take))
                .ok();
        })
        .detach()
    }
    /// Open what is chosen. The first folder opens here, or in a tab; others
    /// get tabs behind it. An alias opens what it stands for.
    pub fn open(&mut self, tab: bool, cx: &mut Cx) {
        let p = self.pane();
        let chosen: Vec<_> = p
            .chosen()
            .map(|e| (e.path.clone(), archive::leads_in(e)))
            .collect();
        let ticket = p.ticket;
        if let [(path, true)] = &chosen[..] {
            return if tab {
                self.new_tab(path.clone(), cx)
            } else {
                self.go(path.clone(), cx)
            };
        }
        let task = cx.background_executor().spawn(async move {
            let (mut folders, mut files, mut packed) = (vec![], vec![], vec![]);
            for (path, folder) in chosen {
                if folder {
                    folders.push(path);
                    continue;
                }
                if !folder && archive::is_within(&path) {
                    // A link in there can stand for a folder.
                    let to = archive::original(&path);
                    match to.filter(|to| archive::is_folder(to) == Some(true)) {
                        Some(to) => folders.push(to),
                        None => packed.push(path),
                    }
                    continue;
                }
                match platform::original(&path) {
                    Some(to) if Entry::read(to.clone()).is_some_and(|e| e.is_folder()) => {
                        folders.push(to)
                    }
                    _ => files.push(path),
                }
            }
            if !files.is_empty() {
                settings::record_access(&files);
                platform::open(files)
            }
            (folders, packed)
        });
        cx.spawn(async move |this, cx| {
            let (folders, packed) = task.await;
            this.update(cx, |app, cx| {
                if !packed.is_empty() {
                    app.take_out(packed, u64::MAX, cx, |_, files, _| platform::open(files))
                }
                // First folder opens here (or in a focused tab if `tab`); others open behind.
                // Somewhere else in the meantime: then only background tabs, no jumping.
                let mut focus_first = app.pane().ticket == ticket;
                for path in folders {
                    if focus_first {
                        if tab {
                            app.new_tab(path, cx)
                        } else {
                            app.go(path, cx)
                        }
                        focus_first = false;
                    } else {
                        app.new_tab_behind(path, cx)
                    }
                }
            })
            .ok();
        })
        .detach()
    }
    /// Open files in the app macOS has for them, also those that would open here.
    fn open_outside(&mut self, cx: &mut Cx) {
        let mut files = self.pane().paths();
        if files.is_empty() {
            files.extend(archive::outermost(self.pane().path()))
        }
        if files.iter().any(|p| archive::is_inside(p)) {
            return self.take_out(files, u64::MAX, cx, |_, files, _| platform::open(files));
        }
        cx.background_executor()
            .spawn(async move {
                settings::record_access(&files);
                platform::open(files)
            })
            .detach()
    }
    pub fn file_action(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) {
        let p = self.pane();
        let files = || {
            p.chosen()
                .map(|e| (e.path.clone(), e.is_dir))
                .collect::<Vec<_>>()
        };
        let folder = p.path().to_path_buf();
        let some = !p.selected.is_empty();
        let mut then = Then::default();
        let work = match cmd {
            "Go to Folder" => {
                let text = format!("{}/", paths::short(&self.target(self.active)));
                return self.prompt(cmd, text.replace("//", "/"), w, cx);
            }
            "Go to Copied Path" | "Paste and Go" => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    if self.panel == "Go to Folder" {
                        self.dismiss(w, cx)
                    }
                    self.visit_text(text, false, false, cx)
                }
                return;
            }
            "Privacy Settings" => return access::open(cx),
            "Rename" if some => return self.rename(files(), w, cx),
            "New Folder" | "New File" => {
                then.rename = true;
                let kind = cmd == "New Folder";
                let name = tr(if kind {
                    "untitled folder"
                } else {
                    "untitled.txt"
                });
                Work::Create(folder.join(name), kind)
            }
            // Looks what is in there and comes back with a question.
            "Empty Trash" => Work::Empty,
            "Delete Immediately" if some => {
                let paths = p.paths();
                if paths.is_empty() {
                    return;
                }
                Work::ConfirmDelete(paths)
            }
            "Undo" | "Redo" => return self.undo(cmd == "Redo", cx),
            "Open in Terminal" => {
                let one = p.chosen().find(|e| e.is_folder());
                return self.project_terminal(one.map_or(folder, |e| e.path.clone()));
            }
            "Copy Name" | "Copy Path from Home" | "Copy Path from Other Pane" => {
                let mut all = p.paths();
                if all.is_empty() {
                    all.push(folder)
                }
                let other = self.panes[(1 - self.active).min(self.panes.len() - 1)].path();
                let lines = all.iter().map(|p| match cmd {
                    "Copy Name" => name(p),
                    "Copy Path from Home" => paths::short(p),
                    _ => paths::between(other, p),
                });
                let lines = lines.collect();
                return self.copy_told(lines, cx);
            }
            "Copy Path from Project" => {
                let mut all = p.paths();
                if all.is_empty() {
                    all.push(folder)
                }
                return self.copy_from_project(all, cx);
            }
            "Copy Path" => {
                let mut paths = p.paths();
                if paths.is_empty() {
                    paths.push(folder)
                }
                let lines: Vec<_> = paths.iter().map(|p| p.display().to_string()).collect();
                return self.copy_text(lines.join("\n"), cx);
            }
            "Copy" | "Cut" if some => {
                let files = files();
                if files.is_empty() {
                    return;
                }
                return self.copy_files(files, cmd == "Cut", cx);
            }
            "Paste" | "Move Item Here" | "Paste Into" => {
                let pasted = self.target(self.active);
                let one = (cmd == "Paste Into").then(|| p.chosen().next()).flatten();
                let (into, beside) = match one {
                    Some(e) if e.is_folder() => (e.path.clone(), None),
                    // The folder that was just copied is not where it goes.
                    _ if !p.searching() => (pasted, Some(folder)),
                    _ => (folder, None),
                };
                return self.paste(into, beside, cmd == "Move Item Here", cx);
            }
            "Quick Look" => return self.preview(cx),
            "Open in Default App" => return self.open_outside(cx),
            "Extract Here" => return self.extract_here(cx),
            "Extract To" => return self.extract_to(w, cx),
            "Move to Trash" if some => {
                let paths = operations::outermost(p.paths());
                if paths.is_empty() {
                    return;
                }
                Work::Trash(paths)
            }
            "Compress" if some && p.is_together() => {
                let paths = p.paths();
                if paths.is_empty() {
                    return;
                }
                Work::Compress(paths)
            }
            "Duplicate" if some => {
                let paths = p.paths();
                if paths.is_empty() {
                    return;
                }
                Work::Transfer(
                    Action::Copy,
                    paths.into_iter().map(|p| (p.clone(), p)).collect(),
                    Some(Conflict::KeepBoth),
                )
            }
            _ => match tags::NAMES.iter().position(|s| *s == cmd) {
                Some(id) if some => {
                    let paths = p.paths();
                    if paths.is_empty() {
                        return;
                    }
                    Work::Tags(paths, id)
                }
                _ => return self.option(cmd, cx),
            },
        };
        self.perform(work, then, cx);
    }
    /// Show the selection in Quick Look, or close it if it is open.
    pub fn preview(&mut self, cx: &mut Cx) {
        if platform::previewing() || self.leaving.looked_at {
            self.previewed.clear();
            self.stop_looking();
            return platform::end_preview();
        }
        let target = self.preview_target();
        if target.is_empty() {
            return;
        }
        self.previewed = target;
        settings::record_access(&self.previewed);
        self.look_at(self.previewed.clone(), cx)
    }
    /// A click pressed deeper opens Quick Look, once for each press. If it is
    /// open already it follows what the click has just selected.
    pub fn force_click(&mut self, w: &mut Window, cx: &mut Cx) {
        let path = self.pressed.take();
        let chosen = path.is_some_and(|path| self.pane().selected.contains(&path));
        if !chosen || cx.has_active_drag() {
            return;
        }
        self.forced = true;
        if !platform::previewing() {
            self.current().pick();
            self.run("Quick Look", w, cx)
        }
    }
    /// All that is chosen, beginning with the one the keyboard is on.
    fn preview_target(&self) -> Vec<PathBuf> {
        let p = self.pane();
        // A folder in an archive has nothing Quick Look could be given.
        let files = p.picked.drag.files.iter();
        let files = files.filter(|(p, folder)| !folder || !archive::is_inside(p));
        let mut files: Vec<_> = files.map(|(p, _)| p.clone()).collect();
        files.truncate(200);
        let at = p.cursor.and_then(|j| p.rows.get(j)).map(|e| &e.path);
        if let Some(i) = files.iter().position(|f| Some(f) == at) {
            files.rotate_left(i)
        }
        files
    }
    /// While Quick Look is open it follows the selection.
    pub fn sync_preview(&mut self, cx: &mut Cx) {
        if self.previewed.is_empty() {
            return;
        }
        let now = self.preview_target();
        if now.is_empty() || now == self.previewed {
            return;
        }
        if platform::previewing() || self.leaving.looked_at {
            self.previewed = now.clone();
            self.look_at(now, cx)
        } else {
            self.previewed.clear()
        }
    }
}
