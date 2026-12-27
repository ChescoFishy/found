//! Questions, sheets and names typed in place. `panel` says which one is open;
//! there is never more than one, so Return and Escape are never ambiguous.
use super::*;
use found_core::batch_rename::{self, BatchMode, PlannedRename, RenameConflict};
use locale::trf;
use operations::Work;
use theme::look;
use view::*;

#[derive(Default)]
pub struct Edit {
    paths: Vec<(PathBuf, bool)>,
    /// Goes up with every keystroke, so an answer for old text is dropped.
    pub version: u64,
    mode: usize,
    before: bool,
    case: bool,
    digits: u32,
    preview: Vec<PlannedRename>,
    preview_scroll: UniformListScrollHandle,
    /// The version the preview was made from.
    planned: u64,
    /// Folders that go on from what is typed, and the one Return goes to.
    pub options: Vec<paths::Place>,
    pub option: Option<usize>,
    /// The path the field began with. Until it changes, `options` are the
    /// folders visited last.
    pub began: String,
    /// What is missing of the path that is typed, and where.
    pub gone: Option<(String, PathBuf)>,
    /// There is nothing at the path that was typed.
    pub missing: bool,
}
impl Edit {
    pub fn is_about(&self, path: &Path) -> bool {
        self.paths.first().is_some_and(|(p, _)| p == path)
    }
    fn conflicts(&self) -> usize {
        self.preview
            .iter()
            .filter(|p| p.conflict != RenameConflict::None)
            .count()
    }
    fn changes(&self) -> usize {
        self.preview.iter().filter(|p| !p.unchanged).count()
    }
}
/// The frame of everything that asks for something in the middle of a window.
pub fn sheet(width: f32) -> Div {
    let t = look();
    col()
        .w(px(width))
        .max_w(relative(0.95))
        .max_h(relative(0.92))
        .p(px(20.))
        .gap(px(14.))
        .bg(t.panel)
        .text_color(t.ink)
        .border_1()
        .border_color(t.line)
        .rounded(theme::round(16.))
        .shadow_lg()
        .occlude()
}
pub fn heading(text: String) -> Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

