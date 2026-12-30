//! A branch's history in the project inspector. Reading another branch never
//! changes HEAD, the index or files in the checkout.
use super::*;
use context::Choices;
use git::CommittedFile;
use graph::Branch;
use inspector::{Diff, Place};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Section {
    Commits,
    Files,
    Diff,
}

const SECTIONS: [Section; 3] = [Section::Commits, Section::Files, Section::Diff];
const HEADER: f32 = 32.;
const DIVIDER: f32 = 10.;
const BODY: f32 = 42.;
const WEIGHTS: [f32; 3] = [40., 24., 36.];

struct Layout {
    closed: [bool; 3],
    hidden: [bool; 3],
    headers: [f32; 3],
    bodies: [f32; 3],
    floating: Option<Section>,
    weights: [f32; 3],
    height: Rc<Cell<f32>>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            closed: [false; 3],
            hidden: [false, false, true],
            headers: [1., 1., 0.],
            bodies: [1., 1., 0.],
            floating: None,
            weights: WEIGHTS,
            height: Default::default(),
        }
    }
}

impl Layout {
    // A collapsed section keeps its share for when it opens again.
    fn neighbors(&self, split: usize) -> Option<(usize, usize)> {
        let above = (0..split)
            .rev()
            .find(|&n| !self.closed[n] && !self.hidden[n])?;
        let below = (split..3).find(|&n| !self.closed[n] && !self.hidden[n])?;
        Some((above, below))
    }

    fn resize(&mut self, split: usize, start: [f32; 3], delta: f32) {
        let Some((a, b)) = self.neighbors(split) else {
            return;
        };
        let visible = self.hidden.iter().filter(|&&h| !h).count() as f32;
        let mut extra = self.height.get() - HEADER * visible - DIVIDER * (visible - 1.);
        let mut total = 0.;
        for (n, weight) in start.into_iter().enumerate() {
            if !self.closed[n] && !self.hidden[n] {
                extra -= BODY;
                total += weight;
            }
        }
        if !delta.is_finite() || extra <= 0. {
            return;
        }
        let (lo, hi) = (1. - start[a], start[b] - 1.);
        if !lo.is_finite() || !hi.is_finite() || lo > hi {
            return;
        }
        let shift = (delta * total / extra).clamp(lo, hi);
        self.weights[a] = start[a] + shift;
        self.weights[b] = start[b] - shift;
    }
}

#[derive(Default)]
pub(super) struct Log {
    /// None follows the checkout, including a detached HEAD.
    branch: Option<Branch>,
    rows: Option<Vec<u32>>,
    selected: usize,
    layout: Layout,
    scroll: UniformListScrollHandle,
    files: Option<git::Result<Vec<CommittedFile>>>,
    file: Option<usize>,
    file_editable: bool,
    files_scroll: UniformListScrollHandle,
    patch: Option<git::Result<Option<Diff>>>,
    patch_scroll: UniformListScrollHandle,
    reading: Option<archive::Leash>,
    pub(super) editor: Option<Entity<inspector::editor::TextEditor>>,
    pub(super) editor_sub: Option<Subscription>,
    pub(super) editor_path: Option<PathBuf>,
    pub(super) saving: bool,
}

impl Log {
    pub fn clear_editor(&mut self) {
        self.editor = None;
        self.editor_sub = None;
        self.editor_path = None;
        self.saving = false;
    }

    pub fn selected_file_path(&self, root: &Path) -> Option<PathBuf> {
        let files = self.files.as_ref()?.as_ref().ok()?;
        let file = files.get(self.file?)?;
        Some(root.join(&file.file))
    }

    pub fn refresh(&mut self) {
        *self = Self {
            branch: self.branch.take(),
            layout: Layout {
                weights: self.layout.weights,
                ..Default::default()
            },
            ..Default::default()
        };
    }

    fn commit<'a>(&self, history: &'a History) -> Option<&'a graph::Commit> {
        let id = *self.rows.as_ref()?.get(self.selected)?;
        history.commits.get(id as usize)
    }

    #[cfg(feature = "snapshots")]
    pub fn told(&self, history: &History) -> Option<String> {
        let commit = self.commit(history)?;
        let files = self.files.as_ref()?.as_ref().ok()?;
        let Some(file) = self.file.and_then(|n| files.get(n)) else {
            return Some(format!(
                "history {} files {} no preview closed {:?} hidden {:?} floating {:?} weights {:.0?}",
                commit.subject,
                files.len(),
                self.layout.closed,
                self.layout.hidden,
                self.layout.floating,
                self.layout.weights
            ));
        };
        let diff = self.patch.as_ref()?.as_ref().ok()?.as_ref();
        let editing = self
            .editor_path
            .as_ref()
            .filter(|_| self.editor.is_some())
            .map(|p| format!(" editing {}", name(p)))
            .unwrap_or_default();
        Some(format!(
            "history {} file {} +{} -{} closed {:?} floating {:?} weights {:.0?}{editing}",
            commit.subject,
            file.file.display(),
            diff.map_or(0, |d| d.added),
            diff.map_or(0, |d| d.removed),
            self.layout.closed,
            self.layout.floating,
            self.layout.weights
        ))
    }
}

