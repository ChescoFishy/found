use super::*;
use context::Choices;
use locale::trf;
use std::borrow::Cow;
use theme::look;
use view::*;

#[derive(Clone)]
pub(super) enum ProjectRow {
    Header {
        repo_idx: usize,
        pinned: bool,
        title: SharedString,
        details: SharedString,
        add_root: Option<PathBuf>,
    },
    Tree {
        repo_idx: usize,
        tree_idx: usize,
    },
    Cleaned {
        cleaned_idx: usize,
        record: Arc<clean::Record>,
    },
    Empty(SharedString),
    Issue(SharedString),
}

pub(super) struct SheetCache {
    index: Arc<Index>,
    version: u64,
    query: String,
    rows: Arc<Vec<ProjectRow>>,
    list: ListState,
}

fn build_project_rows(index: &Index, query: &str) -> Vec<ProjectRow> {
    let p = &index.prefs;
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut rows = Vec::new();
    let mut any = false;
    for (repo_idx, r) in index.repos.iter().enumerate() {
        if p.excluded.contains(&r.id) {
            continue;
        }
        let matching_trees: Vec<usize> = r
            .trees
            .iter()
            .enumerate()
            .filter(|(_, tree)| matches_filter_words(p, r, tree, &words))
            .map(|(ti, _)| ti)
            .collect();
        if matching_trees.is_empty() {
            continue;
        }
        any = true;
        let details: SharedString = [p.group(r), r.language, &activity(r.last)]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("   ·   ")
            .into();
        let add_root = r
            .trees
            .iter()
            .find(|t| t.available())
            .map(|t| t.root.clone());
        rows.push(ProjectRow::Header {
            repo_idx,
            pinned: index.is_pinned(&r.id),
            title: p.title(r).into(),
            details,
            add_root,
        });
        for tree_idx in matching_trees {
            rows.push(ProjectRow::Tree { repo_idx, tree_idx });
        }
    }
    for (cleaned_idx, record) in index.clean.missing(index).enumerate() {
        if record.matches(query) {
            any = true;
            rows.push(ProjectRow::Cleaned {
                cleaned_idx,
                record: record.clone(),
            });
        }
    }
    if !any {
        rows.push(ProjectRow::Empty(
            tr(if index.scanning {
                "Scanning…"
            } else if query.is_empty() {
                "Add a folder containing repositories, or clone a project."
            } else {
                "No matching projects"
            })
            .into(),
        ));
    }
    if let Some(issue) = &index.issue {
        rows.push(ProjectRow::Issue(issue.clone().into()));
    }
    rows
}

#[allow(clippy::ptr_arg)]
fn shared_code(code: &Cow<'static, str>) -> SharedString {
    match code {
        Cow::Borrowed(s) => SharedString::new_static(s),
        Cow::Owned(s) => SharedString::from(s.clone()),
    }
}