impl Browser {
    pub fn dismiss(&mut self, w: &mut Window, cx: &mut Cx) {
        // A question that is not answered is answered with no.
        if self.panel == "Confirm" {
            self.answer("Cancel", cx)
        } else {
            self.panel = ""
        }
        self.edit.version += 1;
        self.edit.preview.clear();
        self.edit.preview_scroll = Default::default();
        self.edit.options.clear();
        self.edit.gone = None;
        self.edit.missing = false;
        self.active_slider = None;
        self.close_palette();
        w.focus(&self.focus, cx);
        cx.notify()
    }
    /// A click somewhere else ends typing. A new name counts, a path does not.
    pub fn leave_field(&mut self, w: &mut Window, cx: &mut Cx) {
        match self.panel {
            "Rename" => self.accept(w, cx),
            "Sidebar Name" => self.accept_name(true, w, cx),
            "Go to Folder" | "View Options" => self.dismiss(w, cx),
            "Find" => {
                self.panel = "";
                w.focus(&self.focus, cx)
            }
            _ => {}
        }
    }
    pub fn prompt(&mut self, cmd: &'static str, value: String, w: &mut Window, cx: &mut Cx) {
        self.panel = cmd;
        self.edit.options.clear();
        self.edit.option = None;
        self.edit.missing = false;
        self.edit.gone = None;
        self.edit.began = value.clone();
        self.edit.preview.clear();
        let file = cmd == "Rename" && !self.edit.paths.first().is_some_and(|(_, dir)| *dir);
        let ext = platform::extension(&value).len();
        // Typing should replace the name but keep the extension.
        let end = if file && ext > 0 {
            value.len() - ext - 1
        } else {
            value.len()
        };
        let hint = match cmd {
            "Command Palette" => tr("Jump to folder, item, or command…"),
            "Find" => tr("Search this folder"),
            "Batch Rename" if self.edit.mode == 2 => tr("Custom Name"),
            _ => String::new(),
        };
        self.input.update(cx, |input, cx| {
            input.hint(hint);
            input.has_list = matches!(cmd, "Command Palette" | "Find" | "Go to Folder");
            input.set(value, end, w, cx)
        });
        self.changed(cx);
        cx.notify()
    }
    pub fn rename(&mut self, paths: Vec<(PathBuf, bool)>, w: &mut Window, cx: &mut Cx) {
        let inside = |(a, _): &(PathBuf, bool)| {
            let mut above = a.ancestors().skip(1);
            above.any(|dir| paths.iter().any(|(b, _)| b == dir))
        };
        if paths.is_empty() {
            return;
        }
        // Results of a search: renaming the folder would move the rest away.
        if paths.len() < 2000 && paths.iter().any(inside) {
            let title = tr("Choose a folder or what is inside it, not both.");
            self.fail(title, String::new());
            return cx.notify();
        }
        let one = paths.len() == 1;
        let text = if one {
            name(&paths[0].0)
        } else {
            String::new()
        };
        self.edit.paths = paths;
        self.edit.digits = self.edit.digits.max(2);
        if one {
            let path = self.edit.paths[0].0.clone();
            let p = self.current();
            if let Some(j) = p.rows.iter().position(|e| e.path == path) {
                p.scroll
                    .scroll_to_item(j / p.columns.max(1), ScrollStrategy::Nearest)
            }
        } else {
            self.other.update(cx, |other, _| other.fill(String::new()))
        }
        self.prompt(if one { "Rename" } else { "Batch Rename" }, text, w, cx)
    }
    /// The text changed, or an option next to it.
    pub fn changed(&mut self, cx: &mut Cx) {
        if matches!(self.panel, "Command Palette" | "Find") {
            return self.search_changed(cx);
        }
        self.edit.version += 1;
        let version = self.edit.version;
        let text = self.input.read(cx).content.to_string();
        match self.panel {
            "Go to Folder" => {
                self.edit.missing = false;
                self.edit.gone = None;
                self.edit.option = None;
                if text.trim().is_empty() || text == self.edit.began {
                    self.edit.options = self.recent_places();
                    return cx.notify();
                }
                let base = self.pane().path().to_owned();
                let task = cx
                    .background_executor()
                    .spawn(async move { paths::complete(&text, &base) });
                cx.spawn(async move |this, cx| {
                    let found = task.await;
                    this.update(cx, |app, cx| {
                        if app.edit.version == version {
                            // Return goes to the first unless the path is one.
                            app.edit.option =
                                (!found.exact && !found.places.is_empty()).then_some(0);
                            app.edit.options = match &found.gone {
                                Some((_, place)) => vec![place.clone().into()],
                                None => found.places,
                            };
                            app.edit.gone = found.gone;
                            cx.notify()
                        }
                    })
                    .ok();
                })
                .detach();
            }
            "Icon and Color" => self.type_symbol(&text, cx),
            "Batch Rename" => {
                let paths = self.edit.paths.clone();
                let other = self.other.read(cx).content.to_string();
                let mode = self.batch(text, other);
                let task = cx
                    .background_executor()
                    .spawn(async move { batch_rename::plan(&paths, &mode) });
                cx.spawn(async move |this, cx| {
                    let preview = task.await;
                    this.update(cx, |app, cx| {
                        if app.edit.version == version {
                            app.edit.preview = preview;
                            app.edit.planned = version;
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
    fn batch(&self, text: String, other: String) -> BatchMode {
        // Finder shows a slash where the disk has a colon.
        let text = text.replace('/', ":");
        let after_name = !self.edit.before;
        match self.edit.mode {
            0 => BatchMode::Replace {
                find: text,
                replace: other.replace('/', ":"),
                case_sensitive: self.edit.case,
            },
            1 => BatchMode::Add { text, after_name },
            _ => BatchMode::Format {
                base_name: text,
                start_number: other.trim().parse().unwrap_or(1).clamp(0, 1_000_000_000),
                padding: self.edit.digits,
                after_name,
            },
        }
    }
    /// Go where a text says. In the editor it stays open if that is nowhere.
    pub fn visit_text(&mut self, text: String, typed: bool, cx: &mut Cx) {
        let base = self.pane().path().to_owned();
        let ticket = self.pane().ticket;
        let version = self.edit.version;
        let task = cx.background_executor().spawn(async move {
            let exact = paths::candidates(&text, typed.then_some(base.as_path()))
                .into_iter()
                .find_map(Entry::read);
            // Return can come before the list does.
            exact.or_else(|| {
                let places = typed.then(|| paths::complete(&text, &base).places)?;
                Entry::read(places.into_iter().next()?.path)
            })
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            this.update(cx, move |app, cx| {
                if app.pane().ticket != ticket || typed && app.edit.version != version {
                    return;
                }
                match found {
                    Some(e) => {
                        if typed {
                            app.panel = "";
                            app.edit.options.clear()
                        }
                        app.show_file(e.path, e.is_dir && !e.is_package, cx)
                    }
                    None if typed => app.edit.missing = true,
                    None => app.announce(
                        tr("What was copied is not the path of anything here"),
                        "questionmark.folder",
                        cx,
                    ),
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    /// Open a folder, or the folder of a file with the file chosen.
    pub fn show_file(&mut self, path: PathBuf, folder: bool, cx: &mut Cx) {
        if folder {
            return self.go(path, cx);
        }
        let Some(parent) = path.parent() else { return };
        self.go(parent.to_owned(), cx);
        let p = self.current();
        p.selected = HashSet::from([path]).into();
        p.reveal = true
    }
    pub fn accept(&mut self, w: &mut Window, cx: &mut Cx) {
        let text = self.input.read(cx).content.to_string();
        let work = match self.panel {
            "Go to Folder" => {
                if let Some(path) = self.edit.option.and_then(|n| self.edit.options.get(n)) {
                    let path = path.path.clone();
                    self.dismiss(w, cx);
                    return self.go(path, cx);
                }
                return self.visit_text(text, true, cx);
            }
            "Rename" => {
                let path = self.edit.paths[0].0.clone();
                let to = path.with_file_name(text.replace('/', ":"));
                let named = !matches!(text.as_str(), "" | "." | "..") && !text.contains('\0');
                self.dismiss(w, cx);
                if !named || path == to {
                    return;
                }
                Work::Rename(vec![(path, to)])
            }
            "Batch Rename" => {
                // Return can come before the plan for what was typed last.
                let old = self.edit.planned != self.edit.version;
                if old || self.edit.conflicts() > 0 || self.edit.changes() == 0 {
                    return;
                }
                let pairs = self.edit.preview.iter().filter(|p| !p.unchanged);
                let pairs = pairs.map(|p| (p.from.clone(), p.to.clone())).collect();
                self.dismiss(w, cx);
                Work::Rename(pairs)
            }
            _ => return,
        };
        self.perform(work, Default::default(), cx)
    }
    pub fn panel_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        let path = self.panel == "Go to Folder";
        if self.customize_key(k, w, cx) {
            return;
        }
        if self.panel == "View Options" && self.slider_key(k, cx) {
            return;
        }
        match k.key.as_str() {
            "escape" => self.run("Dismiss", w, cx),
            "enter" if k.modifiers.modified() => {}
            "enter" => match self.panel {
                // Deleting for good takes a click.
                "Confirm" if self.asks_to_delete() => {}
                "Confirm" => self.run("Keep Both", w, cx),
                update::PANEL => self.accept_update(w, cx),
                "Error" | "About Found" => self.dismiss(w, cx),
                _ => self.accept(w, cx),
            },
            "tab" if path => self.complete(w, cx),
            "tab" if self.panel == "Batch Rename" && self.edit.mode != 1 => {
                let next = if self.input.focus_handle(cx).is_focused(w) {
                    &self.other
                } else {
                    &self.input
                };
                let next = next.focus_handle(cx);
                w.focus(&next, cx)
            }
            "up" | "down" if path => {
                let n = self.edit.options.len().min(8);
                if n > 0 {
                    self.edit.option = Some(match (self.edit.option, k.key == "down") {
                        (None, true) => 0,
                        (None, false) => n - 1,
                        (Some(i), true) => (i + 1) % n,
                        (Some(i), false) => (i + n - 1) % n,
                    })
                }
                cx.notify()
            }
            _ => {}
        }
    }
    /// As far as all the folders that match agree, or into the chosen one.
    fn complete(&mut self, w: &mut Window, cx: &mut Cx) {
        let e = &self.edit;
        let Some(first) = e.options.first().filter(|_| e.gone.is_none()) else {
            return w.play_system_bell();
        };
        let text = self.input.read(cx).content.to_string();
        let typed = text.rsplit('/').next().unwrap_or_default();
        let names = || e.options.iter().map(|p| name(&p.path));
        let common = paths::common(names());
        let longer = common.chars().count() > typed.chars().count()
            && found_core::name::fold(&common).starts_with(&found_core::name::fold(typed));
        let parent = first.path.parent();
        let together = e.options.iter().all(|p| p.path.parent() == parent);
        let chosen = e.option.unwrap_or(0);
        // As in a shell, as long as the arrows did not choose one.
        let value = if chosen == 0 && longer && together && e.options.len() > 1 {
            format!("{}{common}", &text[..text.len() - typed.len()])
        } else {
            let path = &e.options.get(chosen).unwrap_or(first).path;
            format!("{}/", paths::short(path)).replace("//", "/")
        };
        self.input
            .update(cx, |input, cx| input.set(value, 0, w, cx))
    }
    /// Where one was before, the way back first and then the places used most.
    /// Whoever has not been anywhere yet is offered the favorites.
    fn recent_places(&self) -> Vec<paths::Place> {
        let here = self.pane().path();
        let mut ranked = self.settings.layout.ranked_places();
        ranked.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
        let visited = ranked.iter().filter(|(_, score)| *score > 0);
        let back = self.pane().history.along(false).cloned();
        let before = back.chain(visited.map(|(p, _)| p.clone()));
        let some = |places: &mut dyn Iterator<Item = PathBuf>| {
            let mut all: Vec<paths::Place> = vec![];
            for path in places {
                let known = all.iter().any(|p| p.path == path);
                if path != here && !known && !self.custom.is_missing(&path) {
                    all.push(path.into());
                    if all.len() == 8 {
                        break;
                    }
                }
            }
            all
        };
        let recent = some(&mut before.into_iter());
        if recent.is_empty() {
            return some(&mut ranked.iter().map(|(p, _)| p.clone()));
        }
        recent
    }
    fn asks_to_delete(&self) -> bool {
        let first = self.questions.front();
        first.is_some_and(|(q, _)| matches!(q.work, Work::Delete(..)))
    }
    pub fn dialog(&self, w: &mut Window, cx: &mut Cx) -> AnyElement {
        if customize::is_panel(self.panel) || self.panel == "Sidebar Name" {
            return self.customize_panel(cx);
        }
        let close = |cx: &mut Cx| {
            row()
                .justify_end()
                .child(main_button(tr("Close"), "Dismiss", cx))
        };
        let dialog = match self.panel {
            _ if self.theme_prompt_open() => self.theme_dialog(cx),
            "Command Palette" => self.palette(w, cx),
            "Confirm" => self.question(cx),
            "Error" => self
                .message_box(
                    "exclamationmark.triangle.fill",
                    self.trouble.0.clone(),
                    self.trouble.1.clone(),
                )
                .child(close(cx)),
            "Batch Rename" => self.batch_sheet(w, cx),
            update::PANEL => self.update_sheet(w, cx),
            "View Options" => div().child(self.view_options(w, cx)),
            _ => {
                let version = update::VERSION;
                let words = format!("{}\n{version}", tr("File manager for macOS"));
                self.message_box("folder.fill", "Found".into(), words)
                    .child(close(cx))
            }
        };
        dialog.into_any_element()
    }
    /// A symbol, what it is about, and why.
    pub fn message_box(&self, icon: &str, title: String, detail: String) -> Div {
        let t = look();
        let color = if icon.starts_with("folder") {
            t.accent
        } else {
            rgb(0xFFB800)
        };
        let words = col()
            .id("message")
            .role(Role::AlertDialog)
            .aria_label(title.clone())
            .flex_1()
            .min_w_0()
            .gap(px(5.))
            .child(heading(title))
            .when(!detail.is_empty(), |d| {
                d.child(div().text_size(px(12.)).text_color(t.soft).child(detail))
            });
        sheet(430.).child(
            row()
                .items_start()
                .gap(px(14.))
                .child(symbol(icon, 30., color))
                .child(words),
        )
    }
    fn question(&self, cx: &mut Cx) -> Div {
        let Some((q, _)) = self.questions.front() else {
            return div();
        };
        let t = look();
        let side = |s: &operations::Side| {
            col()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(2.))
                .text_size(px(11.))
                .children(s.icon.as_ref().map(|i| div().mb(px(4.)).child(i.show())))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(s.title.clone()),
                )
                .children(
                    s.facts
                        .iter()
                        .map(|f| div().text_color(t.soft).child(f.clone())),
                )
        };
        let mut buttons = vec![];
        if self.asks_to_delete() {
            buttons.push(button(tr("Cancel"), "Cancel", cx));
            buttons.push(risky(button(tr(q.yes), "Delete Permanently", cx)))
        } else {
            if q.skip {
                buttons.push(button(tr("Skip"), "Skip", cx))
            }
            buttons.push(risky(button(tr("Replace"), "Replace", cx)));
            buttons.push(button(tr("Cancel"), "Cancel", cx));
            if q.merge {
                buttons.push(button(tr("Merge"), "Merge", cx))
            }
            buttons.push(main_button(tr("Keep Both"), "Keep Both", cx))
        }
        self.message_box(
            "exclamationmark.triangle.fill",
            q.title.clone(),
            q.detail.clone(),
        )
        .when(!q.sides.is_empty(), |d| {
            d.child(
                row()
                    .items_start()
                    .gap(px(12.))
                    .children(q.sides.iter().map(side)),
            )
        })
        .child(row().justify_end().gap(px(8.)).children(buttons))
    }
    fn batch_sheet(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let e = &self.edit;
        let row_of = |label: &str, control: AnyElement| {
            row()
                .gap(px(8.))
                .child(div().w(px(120.)).text_right().child(tr(label)))
                .child(div().flex_1().min_w_0().child(control))
        };
        let tabs = ["Replace Text", "Add Text", "Format"]
            .into_iter()
            .enumerate();
        let tabs = tabs.map(|(i, cmd)| {
            let on = e.mode == i;
            row()
                .id(cmd)
                .role(Role::Tab)
                .aria_label(tr(cmd))
                .aria_selected(on)
                .h(px(22.))
                .px(px(14.))
                .rounded(theme::round(6.))
                .when(on, |d| d.bg(t.accent).text_color(on_accent(&t)))
                .child(tr(cmd))
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.edit.mode = i;
                    let start = if i == 2 { "1" } else { "" };
                    app.other
                        .update(cx, |other, _| other.fill(start.to_owned()));
                    app.prompt("Batch Rename", String::new(), w, cx)
                }))
        });
        let tabs: Vec<_> = tabs.collect();
        let places = |app: &Browser| {
            let now = app.edit.before;
            [("After Name", false), ("Before Name", true)]
                .map(|(title, before)| {
                    settings::choice(tr(title), now == before, move |app, _, cx| {
                        app.edit.before = before;
                        app.changed(cx)
                    })
                })
                .into()
        };
        let position = |app: &Browser, cx: &mut Cx| {
            row()
                .child(settings::menu_button("position", places, app, cx))
                .into_any_element()
        };
        let focused = |input: &Entity<input::TextInput>, cx: &Cx| {
            let on = input.focus_handle(cx).is_focused(w);
            div()
                .px(px(5.))
                .py(px(1.))
                .rounded(theme::round(6.))
                .bg(t.field)
                .border_1()
                .border_color(if on { t.accent } else { t.line })
                .child(input.clone())
                .into_any_element()
        };
        // Reserve four rows so switching modes leaves the preview and buttons in place.
        let mut form = col().min_h(px(120.)).gap(px(8.));
        let first = focused(&self.input, cx);
        let second = focused(&self.other, cx);
        form = match e.mode {
            0 => form
                .child(row_of("Find:", first))
                .child(row_of("Replace with:", second))
                .child(row_of(
                    "",
                    settings::checkbox("case", tr("Match case"), e.case, cx, |app, _, cx| {
                        app.edit.case = !app.edit.case;
                        app.changed(cx)
                    })
                    .into_any_element(),
                )),
            1 => form
                .child(row_of("Text:", first))
                .child(row_of("Position:", position(self, cx))),
            _ => {
                let digits = |app: &Browser| {
                    let now = app.edit.digits;
                    let samples = [
                        "1 (1, 2, 3)",
                        "2 (01, 02, 03)",
                        "3 (001, 002, 003)",
                        "4 (0001, 0002)",
                    ];
                    (1..5)
                        .zip(samples)
                        .map(|(n, title)| {
                            settings::choice(title, now == n, move |app, _, cx| {
                                app.edit.digits = n;
                                app.changed(cx)
                            })
                        })
                        .collect()
                };
                form.child(row_of("Base Name:", first))
                    .child(row_of(
                        "Start numbers at:",
                        div().w(px(80.)).child(second).into_any_element(),
                    ))
                    .child(row_of(
                        "Digits:",
                        row()
                            .child(settings::menu_button("digits", digits, self, cx))
                            .into_any_element(),
                    ))
                    .child(row_of("Position:", position(self, cx)))
            }
        };
        let conflicts = e.conflicts();
        let changes = e.changes();
        let status = match (conflicts, changes) {
            (1, _) => tr("1 name conflict must be resolved before renaming."),
            (0, 0) => tr("No items will change."),
            (0, 1) => tr("1 item will be renamed."),
            (0, n) => trf("%d items will be renamed.", &[&n]),
            (n, _) => trf("%d name conflicts must be resolved before renaming.", &[&n]),
        };
        let count = e.preview.len();
        let list = uniform_list(
            "preview",
            count,
            cx.processor(|app, range: std::ops::Range<usize>, _, _| {
                let t = look();
                range
                    .filter_map(|i| app.edit.preview.get(i))
                    .map(|p| {
                        let bad = p.conflict != RenameConflict::None;
                        let side = || {
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis_middle()
                        };
                        row()
                            .h(px(22.))
                            .w_full()
                            .pl(px(8.))
                            .pr(px(14.))
                            .gap(px(8.))
                            .text_size(px(13.))
                            .child(side().child(name(&p.from)))
                            .child(
                                side()
                                    .when(bad, |d| d.text_color(t.danger))
                                    .when(p.unchanged, |d| d.text_color(t.soft))
                                    .when(bad, |d| {
                                        d.flex().items_center().gap(px(4.)).child(symbol(
                                            "exclamationmark.triangle.fill",
                                            11.,
                                            t.danger,
                                        ))
                                    })
                                    .child(p.new_name.replace(':', "/")),
                            )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&e.preview_scroll)
        .size_full();
        let list = self.scrolled("rename-scroll", list, &e.preview_scroll, cx);
        let ready = e.planned == e.version && conflicts == 0 && changes > 0;
        let title = |text| {
            div()
                .flex_1()
                .font_weight(FontWeight::MEDIUM)
                .child(tr(text))
        };
        let titles = row()
            .h(px(24.))
            .flex_shrink_0()
            .pl(px(8.))
            .pr(px(14.))
            .gap(px(8.))
            .text_size(px(11.))
            .border_b_1()
            .border_color(t.line)
            .child(title("Current Name"))
            .child(title("New Name"));
        sheet(560.)
            .child(heading(trf("Rename %d Items", &[&e.paths.len()])))
            .child(
                row().justify_center().child(
                    row()
                        .id("modes")
                        .role(Role::TabList)
                        .p(px(2.))
                        .rounded(theme::round(8.))
                        .bg(t.button)
                        .children(tabs),
                ),
            )
            .child(form)
            .child(
                col()
                    .h(px(196.))
                    .rounded(theme::round(8.))
                    .border_1()
                    .border_color(t.line)
                    .bg(t.field)
                    .child(titles)
                    .child(div().flex_1().min_h_0().child(list)),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.))
                            .text_color(if conflicts > 0 { t.danger } else { t.soft })
                            .child(status),
                    )
                    .child(button(tr("Cancel"), "Dismiss", cx))
                    .child(if ready {
                        main_button(tr("Rename"), "Accept", cx)
                    } else {
                        disabled_button(tr("Rename"), "Accept")
                    }),
            )
    }
}
pub fn risky(button: theme::Highlight) -> theme::Highlight {
    button.text_color(look().danger)
}