impl Browser {
    pub(super) fn history_motion(&mut self, i: usize, w: &mut Window) {
        let log = &mut self.projects.maps[i].log;
        let layout = &mut log.layout;
        let was = layout.bodies[2];
        for n in 1..3 {
            let key = i * 3 + n;
            layout.headers[n] = theme::unfolding(("log-show", key), !layout.hidden[n], w);
            layout.bodies[n] = theme::unfolding(
                ("log-unfold", key),
                !layout.hidden[n] && !layout.closed[n],
                w,
            );
        }
        if layout.bodies[2] > was
            && let Some(n) = log.file
        {
            log.files_scroll.scroll_to_item(n, ScrollStrategy::Nearest);
        }
        if layout.headers[2] == 0. && log.file.is_none() {
            log.patch = None;
        }
    }

    /// Only the newest selection can deliver a file list or a diff.
    fn log_read<T: Send + 'static>(
        &mut self,
        i: usize,
        cx: &mut Cx,
        read: impl FnOnce(&Path, &str, &archive::Stop) -> git::Result<T> + Send + 'static,
        done: impl FnOnce(&mut Browser, git::Result<T>, &mut Cx) + 'static,
    ) {
        let map = &mut self.projects.maps[i];
        let Some(commit) = map.history.as_deref().and_then(|h| map.log.commit(h)) else {
            return;
        };
        let (root, hash) = (map.root.clone(), commit.hash.clone());
        let leash = archive::Leash::default();
        let stop = leash.stop();
        map.log.reading = Some(leash);
        let task = cx.background_executor().spawn(async move {
            let result = read(&root, &hash, &stop);
            (stop, result)
        });
        cx.spawn(async move |this, cx| {
            let (stop, result) = task.await;
            this.update(cx, |app, cx| {
                if !stop.is_asked() {
                    app.projects.maps[i].log.reading = None;
                    done(app, result, cx);
                    cx.notify()
                }
            })
            .ok();
        })
        .detach()
    }

    fn log_select(&mut self, i: usize, selected: usize, cx: &mut Cx) {
        let log = &mut self.projects.maps[i].log;
        log.clear_editor();
        log.selected = selected;
        log.files = None;
        log.files_scroll = Default::default();
        log.file = None;
        log.layout.hidden[1] = false;
        log.layout.closed[1] = false;
        log.layout.hidden[2] = true;
        log.patch = None;
        self.log_read(i, cx, git::commit_files, move |app, files, _| {
            app.projects.maps[i].log.files = Some(files);
        });
        cx.notify();
    }

    pub(super) fn open_in_history(
        &mut self,
        i: usize,
        branch: Option<Branch>,
        commit_hash: Box<str>,
        cx: &mut Cx,
    ) {
        self.projects.maps[i].close_wing();
        self.configure(cx, |p| {
            p.set_project_tab(ProjectTab::History);
        });
        let map = &mut self.projects.maps[i];
        map.log.branch = branch;
        map.log.refresh();
        if let Some(history) = map.history.clone() {
            let rows = history.log(&map.root, map.log.branch.as_ref());
            let idx = rows
                .iter()
                .position(|&id| history.commits[id as usize].hash == commit_hash)
                .unwrap_or(0);
            let any = !rows.is_empty();
            map.log.rows = Some(rows);
            if any {
                self.log_select(i, idx, cx);
                self.projects.maps[i]
                    .log
                    .scroll
                    .scroll_to_item(idx, ScrollStrategy::Center);
            }
        }
        cx.notify();
    }

    fn log_file(&mut self, i: usize, n: usize, cx: &mut Cx) {
        let log = &mut self.projects.maps[i].log;
        let Some(Ok(files)) = &log.files else { return };
        let Some(file) = files.get(n).cloned() else {
            return;
        };
        log.clear_editor();
        log.file = Some(n);
        log.file_editable = false;
        log.layout.hidden[2] = false;
        log.layout.closed[2] = false;
        log.files_scroll.scroll_to_item(n, ScrollStrategy::Nearest);
        log.patch = None;
        log.reading = None;
        log.patch_scroll = Default::default();
        self.log_read(
            i,
            cx,
            move |root, hash, stop| {
                let full = root.join(&file.file);
                let editable =
                    file.counts.is_some() && full.is_file() && !inspector::is_away(&full);
                if file.counts.is_none() {
                    return Ok((None, editable));
                }
                let patch = git::commit_patch(root, hash, &file, stop)?;
                Ok((inspector::parse_commit(&patch, &name(&file.file)), editable))
            },
            move |app, result, _| match result {
                Ok((patch, editable)) => {
                    app.projects.maps[i].log.file_editable = editable;
                    app.projects.maps[i].log.patch = Some(Ok(patch));
                }
                Err(e) => {
                    app.projects.maps[i].log.file_editable = false;
                    app.projects.maps[i].log.patch = Some(Err(e));
                }
            },
        );
        cx.notify()
    }

    fn log_branches(&self, i: usize, w: &Window, cx: &mut Cx) {
        let map = &self.projects.maps[i];
        let Some(history) = &map.history else { return };
        let Some((_, tree)) = self.mapped(i) else {
            return;
        };
        let mut menu = Choices::default();
        let add = |menu: &mut Choices, title: String, branch: Option<Branch>| {
            let root = map.root.clone();
            menu.line(
                title,
                true,
                Some(map.log.branch == branch),
                None,
                move |app, _, _| {
                    let map = &mut app.projects.maps[i];
                    if map.root == root && map.log.branch != branch {
                        map.log.branch = branch;
                        map.log.refresh();
                    }
                },
            );
        };
        add(&mut menu, tree.branch.clone(), None);
        for remote in [false, true] {
            menu.rule();
            for b in history.branches().filter(|b| b.remote == remote) {
                if remote || tree.detached || b.name != tree.branch {
                    add(&mut menu, b.name.clone(), Some(b));
                }
            }
        }
        menu.open(w, cx)
    }

    pub(super) fn history_view(&mut self, i: usize, place: Place, width: f32, cx: &mut Cx) -> Div {
        let map = &mut self.projects.maps[i];
        if let Some(error) = &map.error {
            return message(error.clone());
        }
        let Some(history) = map.history.clone() else {
            return message(tr("Reading history…"));
        };
        if map.log.rows.is_none() {
            if let Some(branch) = &map.log.branch
                && !history.branches().any(|b| b == *branch)
            {
                map.log.branch = None;
            }
            let rows = history.log(&map.root, map.log.branch.as_ref());
            let any = !rows.is_empty();
            map.log.rows = Some(rows);
            if any {
                self.log_select(i, 0, cx);
            } else {
                map.log.layout.floating = None;
            }
        }
        let log = &self.projects.maps[i].log;
        if log.rows.as_ref().is_some_and(Vec::is_empty) {
            return col()
                .size_full()
                .text_size(px(12.))
                .child(self.branch_header(i, width, cx).flex_none())
                .child(message(tr(if history.cut {
                    "Older commits"
                } else {
                    "No commits yet"
                })));
        }
        let height = log.layout.height.clone();
        let mut panel = col()
            .relative()
            .size_full()
            .overflow_hidden()
            .text_size(px(12.))
            .child(
                canvas(
                    move |b, _, _| height.set(b.size.height.into()),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        let mut above = 0f32;
        for section in SECTIONS {
            let n = section as usize;
            let (shown, open, weight, floating) = {
                let layout = &self.projects.maps[i].log.layout;
                (
                    layout.headers[n],
                    layout.bodies[n],
                    layout.weights[n],
                    layout.floating,
                )
            };
            if shown <= 0. {
                continue;
            }
            if above > 0. {
                panel = panel.child(
                    self.history_divider(i, n, cx)
                        .h(px(DIVIDER * above.min(shown))),
                );
            }
            above = above.max(shown);
            panel = panel.child(
                self.history_header(i, section, place, width, false, cx)
                    .id(("log-head", n))
                    .overflow_hidden()
                    .h(px(HEADER * shown))
                    .opacity(shown),
            );
            if open > 0. {
                let body = col()
                    .min_h_0()
                    .overflow_hidden()
                    .opacity(open)
                    .flex_basis(px(BODY * open))
                    .flex_grow(weight * open);
                panel = panel.child(body.when(floating != Some(section), |d| {
                    d.child(self.history_body(i, section, place, width, cx))
                }));
            }
        }
        panel
    }

    fn history_divider(&self, i: usize, split: usize, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let layout = &self.projects.maps[i].log.layout;
        let enabled = layout.neighbors(split).is_some();
        let held = matches!(self.grab, Some(Grab::History(p, s, ..)) if p == i && s == split);
        row()
            .id(("log-split", split))
            .group("log-split")
            .h(px(DIVIDER))
            .flex_shrink_0()
            .justify_center()
            .child(div().w_full().h(px(1.)).bg(t.line))
            .when(enabled, |d| {
                d.cursor_ns_resize()
                    .child(
                        div()
                            .absolute()
                            .w(px(32.))
                            .h(px(3.))
                            .rounded_full()
                            .bg(if held { t.accent } else { t.faint })
                            .group_hover("log-split", move |s| s.bg(t.accent)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let layout = &mut app.projects.maps[i].log.layout;
                            if e.click_count == 2 {
                                layout.weights = WEIGHTS;
                            } else {
                                app.grab =
                                    Some(Grab::History(i, split, e.position.y, layout.weights));
                            }
                            cx.notify()
                        }),
                    )
            })
    }

    pub(crate) fn drag_history(&mut self, i: usize, split: usize, start: [f32; 3], delta: Pixels) {
        self.projects.maps[i]
            .log
            .layout
            .resize(split, start, delta.into());
    }

    pub(crate) fn has_history_overlay(&self, i: usize) -> bool {
        let map = &self.projects.maps[i];
        map.log.layout.floating.is_some()
            && self.shows_map(i)
            && self.projects.index.prefs.history
            && map.error.is_none()
    }

    pub(crate) fn restore_history(&mut self, i: usize) -> bool {
        let log = &mut self.projects.maps[i].log;
        // A row chosen in the larger list can be below the fold back in Info.
        match log.layout.floating.take() {
            Some(Section::Commits) => log
                .scroll
                .scroll_to_item(log.selected, ScrollStrategy::Nearest),
            Some(Section::Files) => {
                if let Some(n) = log.file {
                    log.files_scroll.scroll_to_item(n, ScrollStrategy::Nearest);
                }
            }
            Some(Section::Diff) => {}
            None => return false,
        }
        true
    }

    pub(crate) fn history_overlay(
        &mut self,
        i: usize,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> Option<Stateful<Div>> {
        let map = &self.projects.maps[i];
        let section = map.log.layout.floating?;
        if !self.shows_map(i) || !self.projects.index.prefs.history || map.error.is_some() {
            return None;
        }
        let t = look();
        const INSET: f32 = 8.;
        const PAD: f32 = 10.;
        let inner = width - 2. * (INSET + PAD + 1.);
        let header = self.history_header(i, section, place, inner, true, cx);
        let body = self.history_body(i, section, place, inner, cx);
        let card = col()
            .id(("history-window", i))
            .size_full()
            .occlude()
            .p(px(PAD))
            .gap(px(6.))
            .text_size(px(12.))
            .bg(over(
                if t.theme.modern { t.list } else { t.window },
                t.panel,
            ))
            .border_1()
            .border_color(t.divider)
            .rounded(theme::round(12.))
            .shadow_lg()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(header)
            .child(
                col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(body),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .p(px(INSET))
                .bg(part(rgb(0), 0.22))
                .id(("history-backdrop", i))
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.restore_history(i);
                    cx.notify()
                }))
                .child(theme::arrive(
                    card,
                    ("log-window", section as usize),
                    point(0., 8.),
                    t.theme.quick,
                )),
        )
    }

    fn history_header(
        &mut self,
        i: usize,
        section: Section,
        place: Place,
        width: f32,
        floating: bool,
        cx: &mut Cx,
    ) -> Div {
        let n = section as usize;
        let closed = self.projects.maps[i].log.layout.closed[n];
        let t = look();
        let label = tr(match section {
            Section::Commits => "History",
            Section::Files => "Changed files",
            Section::Diff => "File changes",
        });
        let mut head = row().h(px(HEADER)).flex_shrink_0().gap(px(5.));
        let removable = !floating && section != Section::Commits;
        if removable {
            let (icon, title) = if closed {
                ("chevron.right", "Expand")
            } else {
                ("chevron.down", "Collapse")
            };
            head = head.child(
                tool_button("log-fold", icon, format!("{} · {label}", tr(title)), false).on_click(
                    cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.projects.maps[i].log.layout.closed[n] = !closed;
                        cx.notify()
                    }),
                ),
            );
        }
        let mut diff_controls: Vec<AnyElement> = vec![];
        let title = match section {
            Section::Commits => self.branch_header(i, width, cx),
            Section::Files => self.files_header(i),
            Section::Diff => {
                let (full_path, diff_counts, path, editor, saving, file_editable) = {
                    let map = &self.projects.maps[i];
                    let file = map
                        .log
                        .files
                        .as_ref()
                        .and_then(|v| v.as_ref().ok())
                        .and_then(|v| v.get(map.log.file?));
                    let full_path = file.map(|f| map.root.join(&f.file));
                    let diff_counts = file.and_then(|f| f.counts);
                    let path = file
                        .map(|f| f.file.to_string_lossy().into_owned())
                        .unwrap_or_else(|| label.clone());
                    (
                        full_path,
                        diff_counts,
                        path,
                        map.log.editor.clone(),
                        map.log.saving,
                        map.log.file_editable,
                    )
                };
                let (editing, dirty) = match &editor {
                    Some(ed) => (true, ed.read(cx).is_dirty()),
                    None => (false, false),
                };
                if editing {
                    diff_controls.push(
                        row()
                            .id("log-edit-cancel")
                            .role(Role::Button)
                            .aria_label(tr(if dirty { "Cancel" } else { "Done" }))
                            .h(px(21.))
                            .px(px(7.))
                            .rounded(theme::round(5.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(t.ink)
                            .hover(|s| s.bg(look().hover))
                            .child(tr(if dirty { "Cancel" } else { "Done" }))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.stop_editing(i, inspector::EditSlot::History, w, cx);
                            }))
                            .into_any_element(),
                    );
                    diff_controls.push(
                        row()
                            .id("log-edit-save")
                            .role(Role::Button)
                            .aria_label(tr("Save"))
                            .h(px(21.))
                            .px(px(7.))
                            .rounded(theme::round(5.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .bg(if dirty { t.accent_fill } else { t.pressed })
                            .text_color(if dirty { t.on_accent } else { t.soft })
                            .when(!saving, |d| {
                                d.on_click(cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.save_editing(i, inspector::EditSlot::History, true, w, cx);
                                }))
                            })
                            .tooltip(tip(format!("{} (⌘S)", tr("Save"))))
                            .child(tr("Save"))
                            .into_any_element(),
                    );
                } else if let Some(edit_path) = full_path
                    .as_ref()
                    .filter(|_| file_editable)
                    .cloned()
                {
                    diff_controls.push(
                        row()
                            .id("log-edit")
                            .role(Role::Button)
                            .aria_label(tr("Edit File"))
                            .size(px(21.))
                            .justify_center()
                            .rounded(theme::round(5.))
                            .hover(|s| s.bg(look().hover))
                            .cursor_pointer()
                            .child(symbol("pencil", 11., t.ink))
                            .tooltip(tip(tr("Edit File")))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.projects.maps[i].log.layout.closed[2] = false;
                                app.start_editing(
                                    i,
                                    edit_path.clone(),
                                    inspector::EditSlot::History,
                                    place,
                                    w,
                                    cx,
                                );
                            }))
                            .into_any_element(),
                    );
                }
                let icon = match &full_path {
                    Some(p) => self.picture_at(p, 15., cx),
                    None => symbol("doc", 11., t.accent_text),
                };
                let rel_path = {
                    let map = &self.projects.maps[i];
                    map.log
                        .files
                        .as_ref()
                        .and_then(|v| v.as_ref().ok())
                        .and_then(|v| v.get(map.log.file?))
                        .map(|f| f.file.clone())
                };
                let hover = t.hover;
                let reveal = full_path.clone();
                let menu_full = full_path;
                let path_row = row()
                    .id("log-path")
                    .flex_1()
                    .min_w_0()
                    .h(px(22.))
                    .px(px(4.))
                    .mx(px(-4.))
                    .gap(px(6.))
                    .rounded(theme::round(5.))
                    .when_some(reveal, |d, p| {
                        d.cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                cx.stop_propagation();
                                if p.exists() {
                                    app.activate(i, cx);
                                    app.show_file(p.clone(), false, false, cx);
                                }
                            }))
                    })
                    .when_some(menu_full, |d, p| {
                        let rel = rel_path.clone();
                        d.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.inspector_file_menu(i, p.clone(), rel.clone(), w, cx);
                            }),
                        )
                    })
                    .child(icon)
                    .when(dirty, |d| {
                        d.child(div().size(px(6.)).flex_shrink_0().rounded_full().bg(t.accent))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis_middle()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(path.clone()),
                    )
                    .tooltip(tip(format!("{path}\n{}", tr("Show in Its Folder"))));
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(path_row)
                    .when(!editing, |d| {
                        d.when_some(diff_counts, |d, (added, removed)| {
                            counts(d, added, removed)
                        })
                    })
            }
        };
        let (icon, action) = if floating {
            ("arrow.down.right.and.arrow.up.left", "Restore sections")
        } else {
            ("arrow.up.left.and.arrow.down.right", "Enlarge section")
        };
        head.child(title)
            .children(diff_controls)
            .when(section != Section::Commits, |d| {
                d.child(
                    tool_button(
                        "log-enlarge",
                        icon,
                        format!("{} · {label}", tr(action)),
                        false,
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        if floating {
                            app.restore_history(i);
                        } else {
                            app.projects.maps[i].log.layout.floating = Some(section);
                        }
                        cx.notify()
                    })),
                )
            })
            .when(removable, |d| {
                d.child(
                    tool_button(
                        "log-remove",
                        "minus",
                        format!("{} · {label}", tr("Remove")),
                        false,
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        let log = &mut app.projects.maps[i].log;
                        log.layout.hidden[n] = true;
                        if section == Section::Diff {
                            log.clear_editor();
                            log.file = None;
                            log.reading = None;
                        }
                        cx.notify();
                    })),
                )
            })
    }

    fn branch_header(&self, i: usize, width: f32, cx: &mut Cx) -> Div {
        let map = &self.projects.maps[i];
        let log = &map.log;
        let count = log.rows.as_ref().map_or(0, Vec::len);
        let t = look();
        let branch = log
            .branch
            .as_ref()
            .map(|b| b.name.clone())
            .or_else(|| self.mapped(i).map(|(_, tree)| tree.branch.clone()))
            .unwrap_or_default();
        let picker = row()
            .id(("history-branch", i))
            .role(Role::Button)
            .aria_label(format!("{} · {branch}", tr("Browse branches")))
            .flex_1()
            .min_w_0()
            .h(px(26.))
            .gap(px(7.))
            .px(px(8.))
            .bg(t.button)
            .rounded(theme::round(6.))
            .cursor_pointer()
            .hover(|s| s.bg(look().pressed))
            .child(symbol(BRANCH, 12., t.accent_text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(branch.clone()),
            )
            .child(symbol("chevron.down", 9., t.soft))
            .tooltip(tip(format!("{}\n{branch}", tr("Browse branches"))))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.log_branches(i, w, cx)
            }));
        let total = if map.history.as_ref().is_some_and(|h| h.cut) && count > 0 {
            format!("{} …", commits(count))
        } else {
            commits(count)
        };
        let active_hash = map
            .history
            .as_deref()
            .and_then(|h| log.commit(h))
            .map(|c| c.hash.clone());
        let on_map = active_hash.map(|hash| {
            tool_button("history-on-map", "scope", tr("Show on Map"), false).on_click(cx.listener(
                move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.show_on_map(i, hash.clone(), cx);
                },
            ))
        });
        // When browsing a branch other than the checked-out one, offer 1-click Switch, Open Worktree, or Checkout.
        let branch_action = log.branch.as_ref().and_then(|viewed| {
            let root = map.root.clone();
            let (repo, _) = self.projects.index.at(&root)?;
            let hover = t.pressed;
            if viewed.remote {
                let short_b = viewed
                    .name
                    .split_once('/')
                    .map_or(viewed.name.as_str(), |(_, b)| b)
                    .to_owned();
                let remote_ref = viewed.name.clone();
                Some(
                    row()
                        .id(("history-checkout", i))
                        .role(Role::Button)
                        .aria_label(trf("Checkout “%@”", &[&short_b]))
                        .flex_shrink_0()
                        .h(px(22.))
                        .px(px(7.))
                        .gap(px(4.))
                        .rounded(theme::round(5.))
                        .bg(t.button)
                        .border_1()
                        .border_color(t.divider)
                        .hover(move |s| s.bg(hover))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .text_color(t.ink)
                        .child(symbol(BRANCH, 10., t.ink))
                        .child(tr("Checkout"))
                        .tooltip(tip(trf("Checkout “%@”", &[&short_b])))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.checkout_remote_now(root.clone(), remote_ref.clone(), w, cx);
                        })),
                )
            } else if let Some(other) = repo
                .checkout_of(&viewed.name)
                .filter(|other| other.root != root)
            {
                let wt_root = other.root.clone();
                let wt_name = self.projects.index.checkout_name(&wt_root);
                Some(
                    row()
                        .id(("history-open-wt", i))
                        .role(Role::Button)
                        .aria_label(trf("Open Worktree “%@”", &[&wt_name]))
                        .flex_shrink_0()
                        .h(px(22.))
                        .px(px(7.))
                        .gap(px(4.))
                        .rounded(theme::round(5.))
                        .bg(t.button)
                        .border_1()
                        .border_color(t.divider)
                        .hover(move |s| s.bg(hover))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .text_color(t.ink)
                        .child(symbol(WORKTREES, 10., t.ink))
                        .child(tr("Open"))
                        .tooltip(tip(trf("Open Worktree “%@”", &[&wt_name])))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.activate(i, cx);
                            app.open_tree(wt_root.clone(), "here", w, cx);
                        })),
                )
            } else {
                let target_b = viewed.name.clone();
                Some(
                    row()
                        .id(("history-switch", i))
                        .role(Role::Button)
                        .aria_label(trf("Switch to “%@”", &[&target_b]))
                        .flex_shrink_0()
                        .h(px(22.))
                        .px(px(7.))
                        .gap(px(4.))
                        .rounded(theme::round(5.))
                        .bg(t.button)
                        .border_1()
                        .border_color(t.divider)
                        .hover(move |s| s.bg(hover))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .text_color(t.ink)
                        .child(symbol(BRANCH, 10., t.ink))
                        .child(tr("Switch"))
                        .tooltip(tip(trf("Switch to “%@”", &[&target_b])))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.switch_branch_now(root.clone(), target_b.clone(), w, cx);
                        })),
                )
            }
        });
        row()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .child(picker)
            .children(branch_action)
            .children(on_map)
            .child(
                div()
                    .id("history-total")
                    .text_color(t.soft)
                    .text_size(px(11.))
                    .flex_shrink_0()
                    .child(if width < 265. {
                        count.to_string()
                    } else {
                        total.clone()
                    })
                    .tooltip(tip(total)),
            )
    }

    fn history_body(
        &self,
        i: usize,
        section: Section,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> AnyElement {
        let map = &self.projects.maps[i];
        let log = &map.log;
        let Some(history) = map.history.clone() else {
            return message(tr("Reading history…")).into_any_element();
        };
        if section != Section::Commits {
            let files = match &log.files {
                None => return message(tr("Loading…")).into_any_element(),
                Some(Err(error)) => return message(error.clone()).into_any_element(),
                Some(Ok(files)) if files.is_empty() => {
                    return message(tr("No files changed")).into_any_element();
                }
                Some(Ok(files)) => files,
            };
            if section == Section::Files {
                return theme::arrive(
                    self.history_files(i, files.len(), cx),
                    ("history-changes", log.selected),
                    point(0., 4.),
                    look().theme.quick,
                );
            }
            if let Some(ed) = log.editor.clone() {
                let t = look();
                let error = ed.read(cx).error.clone();
                return col()
                    .size_full()
                    .rounded(theme::round(6.))
                    .overflow_hidden()
                    .bg(t.button)
                    .border_1()
                    .border_color(t.accent)
                    .when_some(error, |d, err| {
                        d.child(
                            div()
                                .px(px(8.))
                                .py(px(4.))
                                .border_b_1()
                                .border_color(t.line)
                                .text_size(px(11.))
                                .text_color(t.danger)
                                .child(err),
                        )
                    })
                    .child(div().flex_1().min_h_0().w_full().child(ed))
                    .into_any_element();
            }
            return match &log.patch {
                Some(Ok(Some(diff))) => self
                    .history_diff(i, diff, &log.patch_scroll, place, width, cx)
                    .h_full()
                    .into_any_element(),
                Some(Ok(None)) => {
                    message(tr(if log
                        .file
                        .and_then(|n| files.get(n))
                        .is_some_and(|f| f.counts.is_none())
                    {
                        "Binary file"
                    } else {
                        "No text changes"
                    }))
                    .into_any_element()
                }
                Some(Err(e)) => message(e.clone()).into_any_element(),
                None => message(tr("Loading…")).into_any_element(),
            };
        }
        let selected = log.selected;
        let count = log.rows.as_ref().map_or(0, Vec::len);
        let remote = self.mapped(i).and_then(|(repo, _)| repo.remote.clone());
        let list = uniform_list(
            ("history-list", i),
            count,
            cx.processor(move |app, range: Range<usize>, _, cx| {
                let ids: Vec<(usize, u32)> = {
                    let rows = &app.projects.maps[i].log.rows;
                    range
                        .filter_map(|n| Some((n, *rows.as_ref()?.get(n)?)))
                        .collect()
                };
                app.ensure_avatars(
                    remote.clone(),
                    ids.iter()
                        .filter_map(|&(_, id)| history.commits.get(id as usize)),
                    cx,
                );
                ids.into_iter()
                    .filter_map(|(n, id)| {
                        let commit = history.commits.get(id as usize)?;
                        let refs = history.refs_at(id);
                        Some(app.history_row(i, n, commit, &refs, n == selected, cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&log.scroll)
        .size_full();
        self.scrolled(("history-bar", i), list, &log.scroll, cx)
            .into_any_element()
    }

    fn history_row(
        &self,
        i: usize,
        n: usize,
        c: &graph::Commit,
        refs: &[graph::CommitRef],
        on: bool,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let day = platform::date(c.when.saturating_mul(1000), 4);
        let hash_box = c.hash.clone();
        let hash = c.hash.to_string();
        let short: String = hash.chars().take(7).collect();
        let ink = if on { t.accent_text } else { t.soft };
        let dot = div()
            .size(px(9.))
            .rounded_full()
            .border(px(2.))
            .border_color(if on { t.accent } else { t.faint })
            .when(on, |d| d.bg(t.accent));
        let rail = |show| div().w(px(1.)).flex_1().when(show, |d| d.bg(t.line));
        let last = self.projects.maps[i]
            .log
            .rows
            .as_ref()
            .is_some_and(|v| n + 1 == v.len());
        let stop = col()
            .h_full()
            .items_center()
            .child(rail(n > 0))
            .child(dot)
            .child(rail(!last));
        let copy = row()
            .id("copy-hash")
            .role(Role::Button)
            .aria_label(tr("Click to copy its ID"))
            .px(px(4.))
            .h(px(21.))
            .rounded(theme::round(4.))
            .text_color(ink)
            .text_size(px(10.5))
            .font_family(theme::MONO)
            .hover(|s| s.bg(look().pressed))
            .child(short)
            .tooltip(tip(tr("Click to copy its ID")))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.copy_commit(hash.clone(), cx)
            }));
        // Prefer tags and local branches over remote-tracking refs for inline badges.
        let mut shown_refs: Vec<&graph::CommitRef> = refs
            .iter()
            .filter(|r| r.kind == graph::RefKind::Tag)
            .chain(refs.iter().filter(|r| r.kind == graph::RefKind::Local))
            .take(2)
            .collect();
        if shown_refs.is_empty() {
            shown_refs.extend(
                refs.iter()
                    .filter(|r| r.kind == graph::RefKind::Remote)
                    .take(1),
            );
        }
        let ref_badges: Vec<_> = shown_refs
            .into_iter()
            .map(|r| {
                let is_tag = r.kind == graph::RefKind::Tag;
                let badge_ink = if is_tag { t.accent_text } else { t.soft };
                row()
                    .flex_shrink_0()
                    .h(px(15.))
                    .max_w(px(88.))
                    .px(px(4.))
                    .gap(px(3.))
                    .rounded(theme::round(4.))
                    .bg(if is_tag {
                        part(t.accent, 0.14)
                    } else {
                        t.button
                    })
                    .text_size(px(9.5))
                    .text_color(badge_ink)
                    .child(symbol(if is_tag { "tag" } else { BRANCH }, 8.5, badge_ink))
                    .child(div().truncate().child(r.name.clone()))
            })
            .collect();
        let menu_subject = c.subject.to_string();
        let menu_branch = self.projects.maps[i].log.branch.clone();
        row()
            .id(("history-commit", n))
            .role(Role::Button)
            .aria_label(format!("{} · {} · {day}", c.subject, c.author))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .h(px(42.))
            .w_full()
            .px(px(8.))
            .gap(px(8.))
            .rounded(theme::round(6.))
            .cursor_pointer()
            .when(on, |d| d.bg(part(t.accent, 0.13)))
            .when(!on, |d| d.hover(|s| s.bg(look().hover)))
            .child(stop)
            .child(self.author_avatar(c, 20.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        row()
                            .min_w_0()
                            .gap(px(5.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(c.subject.to_string()),
                            )
                            .children(ref_badges),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.5))
                            .text_color(t.soft)
                            .child(format!("{}  ·  {day}", c.author)),
                    ),
            )
            .child(copy)
            .tooltip(tip(c.subject.to_string()))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                if !on {
                    app.log_select(i, n, cx)
                } else {
                    let layout = &mut app.projects.maps[i].log.layout;
                    layout.hidden[1] = false;
                    layout.closed[1] = false;
                    cx.notify()
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    if !on {
                        app.log_select(i, n, cx);
                    }
                    app.commit_menu(
                        i,
                        hash_box.clone(),
                        menu_subject.clone(),
                        menu_branch.clone(),
                        false,
                        w,
                        cx,
                    );
                }),
            )
    }

    fn history_files(&self, i: usize, count: usize, cx: &mut Cx) -> Div {
        let log = &self.projects.maps[i].log;
        let list = uniform_list(
            ("history-files", i),
            count,
            cx.processor(move |app, range: Range<usize>, _, cx| {
                let root = app.projects.maps[i].root.clone();
                let selected_file = app.projects.maps[i].log.file;
                let items: Vec<_> = {
                    let log = &app.projects.maps[i].log;
                    range
                        .filter_map(|n| {
                            let file = log.files.as_ref()?.as_ref().ok()?.get(n)?;
                            Some((n, file.clone()))
                        })
                        .collect()
                };
                items
                    .into_iter()
                    .map(|(n, file)| {
                        let on = Some(n) == selected_file;
                        let rel = file.file.clone();
                        let full = root.join(&rel);
                        let path = match &file.from {
                            Some(old) => format!("{} → {}", old.display(), rel.display()),
                            None => rel.to_string_lossy().into_owned(),
                        };
                        let (added, removed) = file.counts.unwrap_or_default();
                        let t = look();
                        let icon = app.picture_at(&full, 16., cx);
                        row()
                            .id(("history-file", n))
                            .role(Role::Button)
                            .aria_label(path.clone())
                            .aria_toggled(if on { Toggled::True } else { Toggled::False })
                            .w_full()
                            .h(px(25.))
                            .px(px(7.))
                            .gap(px(6.))
                            .cursor_pointer()
                            .rounded(theme::round(5.))
                            .text_size(px(11.5))
                            .when(on, |d| d.bg(t.pressed))
                            .when(!on, |d| d.hover(|s| s.bg(look().hover)))
                            .child(icon)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis_middle()
                                    .child(path.clone()),
                            )
                            .map(|d| counts(d, added, removed))
                            .tooltip(tip(path))
                            .on_click(cx.listener({
                                let dbl = full.clone();
                                move |app, e: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    if e.click_count() >= 2 && dbl.exists() {
                                        app.activate(i, cx);
                                        app.show_file(dbl.clone(), false, false, cx);
                                    } else if !on {
                                        app.log_file(i, n, cx)
                                    } else {
                                        app.projects.maps[i].log.layout.closed[2] = false;
                                        cx.notify()
                                    }
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.inspector_file_menu(
                                        i,
                                        full.clone(),
                                        Some(rel.clone()),
                                        w,
                                        cx,
                                    )
                                }),
                            )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&log.files_scroll)
        .size_full();
        self.scrolled(("history-files-bar", i), list, &log.files_scroll, cx)
    }

    fn files_header(&self, i: usize) -> Div {
        let map = &self.projects.maps[i];
        let log = &map.log;
        let commit = map.history.as_deref().and_then(|h| log.commit(h));
        let subject = commit
            .map(|c| c.subject.to_string())
            .unwrap_or_else(|| tr("Changed files"));
        let t = look();
        row()
            .gap(px(7.))
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .id("log-subject")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(subject.clone())
                    .tooltip(tip(subject)),
            )
            .when(commit.is_some_and(|c| c.is_merge()), |d| {
                d.child(
                    div()
                        .id("first-parent")
                        .child(symbol(BRANCH, 12., t.soft))
                        .tooltip(tip(tr("Changes since the first parent"))),
                )
            })
            .when_some(
                log.files.as_ref().and_then(|v| v.as_ref().ok()),
                |d, files| {
                    let count = files.len();
                    let title = counted(count, "1 file", "%d files");
                    d.child(
                        row()
                            .id("history-file-count")
                            .role(Role::Label)
                            .aria_label(title.clone())
                            .gap(px(4.))
                            .text_color(t.soft)
                            .text_size(px(11.))
                            .child(symbol(UNCOMMITTED, 11., t.soft))
                            .child(count.to_string())
                            .tooltip(tip(title)),
                    )
                },
            )
    }
}

fn counts<T: ParentElement + IntoElement>(d: T, added: usize, removed: usize) -> T {
    let t = look();
    d.when(added > 0, |d| {
        d.child(div().text_color(t.added).child(format!("+{added}")))
    })
    .when(removed > 0, |d| {
        d.child(div().text_color(t.danger).child(format!("−{removed}")))
    })
}

fn message(text: String) -> Div {
    col()
        .flex_1()
        .min_h_0()
        .p(px(10.))
        .justify_center()
        .items_center()
        .text_size(px(11.5))
        .text_color(look().soft)
        .child(text)
}

#[::core::prelude::v1::test]
fn dividers_only_share_space_between_open_neighbors() {
    let mut layout = Layout {
        hidden: [false; 3],
        ..Default::default()
    };
    layout
        .height
        .set(HEADER * 3. + DIVIDER * 2. + BODY * 3. + 200.);
    layout.resize(1, WEIGHTS, 24.);
    assert_eq!(layout.weights, [52., 12., 36.]);
    layout.resize(1, WEIGHTS, 1_000.);
    assert_eq!(layout.weights, [63., 1., 36.]);
    layout.resize(1, WEIGHTS, 0.);
    assert_eq!(layout.weights, WEIGHTS);
    layout.closed[1] = true;
    layout.resize(2, WEIGHTS, -1_000.);
    assert_eq!(layout.weights, [1., 24., 75.]);
    layout.closed[2] = true;
    assert!(layout.neighbors(1).is_none());
    assert!(layout.neighbors(2).is_none());
    // Floating-point drift below 1.0 or NaN delta must not panic in clamp().
    layout.closed = [false; 3];
    layout.resize(1, [0.99999994, 1., 98.], 10.);
    layout.resize(1, WEIGHTS, f32::NAN);
}
