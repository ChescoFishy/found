//! Uncommitted changes of a checkout inside the project inspector: grouped into
//! Staged and Changes, with 1-click staging, syntax-highlighted diffs, inline
//! file editing, and a commit composer.
use super::*;
use context::Choices;
use git::Change;
use inspector::{Diff, EditSlot, Place, Text};

const HEADER: f32 = 30.;
const ROW_H: f32 = 26.;
const DIVIDER: f32 = 10.;
/// Between the outline of the section and its rows.
const INSET: f32 = 5.;
const DEFAULT_SPLIT: f32 = 0.5;

/// The index and working tree can have different statuses for the same path.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Status {
    #[default]
    All,
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
    Untracked,
    Conflicted,
    TypeChanged,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Modified => "Modified",
            Self::Added => "Added",
            Self::Deleted => "Deleted",
            Self::Renamed => "Renamed",
            Self::Copied => "Copied",
            Self::Untracked => "Untracked",
            Self::Conflicted => "Conflicted",
            Self::TypeChanged => "Type Changed",
        }
    }

    fn matches(self, change: &Change, staged: bool) -> bool {
        if self == Self::All {
            return true;
        }
        if matches!(
            &*change.code,
            "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU"
        ) {
            return self == Self::Conflicted;
        }
        let mark = if staged {
            change.staged_mark()
        } else {
            change.unstaged_mark()
        };
        self == match mark {
            "M" => Self::Modified,
            "A" => Self::Added,
            "D" => Self::Deleted,
            "R" => Self::Renamed,
            "C" => Self::Copied,
            "?" => Self::Untracked,
            "T" => Self::TypeChanged,
            _ => return false,
        }
    }
}

#[derive(Clone)]
enum Row {
    Heading {
        staged: bool,
        count: usize,
        separated: bool,
    },
    File { change: Change, staged: bool },
}

pub(super) enum Preview {
    Diff(Diff),
    Text(Arc<Text>),
    Folder(PathBuf),
    Empty(&'static str),
}

pub(super) struct ChangesView {
    /// `(root, index.version)` for which `preview` was last loaded.
    stamp: (PathBuf, u64),
    /// `(relative_path, is_staged)` currently selected for diff preview.
    selected: Option<(PathBuf, bool)>,
    preview: Option<git::Result<Preview>>,
    file_editable: bool,
    filter: Status,
    files_scroll: UniformListScrollHandle,
    diff_scroll: UniformListScrollHandle,
    reading: Option<archive::Leash>,
    pub(super) split: f32,
    height: Rc<Cell<f32>>,
    pub(super) diff_floating: bool,
    pub(super) selecting: bool,
    pub(super) editor: Option<Entity<inspector::editor::TextEditor>>,
    pub(super) editor_sub: Option<Subscription>,
    pub(super) editor_path: Option<PathBuf>,
    pub(super) saving: bool,
}

impl Default for ChangesView {
    fn default() -> Self {
        Self {
            stamp: (PathBuf::new(), 0),
            selected: None,
            preview: None,
            file_editable: false,
            filter: Status::All,
            files_scroll: Default::default(),
            diff_scroll: Default::default(),
            reading: None,
            split: DEFAULT_SPLIT,
            height: Default::default(),
            diff_floating: false,
            selecting: false,
            editor: None,
            editor_sub: None,
            editor_path: None,
            saving: false,
        }
    }
}

impl ChangesView {
    pub fn clear_editor(&mut self) {
        self.editor = None;
        self.editor_sub = None;
        self.editor_path = None;
        self.saving = false;
    }

    pub fn selected_file_path(&self, root: &Path) -> Option<PathBuf> {
        let (rel, _) = self.selected.as_ref()?;
        Some(root.join(rel))
    }

    pub fn reset(&mut self) {
        self.filter = Status::All;
        self.close_diff();
    }

    fn close_diff(&mut self) {
        self.clear_editor();
        self.selected = None;
        self.preview = None;
        self.file_editable = false;
        self.reading = None;
        self.diff_floating = false;
        self.selecting = false;
        self.files_scroll = Default::default();
        self.diff_scroll = Default::default();
    }

    pub fn resize(&mut self, start: f32, delta: f32) {
        let h = self.height.get() - HEADER - DIVIDER;
        if !delta.is_finite() || h <= 60. {
            return;
        }
        self.split = (start + delta / h).clamp(0.18, 0.82);
    }

