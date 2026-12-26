use super::*;
use found_core::{
    batch_rename::{self, BatchMode, PlannedRename, RenameConflict},
    ops::{Action, Conflict},
};
use operations::Work;
use platform::tags;
use view::*;

#[derive(Default)]
pub struct Edit {
    paths: Vec<(PathBuf, bool)>,
    pub version: u64,
    mode: usize,
    after: bool,
    case: bool,
    preview: Vec<PlannedRename>,
    options: Vec<PathBuf>,
}
impl Browser {
    pub fn dismiss(&mut self, w: &mut Window, cx: &mut Cx) {
        self.panel = "";
        self.ops.pending = None;
        self.ops.clear_cut = None;
        self.edit.version += 1;
        self.edit.preview.clear();
        w.focus(&self.focus, cx);
        cx.notify()
    }
    pub fn prompt(&mut self, cmd: &'static str, value: String, w: &mut Window, cx: &mut Cx) {
        self.panel = cmd;
        self.edit.options.clear();
        self.edit.preview.clear();
        let end = if cmd == "Rename" && !self.edit.paths.first().is_some_and(|(_, dir)| *dir) {
            value.rfind('.').filter(|i| *i != 0).unwrap_or(value.len())
        } else {
            value.len()
        };
        self.input
            .update(cx, |input, cx| input.set(value, end, w, cx));
        self.changed(cx);
        cx.notify()
    }
    pub fn rename(&mut self, paths: Vec<(PathBuf, bool)>, w: &mut Window, cx: &mut Cx) {
        if paths.is_empty() {
            return;
        }
        if paths
            .iter()
            .any(|(a, _)| paths.iter().any(|(b, _)| a != b && a.starts_with(b)))
        {
            self.fail("Choose a folder or its contents separately.".into());
            return;
        }
        let one = paths.len() == 1;
        let text = if one {
            name(&paths[0].0)
        } else {
            "Item ".into()
        };
        self.edit.paths = paths;
        self.prompt(if one { "Rename" } else { "Batch Rename" }, text, w, cx)
    }
    pub fn changed(&mut self, cx: &mut Cx) {
        self.edit.version += 1;
        let version = self.edit.version;
        let text = self.input.read(cx).content.to_string();
        match self.panel {
            "Go to Folder" => {
                let base = self.pane().path().to_owned();
                self.edit.options.clear();
                let task = cx
                    .background_executor()
                    .spawn(async move { paths::complete(&text, &base) });
                cx.spawn(async move |this, cx| {
                    let choices = task.await;
                    this.update(cx, |app, cx| {
                        if app.edit.version == version {
                            app.edit.options = choices;
                            cx.notify()
                        }
                    })
                    .ok();
                })
                .detach();
            }
            "Batch Rename" => {
                self.edit.preview.clear();
                let paths = self.edit.paths.clone();
                let after_name = self.edit.after;
                let text = text.replace('/', ":");
                let mode = match self.edit.mode {
                    1 => BatchMode::Add { text, after_name },
                    2 => {
                        let (find, replace) = text.split_once("=>").unwrap_or((&text, ""));
                        BatchMode::Replace {
                            find: find.into(),
                            replace: replace.into(),
                            case_sensitive: self.edit.case,
                        }
                    }
                    _ => {
                        let mut parts = text.split('|');
                        BatchMode::Format {
                            base_name: parts.next().unwrap_or("").into(),
                            start_number: parts
                                .next()
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(1)
                                .clamp(0, 1_000_000_000),
                            padding: parts
                                .next()
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(2u32)
                                .min(12),
                            after_name,
                        }
                    }
                };
                let task = cx
                    .background_executor()
                    .spawn(async move { batch_rename::plan(&paths, &mode) });
                cx.spawn(async move |this, cx| {
                    let preview = task.await;
                    this.update(cx, |app, cx| {
                        if app.edit.version == version {
                            app.edit.preview = preview;
                            cx.notify()
                        }
                    })
                    .ok();
                })
                .detach();
            }
            _ => {}
        }
        cx.notify()
    }
    pub fn visit_text(&mut self, text: String, relative: bool, cx: &mut Cx) {
        let base = self.pane().path().to_owned();
        let ticket = self.pane().ticket;
        let task = cx.background_executor().spawn(async move {
            paths::candidates(&text, relative.then_some(base.as_path()))
                .into_iter()
                .find_map(Entry::read)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                if app.pane().ticket != ticket {
                    return;
                }
                if let Some(e) = result {
                    if e.is_dir {
                        app.go(e.path, cx)
                    } else if let Some(parent) = e.path.parent() {
                        app.go(parent.to_owned(), cx);
                        app.current().selected = HashSet::from([e.path])
                    }
                } else {
                    app.fail("No matching path".into())
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    pub fn accept(&mut self, w: &mut Window, cx: &mut Cx) {
        let text = self.input.read(cx).content.to_string();
        let work = match self.panel {
            "Go to Folder" => {
                self.dismiss(w, cx);
                self.visit_text(text, true, cx);
                return;
            }
            "Rename" => {
                if matches!(text.as_str(), "" | "." | "..") || text.contains('\0') {
                    return;
                }
                let path = self.edit.paths[0].0.clone();
                let to = path.with_file_name(text.replace('/', ":"));
                if path == to {
                    self.dismiss(w, cx);
                    return;
                }
                Work::Rename(vec![(path, to)])
            }
            "Batch Rename" => {
                if self
                    .edit
                    .preview
                    .iter()
                    .any(|p| p.conflict != RenameConflict::None)
                {
                    return;
                }
                let pairs: Vec<_> = self
                    .edit
                    .preview
                    .iter()
                    .filter(|p| !p.unchanged)
                    .map(|p| (p.from.clone(), p.to.clone()))
                    .collect();
                if pairs.is_empty() {
                    return;
                }
                Work::Rename(pairs)
            }
            _ => return,
        };
        self.dismiss(w, cx);
        self.perform(work, 0, cx)
    }
    pub fn panel_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        match k.key.as_str() {
            "escape" => self.dismiss(w, cx),
            "enter" if !k.modifiers.modified() => self.accept(w, cx),
            "tab" if self.panel == "Go to Folder" => {
                if let Some(p) = self.edit.options.first() {
                    let value = format!("{}/", p.display());
                    self.input.update(cx, |e, cx| e.set(value, 0, w, cx))
                }
            }
            "q" if k.modifiers.platform => cx.quit(),
            _ => {}
        }
    }
    pub fn dialog(&self, cx: &mut Cx) -> Div {
        let mut d = settings::sheet(self.panel.into(), cx);
        match self.panel {
            "Confirm" => {
                let choices: &[&str] = if matches!(self.ops.pending, Some(Work::Delete(_))) {
                    &["Cancel", "Delete Permanently"]
                } else {
                    &["Keep Both", "Merge", "Skip", "Cancel", "Replace"]
                };
                d.child(self.ops.detail.clone())
                    .child(row().gap_2().children(choices.iter().map(|&c| {
                        button(c, c, cx).when(matches!(c, "Replace" | "Delete Permanently"), |d| {
                            d.bg(rgb(0xbb3131))
                        })
                    })))
            }
            "Error" => d
                .child(self.ops.detail.clone())
                .child(button("OK", "Dismiss", cx)),
            "Rename" | "Batch Rename" | "Go to Folder" => {
                if self.panel == "Batch Rename" {
                    d = d
                        .child(
                            row().gap_1().children(
                                [
                                    "Format",
                                    "Add",
                                    "Replace Text",
                                    "After Name",
                                    "Case Sensitive",
                                ]
                                .into_iter()
                                .enumerate()
                                .map(|(i, c)| {
                                    settings::choice(
                                        c,
                                        match i {
                                            3 => self.edit.after,
                                            4 => self.edit.case,
                                            _ => self.edit.mode == i,
                                        },
                                        cx,
                                    )
                                }),
                            ),
                        )
                        .child(
                            ["Name|start|digits", "Text to add", "Find=>replacement"]
                                [self.edit.mode],
                        )
                }
                d = d.child(self.input.clone());
                if self.panel == "Batch Rename" {
                    d = d.child(
                        col()
                            .id("preview")
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .children(self.edit.preview.iter().take(100).map(|p| {
                                div().truncate().child(format!(
                                    "{}  →  {}  {}",
                                    name(&p.from),
                                    p.new_name,
                                    if p.conflict == RenameConflict::None {
                                        ""
                                    } else {
                                        "⚠ Conflict"
                                    }
                                ))
                            })),
                    )
                } else if self.panel == "Go to Folder" {
                    d = d.children(self.edit.options.iter().take(6).cloned().enumerate().map(
                        |(i, path)| {
                            div()
                                .id(("completion", i))
                                .truncate()
                                .child(name(&path))
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    app.dismiss(w, cx);
                                    app.go(path.clone(), cx)
                                }))
                        },
                    ))
                }
                d.child(button(
                    if self.panel == "Go to Folder" {
                        "Go"
                    } else {
                        "Rename"
                    },
                    "Accept",
                    cx,
                ))
            }
            "Actions" => d.child(
                row().flex_wrap().gap_2().children(
                    [
                        "Open",
                        "Quick Look",
                        "Rename",
                        "Duplicate",
                        "Compress",
                        "Copy",
                        "Cut",
                        "Paste",
                        "Paste Into",
                        "Copy Path",
                        "Go to Copied Path",
                        "Open in Terminal",
                        "Tags",
                        "Move to Trash",
                        "Delete Immediately",
                        "New Folder",
                        "New File",
                        "Undo",
                        "Redo",
                    ]
                    .map(|c| button(c, c, cx)),
                ),
            ),
            "Tags" => d.child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .children([6, 7, 5, 2, 4, 3, 1, 0].map(|i| {
                        button(tags::NAMES[i], tags::NAMES[i], cx)
                            .border_l_4()
                            .border_color(rgb(tags::COLORS[i]))
                    })),
            ),
            _ => self.settings_panel(cx),
        }
    }
    pub fn check_clip(&mut self, cx: &mut Cx) {
        let clip = platform::clipboard();
        if clip.stamp != self.clip.stamp {
            self.cut.clear()
        }
        self.clip = clip;
        cx.notify();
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
        let paths = || p.paths();
        let folder = p.path().to_path_buf();
        let work = match cmd {
            "Actions" | "Tags" => {
                self.panel = cmd;
                return;
            }
            "Cancel" => {
                self.dismiss(w, cx);
                return;
            }
            "Cancel Job" => {
                if let Some(s) = &self.ops.progress {
                    s.cancelled
                        .store(true, std::sync::atomic::Ordering::Relaxed)
                }
                return;
            }
            "Accept" => {
                self.accept(w, cx);
                return;
            }
            "Format" | "Add" | "Replace Text" | "After Name" | "Case Sensitive" => {
                match cmd {
                    "After Name" => self.edit.after = !self.edit.after,
                    "Case Sensitive" => self.edit.case = !self.edit.case,
                    _ => {
                        self.edit.mode =
                            usize::from(cmd == "Add") + 2 * usize::from(cmd == "Replace Text")
                    }
                }
                self.changed(cx);
                return;
            }
            "Go to Folder" => {
                self.prompt(cmd, format!("{}/", folder.display()), w, cx);
                return;
            }
            "Rename" => {
                self.rename(files(), w, cx);
                return;
            }
            "New Folder" | "New File" => Work::Create(
                folder.join(if cmd == "New Folder" {
                    "untitled folder"
                } else {
                    "untitled.txt"
                }),
                cmd == "New Folder",
            ),
            "Empty Trash" => Work::Empty,
            "Delete Immediately" if !p.selected.is_empty() => {
                let paths = paths();
                let detail = format!(
                    "Delete {} permanently? You can’t undo this action.",
                    if paths.len() == 1 {
                        name(&paths[0])
                    } else {
                        format!("{} items", paths.len())
                    }
                );
                self.confirm(Work::Delete(paths), detail, cx);
                return;
            }
            "Replace" | "Keep Both" | "Skip" | "Merge" | "Delete Permanently" => {
                let Some(work) = self.ops.pending.take() else {
                    return;
                };
                self.panel = "";
                match work {
                    Work::Delete(_) if cmd == "Delete Permanently" => work,
                    Work::Transfer(a, pairs, _) => Work::Transfer(
                        a,
                        pairs,
                        Some(match cmd {
                            "Replace" => Conflict::Replace,
                            "Merge" => Conflict::Merge,
                            "Skip" => Conflict::Skip,
                            _ => Conflict::KeepBoth,
                        }),
                    ),
                    _ => return,
                }
            }
            "Undo" | "Redo" => {
                self.undo(cmd == "Redo", cx);
                return;
            }
            "Open in Terminal" => {
                platform::terminal(
                    p.cursor
                        .and_then(|i| p.rows.get(i))
                        .filter(|r| r.is_folder() && p.selected.contains(&r.path))
                        .map(|r| r.path.clone())
                        .unwrap_or(folder),
                );
                return;
            }
            "Copy Path" => {
                let mut paths = paths();
                if paths.is_empty() {
                    paths.push(folder)
                }
                cx.write_to_clipboard(ClipboardItem::new_string(
                    paths
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                ));
                self.check_clip(cx);
                return;
            }
            "Copy" | "Cut" if !p.selected.is_empty() => {
                let selected = p.selected.clone();
                platform::put_files(files(), cmd == "Cut");
                self.check_clip(cx);
                if cmd == "Cut" {
                    self.cut = selected
                }
                return;
            }
            "Paste" | "Move Item Here" | "Paste Into" | "Go to Copied Path" => {
                let paths = platform::pasted();
                if paths.is_empty() || cmd == "Go to Copied Path" {
                    if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        self.visit_text(text, false, cx)
                    }
                    return;
                }
                let dest = if cmd == "Paste Into" || p.opts.mode == 2 {
                    p.rows
                        .iter()
                        .find(|e| {
                            p.selected.contains(&e.path)
                                && e.is_folder()
                                && !paths.contains(&e.path)
                        })
                        .map(|e| e.path.clone())
                        .unwrap_or(folder)
                } else {
                    folder
                };
                self.check_clip(cx);
                self.ops.clear_cut = self.clip.cut.then_some(self.clip.stamp);
                self.transfer(paths, dest, cmd == "Move Item Here" || self.clip.cut, cx);
                return;
            }
            _ if p.selected.is_empty() => {
                self.option(cmd, if cmd == "Smaller Icons" { -12. } else { 12. }, cx);
                return;
            }
            "Quick Look" => {
                platform::preview(paths());
                return;
            }
            "Move to Trash" => Work::Trash(paths()),
            "Compress" => Work::Compress(paths()),
            "Duplicate" => Work::Transfer(
                Action::Copy,
                paths().into_iter().map(|p| (p.clone(), p)).collect(),
                Some(Conflict::KeepBoth),
            ),
            _ => {
                if let Some(id) = tags::NAMES.iter().position(|s| *s == cmd) {
                    Work::Tags(paths(), id)
                } else {
                    self.option(cmd, if cmd == "Smaller Icons" { -12. } else { 12. }, cx);
                    return;
                }
            }
        };
        self.perform(work, 0, cx);
    }
}
