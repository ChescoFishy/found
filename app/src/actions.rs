//! The commands that work on files. Those that change something become `Work`
//! and go through `perform`, the only way anything on the disk is touched.
use super::*;
use found_core::ops::{Action, Conflict};
use jobs::Then;
use locale::count;
use operations::Work;
use platform::tags;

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
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.check_clip(cx);
        self.announce(tr("Path copied"), "link", cx)
    }
    pub fn paste_into(&mut self, dir: PathBuf, moving: bool, cx: &mut Cx) {
        let paths = platform::pasted();
        if paths.is_empty() {
            return;
        }
        self.check_clip(cx);
        let then = Then {
            cut: self.clip.cut.then_some(self.clip.stamp),
            ..Default::default()
        };
        self.transfer(paths, dir, moving || self.clip.cut, then, cx)
    }
    /// Open what is chosen. The first folder opens here, or in a tab; others
    /// get tabs behind it. An alias opens what it stands for.
    pub fn open(&mut self, tab: bool, cx: &mut Cx) {
        let p = self.pane();
        let chosen: Vec<_> = p
            .rows
            .iter()
            .filter(|e| p.selected.contains(&e.path))
            .map(|e| (e.path.clone(), e.is_folder()))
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
            let (mut folders, mut files) = (vec![], vec![]);
            for (path, folder) in chosen {
                match platform::original(&path) {
                    _ if folder => folders.push(path),
                    Some(to) if to.is_dir() && platform::extension(&name(&to)).is_empty() => {
                        folders.push(to)
                    }
                    _ => files.push(path),
                }
            }
            if !files.is_empty() {
                platform::open(files)
            }
            folders
        });
        cx.spawn(async move |this, cx| {
            let folders = task.await;
            this.update(cx, |app, cx| {
                // Somewhere else in the meantime: then only tabs, no jumping.
                let mut stay = tab || app.pane().ticket != ticket;
                for path in folders {
                    if !stay {
                        app.go(path, cx)
                    } else if tab {
                        app.new_tab(path, cx)
                    } else {
                        app.new_tab_behind(path, cx)
                    }
                    stay = true
                }
            })
            .ok();
        })
        .detach()
    }
    pub fn file_action(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) {
        let p = self.pane();
        let files = || {
            p.rows
                .iter()
                .filter(|e| p.selected.contains(&e.path))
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
                    self.visit_text(text, false, cx)
                }
                return;
            }
            "Privacy Settings" => return platform::privacy_settings(),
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
                let question = operations::delete_question(p.paths());
                return self.ask(question, Then::default(), cx);
            }
            "Undo" | "Redo" => return self.undo(cmd == "Redo", cx),
            "Open in Terminal" => {
                let one = p
                    .rows
                    .iter()
                    .find(|e| e.is_folder() && p.selected.contains(&e.path));
                return platform::terminal(one.map_or(folder, |e| e.path.clone()));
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
                let chosen = (*p.selected).clone();
                let n = count(chosen.len());
                let cut = cmd == "Cut";
                platform::put_files(files(), cut);
                self.check_clip(cx);
                let (words, icon) = if cut {
                    self.cut = chosen;
                    ("%@ ready to move", "scissors")
                } else {
                    ("Copied %@", "doc.on.doc")
                };
                return self.announce(locale::trf(words, &[&n]), icon, cx);
            }
            "Paste" | "Move Item Here" | "Paste Into" => {
                let pasted = self.target(self.active);
                let one = p.rows.iter().find(|e| p.selected.contains(&e.path));
                let into = match one {
                    Some(e) if cmd == "Paste Into" && e.is_folder() => e.path.clone(),
                    // The folder that was just copied is not where it goes.
                    _ if platform::pasted().contains(&pasted) => folder,
                    _ if p.query.is_empty() => pasted,
                    _ => folder,
                };
                return self.paste_into(into, cmd == "Move Item Here", cx);
            }
            "Quick Look" if some => return self.preview(),
            "Move to Trash" if some => Work::Trash(operations::outermost(p.paths())),
            "Compress" if some && p.picked.together => Work::Compress(p.paths()),
            "Duplicate" if some => Work::Transfer(
                Action::Copy,
                p.paths().into_iter().map(|p| (p.clone(), p)).collect(),
                Some(Conflict::KeepBoth),
            ),
            _ => match tags::NAMES.iter().position(|s| *s == cmd) {
                Some(id) if some => Work::Tags(p.paths(), id),
                _ => return self.option(cmd, cx),
            },
        };
        self.perform(work, then, cx);
    }
    /// Show the selection in Quick Look, or close it if it is open.
    pub fn preview(&mut self) {
        if platform::previewing() {
            self.previewed.clear();
            return platform::end_preview();
        }
        self.previewed = self.preview_target();
        platform::preview(self.previewed.clone())
    }
    /// All that is chosen, beginning with the one the keyboard is on.
    fn preview_target(&self) -> Vec<PathBuf> {
        let p = self.pane();
        let mut files: Vec<_> = p.picked.drag.paths();
        files.truncate(200);
        let at = p.cursor.and_then(|j| p.rows.get(j)).map(|e| &e.path);
        if let Some(i) = files.iter().position(|f| Some(f) == at) {
            files.rotate_left(i)
        }
        files
    }
    /// While Quick Look is open it follows the selection.
    pub fn sync_preview(&mut self) {
        if self.previewed.is_empty() {
            return;
        }
        let now = self.preview_target();
        if now.is_empty() || now == self.previewed {
            return;
        }
        if platform::previewing() {
            self.previewed = now.clone();
            platform::preview(now)
        } else {
            self.previewed.clear()
        }
    }
}