    #[cfg(feature = "snapshots")]
    pub fn told(&self, tree: &Tree) -> String {
        let (rows, _, visible) = grouped_rows(&tree.changes, self.filter);
        let count = |side| {
            rows.iter()
                .filter(|r| matches!(r, Row::File { staged, .. } if *staged == side))
                .count()
        };
        let (staged, unstaged) = (count(true), count(false));
        let picked = match &self.selected {
            Some((rel, is_staged)) => {
                let side = if *is_staged { "staged" } else { "unstaged" };
                let editing = self
                    .editor_path
                    .as_ref()
                    .filter(|_| self.editor.is_some())
                    .map(|p| format!(" editing {}", name(p)))
                    .unwrap_or_default();
                format!(" file {} ({side}){editing}", rel.display())
            }
            None => String::new(),
        };
        format!(
            "changes {visible} staged {staged} unstaged {unstaged}{picked} filter {}",
            self.filter.label()
        )
    }
}

fn grouped_rows(changes: &[Change], filter: Status) -> (Vec<Row>, usize, usize) {
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    let mut total_staged = 0;
    let mut visible = 0;
    for change in changes {
        let index = change.is_staged() && filter.matches(change, true);
        let working = change.is_unstaged() && filter.matches(change, false);
        total_staged += usize::from(change.is_staged());
        visible += usize::from(index || working);
        if index {
            staged.push(change.clone());
        }
        if working {
            unstaged.push(change.clone());
        }
    }
    let staged_count = staged.len();
    let unstaged_count = unstaged.len();
    let mut rows = Vec::with_capacity(staged_count + unstaged_count + 2);
    if staged_count > 0 {
        rows.push(Row::Heading {
            staged: true,
            count: staged_count,
            separated: false,
        });
        rows.extend(staged.into_iter().map(|change| Row::File {
            change,
            staged: true,
        }));
    }
    if unstaged_count > 0 {
        rows.push(Row::Heading {
            staged: false,
            count: unstaged_count,
            separated: staged_count > 0,
        });
        rows.extend(unstaged.into_iter().map(|change| Row::File {
            change,
            staged: false,
        }));
    }
    (rows, total_staged, visible)
}

fn group_paths(rows: &[Row], side: bool) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for row in rows {
        if let Row::File { change, staged } = row
            && *staged == side
        {
            paths.push(change.file.clone());
            if change.staged_mark() == "R" && side {
                paths.extend(change.from.clone());
            }
        }
    }
    paths
}

fn mark_color(mark: &str, t: &theme::Look) -> Rgba {
    match mark {
        "A" | "?" => t.added,
        "D" | "U" => t.danger,
        _ => t.accent_text,
    }
}

impl Browser {
    pub(super) fn changes_select(
        &mut self,
        i: usize,
        change: Change,
        staged: bool,
        cx: &mut Cx,
    ) {
        let root = self.projects.maps[i].root.clone();
        let version = self.projects.index.version;
        let view = &mut self.projects.maps[i].working;
        view.clear_editor();
        view.selected = Some((change.file.clone(), staged));
        view.stamp = (root.clone(), version);
        view.preview = None;
        view.file_editable = false;
        view.diff_scroll = Default::default();
        self.changes_load_diff(i, root, change, staged, cx);
        cx.notify();
    }