pub(super) fn tool(
    id: impl Into<SharedString>,
    icon: &str,
    label: String,
    action: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    tool_tinted(id, icon, label, look().accent_text, action, cx)
}
fn tool_tinted(
    id: impl Into<SharedString>,
    icon: &str,
    label: String,
    color: Rgba,
    action: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    let t = look();
    let hover = t.hover;
    row()
        .id(id.into())
        .role(Role::Button)
        .aria_label(label.clone())
        .justify_center()
        .size(px(23.))
        .flex_shrink_0()
        .rounded(theme::round(5.))
        .hover(move |s| s.bg(hover))
        .child(symbol(icon, 12., color))
        .tooltip(tip(label))
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            action(app, w, cx)
        }))
}
pub(super) fn note(text: String) -> Div {
    div().text_size(px(12.)).text_color(look().soft).child(text)
}
pub(super) fn toggle(
    label: &'static str,
    on: bool,
    action: impl Fn(&mut Browser, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    let t = look();
    row()
        .id(label)
        .role(Role::CheckBox)
        .aria_label(tr(label))
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .gap(px(7.))
        .h(px(26.))
        .flex_shrink_0()
        .child(symbol(
            if on {
                "checkmark.square.fill"
            } else {
                "square"
            },
            14.,
            if on { t.accent } else { t.soft },
        ))
        .child(tr(label))
        .on_click(cx.listener(move |a, _, _, cx| {
            action(a, cx);
            cx.notify()
        }))
}
fn matches_filter(p: &Preferences, r: &Repo, t: &Tree, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    matches_filter_words(p, r, t, &words)
}
fn matches_filter_words(p: &Preferences, r: &Repo, t: &Tree, words: &[&str]) -> bool {
    if words.is_empty() {
        return true;
    }
    let combined = format!(
        "{} {} {} {} {} {} {} {} {}",
        p.title(r),
        p.group(r),
        r.language,
        t.root.display(),
        t.branch,
        r.remote.as_deref().unwrap_or(""),
        t.summary(),
        if t.changes.is_empty() {
            tr("Clean")
        } else {
            tr("Changed")
        },
        r.root().display()
    )
    .to_lowercase();
    words.iter().all(|word| combined.contains(word))
}
pub(super) fn activity(last: Option<u64>) -> String {
    let Some(last) = last else {
        return String::new();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = now.saturating_sub(last) / 86400;
    match days {
        0 => tr("Today"),
        1 => tr("Yesterday"),
        _ => trf("%d days ago", &[&days]),
    }
}

impl Browser {
    pub fn project_sidebar(&self, h: f32, cx: &mut Cx) -> Option<Div> {
        let t = look();
        let index = &self.projects.index;
        let p = &index.prefs;
        if p.hidden {
            return None;
        }
        let hover = t.hover;
        let count = index.listed_count;
        let mut block = col()
            .flex_shrink_0()
            .text_size(px(t.theme.side.size))
            .text_color(t.side_ink)
            .child(
                row()
                    .h(px(h + 5.))
                    .gap(px(3.))
                    .child(
                        tool_tinted(
                            "fold-projects",
                            if p.collapsed {
                                "chevron.right"
                            } else {
                                "chevron.down"
                            },
                            tr("Projects"),
                            t.side_soft,
                            |a, _, cx| a.configure(cx, |p| p.collapsed ^= true),
                            cx,
                        )
                        .aria_expanded(!p.collapsed),
                    )
                    .child(
                        row()
                            .id("all-projects")
                            .role(Role::Button)
                            .aria_label(tr("Projects…"))
                            .flex_1()
                            .min_w_0()
                            .gap(px(5.))
                            .text_color(t.side_soft)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(12.))
                            .child(div().truncate().child(tr("Projects")))
                            .child(count.to_string())
                            .on_click(cx.listener(|app, _, w, cx| app.run("Projects", w, cx))),
                    )
                    .child(tool_tinted(
                        "project-add",
                        "plus",
                        tr("Add Project"),
                        t.side_soft,
                        |app, w, cx| {
                            let mut m = Choices::default();
                            m.commands(
                                app,
                                &[
                                    "Clone Repository…",
                                    "Add Scan Folder…",
                                    "Initialize Repository…",
                                    "Developer Settings…",
                                ],
                            );
                            m.open(w, cx)
                        },
                        cx,
                    )),
            );
        if p.collapsed {
            return Some(block);
        }
        if count == 0 && index.clean.missing(index).next().is_none() {
            let label = tr(if index.scanning {
                "Scanning…"
            } else {
                "Find Projects…"
            });
            return Some(
                block.child(
                    row()
                        .id("browse-projects")
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .pl(px(10.))
                        .h(px(h))
                        .gap(px(6.))
                        .rounded(customize::sidebar_corner())
                        .hover(move |d| d.bg(hover))
                        .child(symbol("folder.badge.plus", 14., t.side_icon))
                        .child(div().truncate().child(label))
                        .on_click(cx.listener(|a, _, w, cx| a.run("Projects", w, cx))),
                ),
            );
        }
        let current = index.at(self.pane().path());
        let current_repo = current.map(|(r, _)| r.id.as_path());
        let current_tree = current.map(|(_, t)| t.root.as_path());
        for (n, r) in index.listed().enumerate() {
            let id = r.id.clone();
            let open = self.projects.expanded.contains(&id);
            let chosen_tree = r.trees.iter().find(|t| t.available()).unwrap_or(&r.trees[0]);
            let root = chosen_tree.root.clone();
            let short = chosen_tree.short_root.clone();
            let title: SharedString = p.title(r).into();
            let menu = root.clone();
            let tab = root.clone();
            let pin = index.is_pinned(&id);
            let active = current_repo == Some(r.id.as_path());
            let mut line = row()
                .id(("project", n))
                .role(Role::ListItem)
                .aria_label(format!("{title}   {short}"))
                .aria_selected(active)
                .aria_expanded(open)
                .flex_shrink_0()
                .h(px(h))
                .rounded(customize::sidebar_corner())
                .gap(px(5.))
                .pr(px(6.))
                .hover(move |d| d.bg(hover))
                .child(
                    tool_tinted(
                        format!("expand-{n}"),
                        if open {
                            "chevron.down"
                        } else {
                            "chevron.right"
                        },
                        title.to_string(),
                        t.side_soft,
                        move |app, _, cx| {
                            if !app.projects.expanded.remove(&id) {
                                app.projects.expanded.insert(id.clone());
                            }
                            cx.notify()
                        },
                        cx,
                    )
                    .aria_expanded(open),
                )
                .child(symbol(
                    if pin { "pin.fill" } else { "folder.fill" },
                    14.,
                    t.side_icon,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(title),
                )
                .tooltip(tip(short))
                .on_click(cx.listener(move |a, _, w, cx| a.open_tree(root.clone(), "here", w, cx)))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |a, _, w, cx| a.open_tree(tab.clone(), "behind", w, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |a, _, w, cx| a.tree_menu(&menu, w, cx)),
                );
            if !open {
                line = line.child(
                    div()
                        .text_size(px(11.))
                        .text_color(t.side_soft)
                        .child(r.trees.len().to_string()),
                )
            }
            block = block.child(line);
            if open {
                for tree in &r.trees {
                    block = block.child(self.tree_row(tree, true, h, current_tree, cx))
                }
            }
        }
        for (n, r) in index.clean.missing(index).enumerate() {
            block = block.child(self.cleaned_side_row(n, h, r, cx))
        }
        Some(block)
    }

    fn tree_row(
        &self,
        tree: &Tree,
        side: bool,
        h: f32,
        current_tree: Option<&Path>,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let root = tree.root.clone();
        let [tab, menu, more, beside] = std::array::from_fn(|_| root.clone());
        let chosen = current_tree == Some(root.as_path());
        let hover = t.hover;
        let soft = if side { t.side_soft } else { t.soft };
        let ink = if side && chosen {
            t.side_chosen
        } else if side {
            t.side_ink
        } else {
            t.ink
        };
        let short = tree.short_root.clone();
        let summary = tree.summary.clone();
        let mut line = row()
            .id(SharedString::from(format!(
                "tree-{side}-{}",
                root.display()
            )))
            .role(Role::ListItem)
            .aria_label(format!("{}   {short}   {summary}", tree.branch))
            .aria_selected(chosen)
            .relative()
            .h(px(h))
            .flex_shrink_0()
            .gap(px(7.))
            .pl(px(if side { 28. } else { 10. }))
            .pr(px(6.))
            .rounded(if side {
                customize::sidebar_corner()
            } else {
                theme::round(6.)
            })
            .when(side && chosen, |d| d.child(customize::sidebar_selection()))
            .when(!side && chosen, |d| d.bg(t.idle))
            .when(!chosen, |d| d.hover(move |d| d.bg(hover)))
            .child(
                symbol(
                    "arrow.triangle.branch",
                    12.,
                    if chosen { ink } else { soft },
                )
                .relative(),
            )
            .child(
                col()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_color(ink).child(tree.branch.clone()))
                    .when(!side, |d| d.child(note(short.to_string()).truncate())),
            )
            .child(
                div()
                    .relative()
                    .text_size(px(11.))
                    .max_w(relative(0.4))
                    .truncate()
                    .text_color(if chosen { ink } else { soft })
                    .child(summary),
            )
            .tooltip(tip(tree
                .error
                .clone()
                .unwrap_or_else(|| short.to_string())));
        if !tree.available() {
            return line.opacity(0.65);
        }
        if !side {
            line = line
                .child(tool(
                    format!("beside-{}", root.display()),
                    "rectangle.split.2x1",
                    tr("Open Beside Current Folder"),
                    move |a, w, cx| a.open_tree(beside.clone(), "beside", w, cx),
                    cx,
                ))
                .child(tool(
                    format!("menu-{}", root.display()),
                    "ellipsis.circle",
                    tr("Worktree Actions"),
                    move |a, w, cx| a.tree_menu(&more, w, cx),
                    cx,
                ));
        }
        line.on_click(cx.listener(move |a, e: &ClickEvent, w, cx| {
            a.open_tree(
                root.clone(),
                if e.modifiers().platform {
                    "tab"
                } else {
                    "here"
                },
                w,
                cx,
            )
        }))
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |a, _, w, cx| a.open_tree(tab.clone(), "behind", w, cx)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |a, _, w, cx| a.tree_menu(&menu, w, cx)),
        )
    }

    pub fn branch_button(&self, i: usize, width: f32, cx: &mut Cx) -> Option<Stateful<Div>> {
        let pane = &self.panes[i];
        let (_, tree) = self.projects.index.at(pane.path())?;
        let root = tree.root.clone();
        let t = look();
        let hover = t.hover;
        let title = changed::title(tree);
        let wide = width > 24.;
        Some(
            row()
                .id(("branch", i))
                .role(Role::Button)
                .aria_label(title.clone())
                .rounded(theme::round(5.))
                .justify_center()
                .gap(px(4.))
                .h(px(22.))
                .w(px(width))
                .flex_shrink_0()
                .text_color(t.accent_text)
                .child(symbol("arrow.triangle.branch", 12., t.accent_text))
                .when(wide, |d| {
                    d.child(div().truncate().child(title.clone())).child(symbol(
                        "chevron.down",
                        8.,
                        t.soft,
                    ))
                })
                .hover(move |s| s.bg(hover))
                .tooltip(tip(title))
                .on_click(cx.listener(move |a, _, w, cx| {
                    a.activate(i, cx);
                    a.tree_menu(&root, w, cx)
                })),
        )
    }

    fn tree_menu(&mut self, path: &Path, w: &Window, cx: &mut Cx) {
        let Some((r, t)) = self.projects.index.at(path) else {
            return;
        };
        let target = path.to_owned();
        let mut m = Choices::default();
        for (label, mode) in [
            ("Open", "here"),
            ("Open in New Tab", "tab"),
            ("Open Beside Current Folder", "beside"),
        ] {
            let to = path.to_owned();
            m.add(tr(label), move |a, w, cx| a.open_tree(to, mode, w, cx));
        }
        let to = path.to_owned();
        m.add(tr("Open in Terminal"), move |a, _, _| {
            a.project_terminal(to)
        });
        let to = path.to_owned();
        m.add(tr("Open in Editor"), move |a, _, _| {
            platform::open_with(a.projects.index.prefs.editor.clone().into(), vec![to])
        });
        let to = path.display().to_string();
        m.add(tr("Copy Path"), move |a, _, cx| a.copy_text(to, cx));
        let mut actions = vec![
            "Git Changes",
            "Git History",
            "New Worktree",
            "Switch Branch",
        ];
        if r.remote.is_some() {
            actions.push("Open Remote")
        }
        m.rule();
        m.sub(tr("Worktrees"), |m| {
            for other in r.trees.iter().filter(|t| t.available()) {
                let to = other.root.clone();
                m.line(
                    other.branch.clone(),
                    to != path,
                    Some(to == path),
                    None,
                    move |a, w, cx| a.open_tree(to, "here", w, cx),
                );
            }
        });
        if path != r.root() {
            if t.locked {
                actions.push("Unlock Worktree")
            } else {
                actions.extend(["Lock Worktree", "Move Worktree"]);
                if !t.detached {
                    actions.push("Remove Worktree")
                }
            }
        }
        for cmd in actions {
            let root = target.clone();
            m.add(tr(cmd), move |a, w, cx| {
                a.target_tree(&root);
                a.tree_action(cmd, w, cx)
            });
        }
        let id = r.id.clone();
        let pinned = self.projects.index.prefs.pins.contains(&id);
        let edit_root = target.clone();
        m.rule()
            .add(tr("Edit Project"), move |a, w, cx| {
                a.target_tree(&edit_root);
                a.tree_action("Edit Project", w, cx)
            })
            .add(
                tr(if pinned {
                    "Unpin Project"
                } else {
                    "Pin Project"
                }),
                move |a, _, cx| {
                    a.configure(cx, |p| {
                        p.pins.retain(|i| *i != id);
                        if !pinned {
                            p.pins.insert(0, id)
                        }
                    })
                },
            );
        if pinned {
            let id = r.id.clone();
            m.add(tr("Move Pin to Top"), move |a, _, cx| {
                a.configure(cx, |p| {
                    p.pins.retain(|i| *i != id);
                    p.pins.insert(0, id)
                })
            });
        }
        let hide = r.id.clone();
        let hidden = self.projects.index.prefs.excluded.contains(&hide);
        self.clean_choices(&mut m, &hide);
        m.add(
            tr(if hidden {
                "Show Project"
            } else {
                "Hide Project"
            }),
            move |a, _, cx| {
                a.configure(cx, |p| {
                    if !p.excluded.remove(&hide) {
                        p.excluded.insert(hide);
                    }
                })
            },
        );
        m.open(w, cx)
    }

    pub fn open_first_project(&mut self, w: &mut Window, cx: &mut Cx) {
        let query = self.input.read(cx).content.to_lowercase();
        let index = self.projects.index.clone();
        for r in index.listed() {
            if let Some(tree) = r
                .trees
                .iter()
                .find(|t| t.available() && matches_filter(&index.prefs, r, t, &query))
            {
                return self.open_tree(tree.root.clone(), "here", w, cx);
            }
        }
    }

    pub fn project_sheet(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let s = &self.projects;
        let index = &s.index;
        let p = &index.prefs;
        let title = if self.panel == "Git Form" {
            s.action
        } else {
            self.panel
        };
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height);
        let busy = is_busy(cx);
        let head = row()
            .gap(px(9.))
            .flex_shrink_0()
            .child(symbol("arrow.triangle.branch", 16., t.accent))
            .child(dialog::heading(tr(title)))
            .child(div().flex_1())
            .when(busy, |d| d.child(note(tr("Working…"))))
            .when(self.panel == "Projects", |d| {
                let count = index.listed_count;
                d.child(note(if index.scanning {
                    tr("Scanning…")
                } else if count == 1 {
                    tr("1 project")
                } else {
                    trf("%d projects", &[&count])
                }))
                .child(tool(
                    "refresh-git",
                    "arrow.clockwise",
                    tr("Refresh Projects"),
                    |_, _, cx| refresh(cx),
                    cx,
                ))
                .child(tool(
                    "developer-options",
                    "gearshape",
                    tr("Developer Settings"),
                    |a, w, cx| a.run("Developer Settings", w, cx),
                    cx,
                ))
            })
            .child(tool(
                "close-projects",
                "xmark",
                tr("Close"),
                |a, w, cx| a.dismiss(w, cx),
                cx,
            ));
        let sheet =
            dialog::sheet((width - 44.).min(if self.panel == "Git Form" { 520. } else { 760. }))
                .text_size(px(13.))
                .child(head);
        if self.panel == "Git Form" {
            return self.git_form(sheet, cx);
        }
        let mut sheet = sheet.h(px((height - 52.).min(590.)));
        let mut list = col()
            .id(self.panel)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(3.));
        let mut footer = row().gap(px(8.)).flex_shrink_0();
        match self.panel {
            "Projects" => {
                let query = self.input.read(cx).content.to_lowercase();
                sheet = sheet.child(field(&self.input));
                let (cached_rows, list_state) = {
                    let mut cache = s.sheet_cache.borrow_mut();
                    let hit = cache.as_ref().is_some_and(|c| {
                        Arc::ptr_eq(&c.index, index)
                            && c.version == index.version
                            && c.query == query
                    });
                    if !hit {
                        let rows = Arc::new(build_project_rows(index, &query));
                        let list = ListState::new(rows.len(), ListAlignment::Top, px(240.));
                        *cache = Some(SheetCache {
                            index: index.clone(),
                            version: index.version,
                            query,
                            rows,
                            list,
                        });
                    }
                    let c = cache.as_ref().unwrap();
                    (c.rows.clone(), c.list.clone())
                };
                let current_tree = index
                    .at(self.pane().path())
                    .map(|(_, t)| t.root.clone());
                let entity = cx.entity().clone();
                let list_index = index.clone();
                let rows = gpui::list(list_state, move |i, _, cx| {
                    let Some(item) = cached_rows.get(i).cloned() else {
                        return div().into_any_element();
                    };
                    let current_tree = current_tree.clone();
                    let list_index = list_index.clone();
                    entity.update(cx, |app, cx| match item {
                        ProjectRow::Header {
                            repo_idx,
                            pinned,
                            title,
                            details,
                            add_root,
                        } => {
                            let t = look();
                            let mut header = row()
                                .pt(px(7.))
                                .pb(px(3.))
                                .px(px(8.))
                                .gap(px(8.))
                                .flex_shrink_0()
                                .child(symbol(
                                    if pinned { "pin.fill" } else { "folder.fill" },
                                    15.,
                                    t.accent,
                                ))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(title),
                                )
                                .child(note(details.to_string()).truncate())
                                .child(div().flex_1());
                            if let Some(root) = add_root {
                                header = header.child(tool(
                                    format!("new-tree-{repo_idx}"),
                                    "plus",
                                    tr("New Worktree"),
                                    move |a, w, cx| {
                                        a.target_tree(&root);
                                        a.tree_action("New Worktree", w, cx)
                                    },
                                    cx,
                                ))
                            }
                            header.pb(px(6.)).into_any_element()
                        }
                        ProjectRow::Tree { repo_idx, tree_idx } => {
                            let Some(tree) = list_index
                                .repos
                                .get(repo_idx)
                                .and_then(|r| r.trees.get(tree_idx))
                            else {
                                return div().into_any_element();
                            };
                            div()
                                .pb(px(3.))
                                .child(app.tree_row(
                                    tree,
                                    false,
                                    44.,
                                    current_tree.as_deref(),
                                    cx,
                                ))
                                .into_any_element()
                        }
                        ProjectRow::Cleaned {
                            cleaned_idx,
                            record,
                        } => div()
                            .pb(px(3.))
                            .child(app.cleaned_row(cleaned_idx, &record, cx))
                            .into_any_element(),
                        ProjectRow::Empty(msg) => {
                            note(msg.to_string()).mt(px(24.)).into_any_element()
                        }
                        ProjectRow::Issue(msg) => note(msg.to_string()).into_any_element(),
                    })
                })
                .size_full();
                list = col().id("Projects").flex_1().min_h_0().child(rows);
                footer = footer
                    .child(button(tr("Add Scan Folder…"), "Add Scan Folder", cx))
                    .child(button(tr("Clone Repository…"), "Clone Repository", cx))
                    .child(button(tr("Repository Cleanup…"), "Repository Cleanup", cx))
                    .child(div().flex_1())
                    .child(note(tr("⌘-click to open a tab")).truncate());
            }
            "Developer Settings" => {
                list=list.child(dialog::heading(tr("Scan folders")))
                    .child(note(tr("Found also remembers repositories you visit. Removing a scan folder keeps known projects.")));
                if !p.excluded.is_empty() {
                    list = list.child(row().child(button(
                        tr("Show Hidden Projects"),
                        "Show Hidden Projects",
                        cx,
                    )));
                }
                for (n, dir) in p.roots.iter().enumerate() {
                    let root = dir.clone();
                    list = list.child(
                        row()
                            .flex_shrink_0()
                            .gap(px(8.))
                            .child(symbol("folder", 13., t.accent))
                            .child(div().flex_1().min_w_0().truncate().child(paths::short(dir)))
                            .child(tool(
                                format!("remove-scan-{n}"),
                                "minus.circle",
                                tr("Remove Scan Folder"),
                                move |a, _, cx| a.configure(cx, |p| p.roots.retain(|d| d != &root)),
                                cx,
                            )),
                    );
                }
                list = list
                    .child(row().py(px(8.)).child(button(
                        tr("Add Scan Folder…"),
                        "Add Scan Folder",
                        cx,
                    )))
                    .child(toggle(
                        "Discover repositories while browsing",
                        p.discover,
                        |a, cx| a.configure(cx, |p| p.discover ^= true),
                        cx,
                    ))
                    .child(toggle(
                        "Show Projects in sidebar",
                        !p.hidden,
                        |a, cx| a.configure(cx, |p| p.hidden ^= true),
                        cx,
                    ))
                    .child(toggle(
                        "Show Git status next to filenames",
                        p.decorations,
                        |a, cx| a.configure(cx, |p| p.decorations ^= true),
                        cx,
                    ))
                    .child(toggle(
                        "Dim ignored files",
                        p.dim_ignored,
                        |a, cx| a.configure(cx, |p| p.dim_ignored ^= true),
                        cx,
                    ))
                    .child(dialog::heading(tr("Developer Folders")).mt(px(12.)))
                    .child(note(format!(
                        "{}   ·   {}",
                        paths::short(&p.projects),
                        paths::short(&p.worktrees)
                    )))
                    .child(dialog::heading(tr("Developer Apps")).mt(px(12.)))
                    .child(note(format!("{}   ·   {}", p.editor, p.terminal)));
                footer = footer
                    .child(button(tr("Developer Folders"), "Developer Folders", cx))
                    .child(button(tr("Developer Apps"), "Developer Apps", cx))
                    .child(button(tr("Repository Cleanup…"), "Repository Cleanup", cx))
                    .child(div().flex_1())
                    .child(main_button(tr("Projects"), "Projects", cx));
            }
            "Git Changes" => {
                if let Some((_, tree)) = index.at(&s.target) {
                    sheet = sheet.child(
                        note(format!(
                            "{}  /  {}    {}",
                            tree.short_root, tree.branch, tree.summary
                        ))
                        .truncate(),
                    );
                    if tree.changes.is_empty() {
                        list = list.child(note(
                            tree.error
                                .clone()
                                .unwrap_or_else(|| tr("Working tree clean")),
                        ))
                    } else {
                        let count = tree.changes.len();
                        let rows = uniform_list(
                            "changes",
                            count,
                            cx.processor(|a, range: std::ops::Range<usize>, _, cx| {
                                let Some((_, tree)) = a.projects.index.at(&a.projects.target)
                                else {
                                    return Vec::new();
                                };
                                range
                                    .filter_map(|i| {
                                        let change = tree.changes.get(i)?;
                                        Some(a.change_row(i, change, cx))
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&s.changes_scroll)
                        .size_full();
                        let rows = self.scrolled("changes-scroll", rows, &s.changes_scroll, cx);
                        list = col().id("changed-files").min_h_0().flex_1().child(rows);
                    }
                    footer = footer
                        .child(note(tr("Select a file to see its diff.")).truncate())
                        .child(div().flex_1())
                        .child(button(tr("Git History"), "Target History", cx))
                        .child(if tree.has_staged {
                            main_button(tr("Commit Staged…"), "Target Commit", cx)
                        } else {
                            disabled_button(tr("Commit Staged…"), "Target Commit")
                        });
                } else {
                    list = list.child(note(tr("Worktree registration changed")))
                }
            }
            _ => {
                if let Some(state) = s.preview_list.clone() {
                    let lines = s.preview.clone();
                    let (accent, danger, soft, ink) = (t.accent_text, t.danger, t.soft, t.ink);
                    let rows = gpui::list(state, move |i, _, _| {
                        let line = &lines[i];
                        let color = match line.as_bytes().first() {
                            Some(b'+') => accent,
                            Some(b'-') => danger,
                            Some(b'@') => soft,
                            _ => ink,
                        };
                        div()
                            .w_full()
                            .text_color(color)
                            .child(line.clone())
                            .into_any_element()
                    })
                    .size_full();
                    list = col()
                        .id(self.panel)
                        .flex_1()
                        .min_h_0()
                        .font_family("Menlo")
                        .text_size(px(12.))
                        .child(rows);
                }
                footer = footer.child(button(tr("Git Changes"), "Target Changes", cx));
            }
        }
        sheet.child(list).child(footer)
    }

    fn change_row(&self, i: usize, change: &git::Change, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let hover = t.hover;
        let label = change.file.display().to_string();
        let mut line = row()
            .id(("change", i))
            .role(Role::Button)
            .aria_label(format!("{}   {}", change.code, label))
            .h(px(30.))
            .gap(px(9.))
            .px(px(6.))
            .rounded(theme::round(5.))
            .hover(move |s| s.bg(hover))
            .child(
                div()
                    .font_family("Menlo")
                    .text_color(t.accent_text)
                    .child(shared_code(&change.code)),
            )
            .child(div().flex_1().truncate().child(label));
        for (stage, cmd, symbol, label) in [
            (true, "Stage Selection", "plus.circle", "Stage"),
            (false, "Unstage Selection", "minus.circle", "Unstage"),
        ] {
            let code = change.code.as_bytes();
            if (stage && code[1] == b'.') || (!stage && matches!(code[0], b'.' | b'?')) {
                continue;
            }
            let files = std::iter::once(change.file.clone())
                .chain(change.from.clone())
                .collect::<Vec<_>>();
            line = line.child(tool(
                format!("git-{stage}-{i}"),
                symbol,
                tr(label),
                move |a, w, cx| {
                    a.projects.selection = files.clone();
                    a.submit_action(cmd, String::new(), String::new(), w, cx)
                },
                cx,
            ));
        }
        let change = change.clone();
        line.on_click(cx.listener(move |a, _, w, cx| a.read_git(Some(change.clone()), w, cx)))
    }

    fn git_form(&self, sheet: Div, cx: &mut Cx) -> Div {
        let s = &self.projects;
        let mut body = col()
            .id("git-fields")
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(7.));
        if !s.description.is_empty() {
            body = body.child(note(s.description.clone()))
        }
        let new = s.action == "New Worktree";
        if new {
            body = body.child(toggle(
                "Use an existing branch",
                s.existing,
                |a, _| a.projects.existing ^= true,
                cx,
            ));
        }
        let mut valid = !is_busy(cx);
        if !s.input.is_empty() {
            let value = self.input.read(cx).content.trim().to_owned();
            valid &= !value.is_empty() || s.action == "Edit Project";
            let mut label = row().gap(px(7.)).child(note(tr(s.input)));
            if (s.existing || s.action == "Switch Branch")
                && let Some((r, _)) = s.index.at(&s.target)
                && !r.branches.is_empty()
            {
                let repo = r.id.clone();
                label = label.child(tool(
                    "pick-branch",
                    "chevron.down.circle",
                    tr("Local branches"),
                    move |a, w, cx| {
                        let Some(r) = a.projects.index.repos.iter().find(|r| r.id == repo) else {
                            return;
                        };
                        let mut m = Choices::default();
                        for branch in &r.branches {
                            let used = r.trees.iter().any(|t| t.branch == *branch);
                            let value = branch.clone();
                            m.line(value.clone(), !used, Some(used), None, move |a, w, cx| {
                                a.input.update(cx, |input, cx| input.set(value, 0, w, cx))
                            });
                        }
                        m.open(w, cx)
                    },
                    cx,
                ))
            }
            if matches!(s.action, "Add Scan Folder" | "Developer Folders") {
                label = label.child(tool(
                    "choose-projects",
                    "folder",
                    tr("Choose Folder…"),
                    |a, w, cx| a.pick_git_folder(false, w, cx),
                    cx,
                ))
            }
            body = body.child(label).child(field(&self.input));
            if self.git_two_fields() {
                let mut label = row().gap(px(7.)).child(note(tr(s.other)));
                if s.action == "Developer Folders" {
                    label = label.child(tool(
                        "choose-worktrees",
                        "folder",
                        tr("Choose Folder…"),
                        |a, w, cx| a.pick_git_folder(true, w, cx),
                        cx,
                    ))
                }
                body = body.child(label).child(field(&self.other));
                if matches!(s.action, "Developer Folders" | "Developer Apps") {
                    valid &= !self.other.read(cx).content.trim().is_empty();
                }
            }
            if new && let Some((r, _)) = s.index.at(&s.target) {
                let dest = actions::destination(
                    &s.index.prefs.worktrees,
                    r.root(),
                    &value,
                    s.destination.as_deref(),
                );
                body = body
                    .child(
                        row()
                            .gap(px(5.))
                            .child(tool(
                                "choose-dest",
                                "folder",
                                tr("Choose Parent Folder…"),
                                |a, w, cx| a.pick_git_folder(false, w, cx),
                                cx,
                            ))
                            .child(note(paths::short(&dest)).truncate()),
                    )
                    .child(toggle(
                        "Open in Editor",
                        s.open_editor,
                        |a, _| a.projects.open_editor ^= true,
                        cx,
                    ))
                    .child(toggle(
                        "Copy .env from this worktree",
                        s.copy_env,
                        |a, _| a.projects.copy_env ^= true,
                        cx,
                    ));
                valid &= s.existing || !self.other.read(cx).content.trim().is_empty();
            }
        }
        let label = tr(match s.action {
            "Developer Folders" | "Developer Apps" | "Edit Project" | "Cleanup Time" => "Save",
            "New Worktree" => "Create",
            "Add Scan Folder" => "Add",
            cmd => cmd,
        });
        let apply = if !valid {
            disabled_button(label, "Git Apply")
        } else if s.action == "Remove Worktree" {
            dialog::risky(button(label, "Git Apply", cx))
        } else {
            main_button(label, "Git Apply", cx)
        };
        sheet.child(body).child(
            row()
                .flex_shrink_0()
                .justify_end()
                .gap(px(8.))
                .child(button(tr("Cancel"), "Dismiss", cx))
                .child(apply),
        )
    }
}