    fn changes_load_diff(
        &mut self,
        i: usize,
        root: PathBuf,
        change: Change,
        staged: bool,
        cx: &mut Cx,
    ) {
        let leash = archive::Leash::default();
        let stop = leash.stop();
        self.projects.maps[i].working.reading = Some(leash);
        let task = cx.background_executor().spawn(async move {
            let full = root.join(&change.file);
            let editable = !change.is_gone() && full.is_file() && !inspector::is_away(&full);
            let result = if change.is_untracked() {
                if full.is_dir() {
                    Ok(Preview::Folder(full.clone()))
                } else if !full.is_file() {
                    Ok(Preview::Empty("Folder"))
                } else if inspector::is_away(&full) {
                    Ok(Preview::Empty("In iCloud"))
                } else if let Some(text) = inspector::read_text_preview(&full) {
                    Ok(Preview::Text(Arc::new(text)))
                } else {
                    Ok(Preview::Empty("Binary file"))
                }
            } else {
                git::diff_part_with_stop(&root, &change, staged, &stop).map(|raw| {
                    if let Some(diff) = inspector::parse_commit(&raw, &name(&change.file)) {
                        Preview::Diff(diff)
                    } else if raw.contains("Binary files") {
                        Preview::Empty("Binary file")
                    } else {
                        Preview::Empty("No text changes")
                    }
                })
            };
            (stop, editable, result)
        });
        cx.spawn(async move |this, cx| {
            let (stop, editable, result) = task.await;
            this.update(cx, |app, cx| {
                if !stop.is_asked() {
                    let view = &mut app.projects.maps[i].working;
                    view.reading = None;
                    view.file_editable = editable;
                    view.preview = Some(result);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn drag_changes(&mut self, i: usize, start: f32, delta: Pixels) {
        self.projects.maps[i].working.resize(start, delta.into());
    }

    pub(crate) fn has_changes_overlay(&self, i: usize) -> bool {
        self.projects.maps[i].working.diff_floating
            && self.projects.index.prefs.project_tab() == ProjectTab::Changes
            && self.mapped(i).is_some()
    }

    pub(crate) fn restore_changes(&mut self, i: usize) -> bool {
        let view = &mut self.projects.maps[i].working;
        if view.diff_floating {
            view.diff_floating = false;
            true
        } else {
            false
        }
    }

    pub(crate) fn exit_changes_select(&mut self, i: usize) -> bool {
        if self.projects.index.prefs.project_tab() == ProjectTab::Changes
            && self.mapped(i).is_some()
            && self.projects.maps[i].working.selecting
        {
            self.projects.maps[i].working.selecting = false;
            true
        } else {
            false
        }
    }

    pub(crate) fn changes_overlay(
        &mut self,
        i: usize,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> Option<Stateful<Div>> {
        if !self.has_changes_overlay(i) {
            return None;
        }
        let (_, tree) = self.mapped(i)?;
        let (rel, staged) = self.projects.maps[i].working.selected.clone()?;
        let change = tree
            .changes
            .iter()
            .find(|c| c.file == rel && if staged { c.is_staged() } else { c.is_unstaged() })?
            .clone();
        let root = tree.root.clone();
        let t = look();
        const INSET: f32 = 8.;
        const PAD: f32 = 10.;
        let inner = width - 2. * (INSET + PAD + 1.);
        let head = self.changes_diff_header(i, &root, &change, staged, place, true, cx);
        let body = self.changes_diff_body(i, place, inner, cx);
        let card = col()
            .id(("changes-window", i))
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
            .child(head)
            .child(col().flex_1().min_h_0().overflow_hidden().child(body));
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .p(px(INSET))
                .bg(part(rgb(0), 0.22))
                .id(("changes-backdrop", i))
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.restore_changes(i);
                    cx.notify();
                }))
                .child(theme::arrive(
                    card,
                    ("changes-window-in", i),
                    point(0., 8.),
                    t.theme.quick,
                )),
        )
    }

    pub(crate) fn commit_from_inspector(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        let Some((_, tree)) = self.mapped(i) else {
            return;
        };
        if !tree.has_staged {
            self.announce(tr("Stage files to commit"), "exclamationmark.triangle", cx);
            return;
        }
        let root = tree.root.clone();
        let message = self
            .projects
            .commit_input
            .as_ref()
            .map(|input| input.read(cx).content.trim().to_owned())
            .unwrap_or_default();
        if message.is_empty() {
            return;
        }
        self.commit_now(root, message, w, cx);
    }

    fn changes_file_menu(
        &mut self,
        i: usize,
        root: PathBuf,
        change: Change,
        staged: bool,
        w: &Window,
        cx: &mut Cx,
    ) {
        let full = root.join(&change.file);
        let rel = change.file.clone();
        let files: Vec<PathBuf> = std::iter::once(change.file.clone())
            .chain(change.from.clone())
            .collect();
        let mut m = Choices::default();
        if staged {
            let r = root.clone();
            let f = files.clone();
            m.add(tr("Unstage"), move |app, w, cx| {
                app.stage_files_now(r, f, false, w, cx)
            });
        } else {
            let r = root.clone();
            let f = files.clone();
            m.add(tr("Stage"), move |app, w, cx| {
                app.stage_files_now(r, f, true, w, cx)
            });
            if !change.is_untracked() {
                let r = root.clone();
                let c = change.clone();
                m.add(tr("Discard Changes…"), move |app, w, cx| {
                    app.discard_change_prompt(r, c, w, cx)
                });
            }
        }
        m.rule();
        if !change.is_gone() && full.exists() {
            let show = full.clone();
            m.add(tr("Show in Its Folder"), move |app, _, cx| {
                app.activate(i, cx);
                app.show_file(show, false, false, cx);
            });
            let edit = full.clone();
            m.add(tr("Open in Editor"), move |app, _, _| {
                platform::open_with(app.projects.index.prefs.editor.clone().into(), vec![edit])
            });
            let open = full.clone();
            m.add(tr("Open"), move |_, _, cx| {
                cx.background_executor()
                    .spawn(async move {
                        settings::record_access(std::slice::from_ref(&open));
                        platform::open(vec![open]);
                    })
                    .detach();
            });
            let finder = full.clone();
            m.add(tr("Show in Finder"), move |_, _, _| {
                platform::reveal_in_finder(finder)
            });
            m.rule();
        }
        let rel_text = rel.to_string_lossy().into_owned();
        m.add(tr("Copy Relative Path"), move |app, _, cx| {
            app.copy_told(vec![rel_text], cx)
        });
        let full_text = full.display().to_string();
        m.add(tr("Copy Path"), move |app, _, cx| {
            app.copy_text(full_text, cx)
        });
        m.open(w, cx);
    }

    fn changes_filter_menu(&self, i: usize, w: &Window, cx: &mut Cx) {
        let map = &self.projects.maps[i];
        let mut menu = Choices::default();
        for status in [
            Status::All,
            Status::Modified,
            Status::Added,
            Status::Deleted,
            Status::Renamed,
            Status::Copied,
            Status::Untracked,
            Status::Conflicted,
            Status::TypeChanged,
        ] {
            let current = map.working.filter == status;
            let root = map.root.clone();
            menu.line(
                tr(status.label()),
                true,
                Some(current),
                None,
                move |app, _, _| {
                    let map = &mut app.projects.maps[i];
                    if map.root == root {
                        map.working.filter = if current { Status::All } else { status };
                        map.working.files_scroll = Default::default();
                    }
                },
            );
            if status == Status::All {
                menu.rule();
            }
        }
        menu.open(w, cx);
    }

    pub(super) fn changes_view(
        &mut self,
        i: usize,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> Div {
        let Some((_, tree)) = self.mapped(i) else {
            return col().size_full();
        };
        let root = tree.root.clone();
        let version = self.projects.index.version;
        let changes = tree.changes.clone();
        let (added, removed, ahead, behind, has_staged) = (
            tree.added,
            tree.removed,
            tree.ahead,
            tree.behind,
            tree.has_staged,
        );
        let t = look();

        // Keep selected file valid and refresh its diff whenever git status changes.
        let view = &self.projects.maps[i].working;
        let filter = view.filter;
        let filtered = filter != Status::All;
        let current_selected = view.selected.clone();
        let active_change = current_selected.as_ref().and_then(|(rel, staged)| {
            changes
                .iter()
                .find(|c| c.file == *rel && if *staged { c.is_staged() } else { c.is_unstaged() })
                // Keep an open editor alive even if its row is filtered out.
                .filter(|c| view.editor.is_some() || filter.matches(c, *staged))
                .map(|c| (c.clone(), *staged))
        });
        if current_selected.is_some() && active_change.is_none() {
            let view = &mut self.projects.maps[i].working;
            view.selected = None;
            view.preview = None;
            view.reading = None;
            view.diff_floating = false;
            view.clear_editor();
        } else if let Some((change, staged)) = active_change.as_ref()
            && self.projects.maps[i].working.stamp != (root.clone(), version)
        {
            self.projects.maps[i].working.stamp = (root.clone(), version);
            if self.projects.maps[i].working.editor.is_none() {
                self.changes_load_diff(i, root.clone(), change.clone(), *staged, cx);
            }
        }

        if changes.is_empty() {
            self.projects.maps[i].working.filter = Status::All;
            self.projects.maps[i].working.selecting = false;
            let push_root = root.clone();
            let pull_root = root.clone();
            let hover = t.hover;
            let pill = |id: &'static str, icon: &str, text: String, ink: Rgba| {
                row()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(text.clone())
                    .h(px(24.))
                    .px(px(10.))
                    .gap(px(5.))
                    .rounded(theme::pill())
                    .bg(t.button)
                    .hover(move |s| s.bg(hover))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(ink)
                    .child(symbol(icon, 11., ink))
                    .child(text)
            };
            return col()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .p(px(16.))
                .text_center()
                .text_size(px(12.))
                .child(symbol("checkmark.circle", 26., t.added))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.ink)
                        .child(tr("Working tree clean")),
                )
                .when(ahead > 0 || behind > 0, |d| {
                    d.child(
                        row()
                            .gap(px(6.))
                            .flex_wrap()
                            .justify_center()
                            .when(ahead > 0, |d| {
                                d.child(
                                    pill(
                                        "changes-clean-push",
                                        "arrow.up.to.line",
                                        format!("{} (↑{ahead})", tr("Push")),
                                        t.ink,
                                    )
                                    .on_click(cx.listener(move |app, _, w, cx| {
                                        app.target_tree(&push_root);
                                        app.tree_action("Push", w, cx);
                                    })),
                                )
                            })
                            .when(behind > 0, |d| {
                                d.child(
                                    pill(
                                        "changes-clean-pull",
                                        "arrow.down.to.line",
                                        format!("{} (↓{behind})", tr("Pull")),
                                        t.ink,
                                    )
                                    .on_click(cx.listener(move |app, _, w, cx| {
                                        app.target_tree(&pull_root);
                                        app.tree_action("Pull", w, cx);
                                    })),
                                )
                            }),
                    )
                })
                .child(
                    row()
                        .gap(px(6.))
                        .child(
                            pill("changes-to-history", "clock", tr("History"), t.soft).on_click(
                                cx.listener(|app, _, _, cx| {
                                    app.configure(cx, |p| p.set_project_tab(ProjectTab::History));
                                }),
                            ),
                        )
                        .child(
                            pill("changes-to-map", BRANCH, tr("Map"), t.soft).on_click(
                                cx.listener(|app, _, _, cx| {
                                    app.configure(cx, |p| p.set_project_tab(ProjectTab::Map));
                                }),
                            ),
                        ),
                );
        }

        let (rows, staged_count, visible) = grouped_rows(&changes, filter);
        let rows_arc = Arc::new(rows);
        let row_count = rows_arc.len();
        let selected_key = self.projects.maps[i].working.selected.clone();
        let files_scroll = self.projects.maps[i].working.files_scroll.clone();
        let list_root = root.clone();

        // Top summary strip with quick actions.
        let summary_label = if filtered {
            let count = trf("%1$@ of %2$@", &[&visible, &changes.len()]);
            format!("{} · {count}", tr(filter.label()))
        } else {
            counted(
                changes.len(),
                "1 uncommitted change",
                "%d uncommitted changes",
            )
        };
        let filter_btn = tool_button(
            "changes-filter",
            "line.3.horizontal.decrease.circle",
            tr("Filter Changes by Status"),
            filtered,
        )
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            app.changes_filter_menu(i, w, cx);
        }));
        let selecting = self.projects.maps[i].working.selecting;
        let select_label = tr(if selecting { "Done" } else { "Select" });
        let select_fill = if selecting { t.pressed } else { t.button };
        let select_hover = if selecting { t.button } else { t.pressed };
        let select_border = if selecting { t.line } else { t.divider };
        let select_btn = row()
            .id(("changes-select-mode", i))
            .role(Role::Button)
            .aria_label(select_label.clone())
            .aria_toggled(if selecting {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex_shrink_0()
            .h(px(20.))
            .px(px(7.))
            .rounded(theme::round(5.))
            .bg(select_fill)
            .border_1()
            .border_color(select_border)
            .cursor_pointer()
            .text_size(px(10.5))
            .font_weight(if selecting {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(t.ink)
            .hover(move |s| s.bg(select_hover))
            .child(select_label)
            .tooltip(tip(tr(if selecting {
                "Done"
            } else {
                "Select files to stage or unstage"
            })))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                let view = &mut app.projects.maps[i].working;
                view.selecting = !view.selecting;
                cx.notify();
            }));
        let top = row()
            .h(px(HEADER))
            .flex_shrink_0()
            .pl(px(INSET + 6.))
            .pr(px(INSET))
            .gap(px(6.))
            .text_size(px(11.5))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(summary_label),
            )
            .when(!filtered && added > 0, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_color(t.added)
                        .font_features(files::even_digits())
                        .child(format!("+{added}")),
                )
            })
            .when(!filtered && removed > 0, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_color(t.danger)
                        .font_features(files::even_digits())
                        .child(format!("−{removed}")),
                )
            })
            .child(filter_btn)
            .child(select_btn);

        let list = uniform_list(
            ("changes-list", i),
            row_count,
            cx.processor(move |app, range: Range<usize>, _, cx| {
                let t = look();
                let hover = t.hover;
                let pressed = t.pressed;
                range
                    .filter_map(|idx| {
                        let item = rows_arc.get(idx)?;
                        match item {
                            Row::Heading {
                                staged,
                                count,
                                separated,
                            } => {
                                let staged = *staged;
                                let count = *count;
                                let separated = *separated;
                                let title = format!(
                                    "{} ({count})",
                                    tr(if staged { "Staged" } else { "Changes" })
                                );
                                let action_label = tr(match (filtered, staged) {
                                    (false, true) => "Unstage All",
                                    (false, false) => "Stage All",
                                    (true, true) => "Unstage Visible",
                                    (true, false) => "Stage Visible",
                                });
                                let group = rows_arc.clone();
                                let action_root = list_root.clone();
                                let ink = t.ink;
                                Some(
                                    row()
                                        .id(("changes-group", idx))
                                        .relative()
                                        .w_full()
                                        .h(px(ROW_H))
                                        .pl(px(INSET + 6.))
                                        .pr(px(INSET))
                                        .when(separated, |d| d.pt(px(5.)))
                                        .gap(px(6.))
                                        .text_size(px(10.5))
                                        .text_color(t.soft)
                                        .when(separated, |d| {
                                            d.child(
                                                div()
                                                    .absolute()
                                                    .top(px(3.))
                                                    .left_0()
                                                    .right_0()
                                                    .h(px(1.))
                                                    .bg(t.line),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(title),
                                        )
                                        .child(
                                            row()
                                                .id(("changes-group-act", idx))
                                                .role(Role::Button)
                                                .aria_label(action_label.clone())
                                                .h(px(18.))
                                                .px(px(6.))
                                                .rounded(theme::round(4.))
                                                .cursor_pointer()
                                                .text_color(t.soft)
                                                .hover(move |s| s.bg(hover).text_color(ink))
                                                .child(action_label)
                                                .on_click(cx.listener(move |app, _, w, cx| {
                                                    cx.stop_propagation();
                                                    if filtered {
                                                        let files = group_paths(&group, staged);
                                                        app.stage_files_now(
                                                            action_root.clone(),
                                                            files,
                                                            !staged,
                                                            w,
                                                            cx,
                                                        );
                                                    } else {
                                                        app.stage_all_now(
                                                            action_root.clone(),
                                                            !staged,
                                                            w,
                                                            cx,
                                                        );
                                                    }
                                                })),
                                        )
                                        .into_any_element(),
                                )
                            }
                            Row::File { change, staged } => {
                                let staged = *staged;
                                let on = selected_key.as_ref()
                                    == Some(&(change.file.clone(), staged));
                                let full = list_root.join(&change.file);
                                let path_text = match &change.from {
                                    Some(old) => {
                                        format!("{} → {}", old.display(), change.file.display())
                                    }
                                    None => change.file.to_string_lossy().into_owned(),
                                };
                                let mark = if staged {
                                    change.staged_mark()
                                } else {
                                    change.unstaged_mark()
                                };
                                let mark_ink = mark_color(mark, &t);
                                let icon = app.picture_at(&full, 15., cx);
                                let toggle_btn = selecting.then(|| {
                                    let files: Vec<PathBuf> = std::iter::once(change.file.clone())
                                        .chain(change.from.clone())
                                        .collect();
                                    let stage_root = list_root.clone();
                                    row()
                                        .id(("changes-stage", idx))
                                        .role(Role::Button)
                                        .aria_label(tr(if staged { "Unstage" } else { "Stage" }))
                                        .size(px(18.))
                                        .flex_shrink_0()
                                        .justify_center()
                                        .rounded(theme::round(4.))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(pressed))
                                        .child(symbol(
                                            if staged {
                                                "checkmark.circle.fill"
                                            } else {
                                                "circle"
                                            },
                                            12.5,
                                            if staged { t.added } else { t.soft },
                                        ))
                                        .tooltip(tip(tr(if staged { "Unstage" } else { "Stage" })))
                                        .on_click(cx.listener(move |app, _, w, cx| {
                                            cx.stop_propagation();
                                            app.stage_files_now(
                                                stage_root.clone(),
                                                files.clone(),
                                                !staged,
                                                w,
                                                cx,
                                            );
                                        }))
                                });
                                let click_change = change.clone();
                                let menu_change = change.clone();
                                let menu_root = list_root.clone();
                                let dbl_path = full.clone();
                                let gone = change.is_gone();
                                let file = row()
                                    .id(("changes-file", idx))
                                    .role(Role::Button)
                                    .aria_label(format!("{mark} {path_text}"))
                                    .aria_toggled(if on {
                                        Toggled::True
                                    } else {
                                        Toggled::False
                                    })
                                    .size_full()
                                    .px(px(if selecting { 5. } else { 6. }))
                                    .gap(px(if selecting { 5. } else { 6. }))
                                    .rounded(theme::round(5.))
                                    .when(on, |d| d.bg(part(t.accent, 0.16)))
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .when(!on, |d| d.hover(move |s| s.bg(hover)))
                                    .children(toggle_btn)
                                    .child(icon)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .text_ellipsis_middle()
                                            .when(gone, |d| d.text_color(t.soft))
                                            .child(path_text.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .w(px(14.))
                                            .text_right()
                                            .font_family(theme::MONO)
                                            .text_size(px(10.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(mark_ink)
                                            .child(mark),
                                    )
                                    .tooltip(tip(path_text))
                                    .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        if e.click_count() >= 2 && !gone && dbl_path.exists() {
                                            app.activate(i, cx);
                                            if dbl_path.is_dir() {
                                                app.go(dbl_path.clone(), cx);
                                            } else {
                                                app.show_file(dbl_path.clone(), false, false, cx);
                                            }
                                        } else if !on {
                                            app.changes_select(
                                                i,
                                                click_change.clone(),
                                                staged,
                                                cx,
                                            );
                                        }
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |app, _, w, cx| {
                                            cx.stop_propagation();
                                            app.changes_file_menu(
                                                i,
                                                menu_root.clone(),
                                                menu_change.clone(),
                                                staged,
                                                w,
                                                cx,
                                            );
                                        }),
                                    );
                                Some(
                                    div()
                                        .w_full()
                                        .h(px(ROW_H))
                                        .px(px(INSET))
                                        .child(file)
                                        .into_any_element(),
                                )
                            }
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&files_scroll)
        .size_full();
        let files_list = self.scrolled(("changes-files-bar", i), list, &files_scroll, cx);
        // One outline around the whole section, as high as its files need.
        let section = col()
            .flex_1()
            .min_h_0()
            .max_h(px(HEADER + row_count.max(1) as f32 * ROW_H + INSET + 2.))
            .overflow_hidden()
            .pb(px(INSET))
            .rounded(theme::round(8.))
            .border_1()
            .border_color(t.line)
            .child(top)
            .when_else(
                row_count == 0,
                |d| d.child(changes_message(tr("No matching changes"))),
                |d| d.child(div().flex_1().min_h_0().child(files_list)),
            );

        // Middle area: files list, plus resizable diff section when a file is selected.
        let height_cell = self.projects.maps[i].working.height.clone();
        let split = self.projects.maps[i].working.split;
        let floating = self.projects.maps[i].working.diff_floating;
        let middle = if let Some((change, staged)) = active_change {
            let held = matches!(self.grab, Some(Grab::Changes(p, ..)) if p == i);
            let divider = row()
                .id(("changes-split", i))
                .group("changes-split")
                .h(px(DIVIDER))
                .flex_shrink_0()
                .justify_center()
                .cursor_ns_resize()
                .child(
                    div()
                        .absolute()
                        .w(px(32.))
                        .h(px(3.))
                        .rounded_full()
                        .bg(if held { t.accent } else { t.faint })
                        .group_hover("changes-split", move |s| s.bg(t.accent)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if e.click_count == 2 {
                            app.projects.maps[i].working.split = DEFAULT_SPLIT;
                        } else {
                            let start = app.projects.maps[i].working.split;
                            app.grab = Some(Grab::Changes(i, e.position.y, start));
                        }
                        cx.notify();
                    }),
                );
            let diff_head =
                self.changes_diff_header(i, &root, &change, staged, place, false, cx);
            let diff_body = (!floating).then(|| self.changes_diff_body(i, place, width, cx));
            col()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(
                    canvas(
                        move |b, _, _| height_cell.set(b.size.height.into()),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .child(
                    col()
                        .min_h(px(HEADER + 50.))
                        .flex_basis(px(0.))
                        .flex_grow(split)
                        .overflow_hidden()
                        .child(section),
                )
                .child(divider)
                .child(diff_head)
                .child(
                    col()
                        .min_h(px(50.))
                        .flex_basis(px(0.))
                        .flex_grow(1. - split)
                        .overflow_hidden()
                        .children(diff_body),
                )
        } else {
            col()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(section)
        };

        // Bottom inline commit composer.
        let composer = self.commit_composer(i, &root, has_staged, staged_count, cx);

        col()
            .size_full()
            .overflow_hidden()
            .text_size(px(12.))
            .child(middle)
            .children(composer)
    }

    #[allow(clippy::too_many_arguments)]
    fn changes_diff_header(
        &mut self,
        i: usize,
        root: &Path,
        change: &Change,
        staged: bool,
        place: Place,
        floating: bool,
        cx: &mut Cx,
    ) -> Div {
        let t = look();
        let full = root.join(&change.file);
        let rel = change.file.clone();
        let path_text = rel.to_string_lossy().into_owned();
        let (editor, saving, file_editable, diff_counts) = {
            let w = &self.projects.maps[i].working;
            let counts = match &w.preview {
                Some(Ok(Preview::Diff(d))) => Some((d.added, d.removed)),
                _ => None,
            };
            (w.editor.clone(), w.saving, w.file_editable, counts)
        };
        let (editing, dirty) = match &editor {
            Some(ed) => (true, ed.read(cx).is_dirty()),
            None => (false, false),
        };
        let mut controls: Vec<AnyElement> = vec![];
        if editing {
            controls.push(
                row()
                    .id("changes-edit-cancel")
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
                        app.stop_editing(i, EditSlot::Changes, w, cx);
                    }))
                    .into_any_element(),
            );
            controls.push(
                row()
                    .id("changes-edit-save")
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
                            app.save_editing(i, EditSlot::Changes, true, w, cx);
                        }))
                    })
                    .tooltip(tip(format!("{} (⌘S)", tr("Save"))))
                    .child(tr("Save"))
                    .into_any_element(),
            );
        } else {
            let files: Vec<PathBuf> = std::iter::once(change.file.clone())
                .chain(change.from.clone())
                .collect();
            let stage_root = root.to_owned();
            controls.push(
                tool_button(
                    "changes-diff-stage",
                    if staged { "minus.circle" } else { "plus.circle" },
                    tr(if staged { "Unstage" } else { "Stage" }),
                    false,
                )
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.stage_files_now(stage_root.clone(), files.clone(), !staged, w, cx);
                }))
                .into_any_element(),
            );
            if file_editable {
                let edit_path = full.clone();
                controls.push(
                    row()
                        .id("changes-edit")
                        .role(Role::Button)
                        .aria_label(tr("Edit File"))
                        .size(px(20.))
                        .justify_center()
                        .rounded(theme::round(5.))
                        .hover(|s| s.bg(look().hover))
                        .cursor_pointer()
                        .child(symbol("pencil", 11., t.ink))
                        .tooltip(tip(tr("Edit File")))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.start_editing(
                                i,
                                edit_path.clone(),
                                EditSlot::Changes,
                                place,
                                w,
                                cx,
                            );
                        }))
                        .into_any_element(),
                );
            }
        }
        let (enlarge_icon, enlarge_tip) = if floating {
            ("arrow.down.right.and.arrow.up.left", "Restore sections")
        } else {
            ("arrow.up.left.and.arrow.down.right", "Enlarge section")
        };
        controls.push(
            tool_button("changes-enlarge", enlarge_icon, tr(enlarge_tip), false)
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    let w = &mut app.projects.maps[i].working;
                    w.diff_floating = !floating;
                    cx.notify();
                }))
                .into_any_element(),
        );
        if !floating {
            controls.push(
                tool_button("changes-diff-close", "minus", tr("Close"), false)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.projects.maps[i].working.close_diff();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let icon = self.picture_at(&full, 15., cx);
        let reveal_path = full.clone();
        let menu_path = full;
        let menu_rel = rel;
        let gone = change.is_gone();
        let hover = t.hover;
        row()
            .h(px(HEADER))
            .flex_shrink_0()
            .gap(px(5.))
            .child(
                row()
                    .id("changes-diff-path")
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .px(px(4.))
                    .mx(px(-4.))
                    .h(px(22.))
                    .rounded(theme::round(5.))
                    .when(!gone, |d| {
                        d.cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                cx.stop_propagation();
                                if reveal_path.exists() {
                                    app.activate(i, cx);
                                    app.show_file(reveal_path.clone(), false, false, cx);
                                }
                            }))
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.inspector_file_menu(
                                i,
                                menu_path.clone(),
                                Some(menu_rel.clone()),
                                w,
                                cx,
                            );
                        }),
                    )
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
                            .child(path_text.clone()),
                    )
                    .tooltip(tip(if gone {
                        path_text
                    } else {
                        format!("{path_text}\n{}", tr("Show in Its Folder"))
                    })),
            )
            .when(!editing, |d| {
                d.when_some(diff_counts, |d, (added, removed)| {
                    d.when(added > 0, |d| {
                        d.child(div().text_color(t.added).child(format!("+{added}")))
                    })
                    .when(removed > 0, |d| {
                        d.child(div().text_color(t.danger).child(format!("−{removed}")))
                    })
                })
            })
            .children(controls)
    }

    fn changes_diff_body(
        &self,
        i: usize,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> AnyElement {
        let view = &self.projects.maps[i].working;
        if let Some(ed) = view.editor.clone() {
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
        match &view.preview {
            Some(Ok(Preview::Diff(diff))) => self
                .history_diff(i, diff, &view.diff_scroll, place, width, cx)
                .h_full()
                .into_any_element(),
            Some(Ok(Preview::Text(text))) => self
                .changes_text(i, text, &view.diff_scroll, place, width, cx)
                .h_full()
                .into_any_element(),
            Some(Ok(Preview::Folder(dir))) => {
                let t = look();
                let hover = t.pressed;
                let dir = dir.clone();
                col()
                    .flex_1()
                    .min_h_0()
                    .p(px(12.))
                    .gap(px(8.))
                    .justify_center()
                    .items_center()
                    .text_size(px(11.5))
                    .text_color(t.soft)
                    .child(symbol("folder", 22., t.accent_text))
                    .child(tr("Untracked"))
                    .child(
                        row()
                            .id(("changes-open-dir", i))
                            .role(Role::Button)
                            .aria_label(tr("Open"))
                            .h(px(24.))
                            .px(px(10.))
                            .gap(px(5.))
                            .rounded(theme::pill())
                            .bg(t.button)
                            .hover(move |s| s.bg(hover))
                            .cursor_pointer()
                            .text_color(t.ink)
                            .child(symbol("folder", 11., t.ink))
                            .child(tr("Open"))
                            .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                app.activate(i, cx);
                                if e.modifiers().platform {
                                    app.new_tab(dir.clone(), cx);
                                } else {
                                    app.go(dir.clone(), cx);
                                }
                            })),
                    )
                    .into_any_element()
            }
            Some(Ok(Preview::Empty(why))) => changes_message(tr(why)).into_any_element(),
            Some(Err(err)) => changes_message(err.clone()).into_any_element(),
            None => changes_message(tr("Loading…")).into_any_element(),
        }
    }

    fn commit_composer(
        &self,
        i: usize,
        root: &Path,
        has_staged: bool,
        staged_count: usize,
        cx: &mut Cx,
    ) -> Option<Div> {
        let input = self.projects.commit_input.as_ref()?;
        let t = look();
        let busy = is_busy(cx);
        let text = input.read(cx).content.trim().to_owned();
        let can_commit = has_staged && !text.is_empty() && !busy;
        let commit_root = root.to_owned();
        let commit_label = if staged_count > 0 {
            format!("{} ({staged_count})", tr("Commit"))
        } else {
            tr("Commit")
        };
        let commit_btn = row()
            .id(("changes-commit", i))
            .role(Role::Button)
            .aria_label(commit_label.clone())
            .flex_shrink_0()
            .h(px(26.))
            .px(px(10.))
            .rounded(theme::round(6.))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .bg(if can_commit { t.accent_fill } else { t.button })
            .text_color(if can_commit { t.on_accent } else { t.soft })
            .when(can_commit, |d| {
                let msg = text.clone();
                d.cursor_pointer()
                    .hover(|s| s.bg(look().accent_hover))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.commit_now(commit_root.clone(), msg.clone(), w, cx);
                    }))
            })
            .tooltip(tip(if !has_staged {
                tr("Stage files to commit")
            } else if text.is_empty() {
                tr("Enter a commit message")
            } else {
                format!("{} (↩)", tr("Commit Staged"))
            }))
            .child(commit_label);

        Some(
            col()
                .flex_shrink_0()
                .pt(px(7.))
                .mt(px(4.))
                .border_t_1()
                .border_color(t.line)
                .child(
                    row()
                        .gap(px(6.))
                        .child(
                            row()
                                .flex_1()
                                .min_w_0()
                                .h(px(26.))
                                .px(px(7.))
                                .rounded(theme::round(6.))
                                .bg(t.field)
                                .border_1()
                                .border_color(t.line)
                                .text_color(t.ink)
                                .child(input.clone()),
                        )
                        .child(commit_btn),
                ),
        )
    }
}

fn changes_message(text: String) -> Div {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn change(code: &'static str, path: &str) -> Change {
        Change {
            code: code.into(),
            file: path.into(),
            from: None,
        }
    }

    #[::core::prelude::v1::test]
    fn status_is_filtered_per_side_and_the_commit_total_is_preserved() {
        let changes = [
            change("AM", "added"),
            change("MM", "modified"),
            change("D.", "deleted"),
            change("??", "new"),
        ];
        let (rows, staged, visible) = grouped_rows(&changes, Status::Modified);
        assert_eq!((staged, visible), (3, 2));
        assert_eq!(group_paths(&rows, true), [PathBuf::from("modified")]);
        assert_eq!(
            group_paths(&rows, false),
            [PathBuf::from("added"), PathBuf::from("modified")]
        );
        for (status, side, path) in [
            (Status::Added, true, "added"),
            (Status::Deleted, true, "deleted"),
            (Status::Untracked, false, "new"),
        ] {
            let (rows, staged, visible) = grouped_rows(&changes, status);
            assert_eq!((staged, visible), (3, 1));
            assert_eq!(group_paths(&rows, side), [PathBuf::from(path)]);
            assert!(group_paths(&rows, !side).is_empty());
        }
        assert!(grouped_rows(&changes, Status::Renamed).0.is_empty());
        assert_eq!(grouped_rows(&changes, Status::All).2, 4);
    }

    #[::core::prelude::v1::test]
    fn conflicts_and_renames_are_distinct_from_additions_and_deletions() {
        for code in ["DD", "AU", "UD", "UA", "DU", "AA", "UU"] {
            let conflict = change(code, "conflicted");
            for side in [true, false] {
                assert!(Status::Conflicted.matches(&conflict, side));
                assert!(!Status::Deleted.matches(&conflict, side));
                assert!(!Status::Added.matches(&conflict, side));
            }
        }
        let mut renamed = change("RM", "after");
        renamed.from = Some("before".into());
        let (rows, _, _) = grouped_rows(&[renamed], Status::Renamed);
        assert_eq!(
            group_paths(&rows, true),
            [PathBuf::from("after"), PathBuf::from("before")]
        );
        assert!(group_paths(&rows, false).is_empty());
        assert!(Status::Copied.matches(&change("C.", "copy"), true));
        assert!(Status::TypeChanged.matches(&change(".T", "link"), false));
    }
}
