//! A window for the Git of one project, with room for what is side by side. It
//! has no list of files: the checkout it is about is its only row, and is always
//! chosen, so that everything Get Info says about a project is here as well.
use super::*;
use locale::trf;
use std::ops::Range;
use theme::look;
use ui::{UNCOMMITTED, WORKTREES, counted, tool, worktree_name};
use view::*;

/// What `Browser::page` says for it.
const WINDOW: &str = "Git Window";
const SIDE: f32 = 290.;
const PAD: f32 = 14.;
const SIZE: (f32, f32) = (1160., 740.);
const LEAST: (f32, f32) = (820., 480.);
/// Commands with a sense here, besides what every window can do.
const OWN: &[&str] = &[
    "Refresh Projects",
    "New Worktree…",
    "Switch Branch…",
    "Merge Branch…",
    "Fetch…",
    "Pull…",
    "Push…",
    "Commit Staged…",
    "Open Remote",
    "Open in Editor",
    "Repository Cleanup…",
    "Developer Settings…",
];
/// The ones about GitHub. `Browser::github_enabled` says when each has a sense.
const HUB: &[&str] = &["Pull Requests", "Issues", "Fork", "Publish to GitHub", "New Project"];

/// Whether the menus offer this with such a window in front.
pub fn offers(cmd: &str, in_repo: bool, has_remote: bool) -> bool {
    match cmd {
        "Open Remote" => has_remote,
        "Refresh Projects" | "Repository Cleanup…" | "Developer Settings…" => true,
        _ => in_repo && OWN.contains(&cmd),
    }
}
/// One for each project. Asked for again it comes to the front, and turns to
/// the checkout it was asked for.
pub fn open(root: &Path, cx: &mut App) {
    let index = cx.global::<Library>().index.clone();
    let Some((repo, tree)) = index.at(root) else {
        return;
    };
    let (id, root) = (repo.id.clone(), tree.root.clone());
    let known = &cx.global::<session::Windows>().git;
    if let Some((_, open)) = known.iter().find(|(of, _)| *of == id) {
        // One that is on its way has nothing to show yet.
        let Some(open) = open else { return };
        if let Some(open) = open.downcast::<Browser>()
            && open
                .update(cx, |app, w, cx| {
                    app.show_checkout(&root, w, cx);
                    w.activate_window()
                })
                .is_ok()
        {
            return;
        }
    }
    let all = &mut cx.global_mut::<session::Windows>().git;
    all.retain(|(of, _)| *of != id);
    all.push((id.clone(), None));
    let bounds = Bounds::centered(None, size(px(SIZE.0), px(SIZE.1)), cx);
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(index.prefs.title(repo).into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(18.), px(19.))),
        }),
        app_owns_titlebar_drag: true,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(LEAST.0), px(LEAST.1))),
        ..Default::default()
    };
    let of = id.clone();
    let opened = cx.open_window(options, move |w, cx| {
        let handle = w.window_handle();
        let all = &mut cx.global_mut::<session::Windows>().git;
        if let Some((_, open)) = all.iter_mut().find(|(known, _)| *known == of) {
            *open = Some(handle)
        }
        cx.new(|cx| Browser::about_git(root, w, cx))
    });
    cx.spawn(async move |cx| {
        if opened.await.is_err() {
            cx.update(|cx| {
                let all = &mut cx.global_mut::<session::Windows>().git;
                all.retain(|(of, _)| *of != id)
            })
        }
    })
    .detach()
}
/// Folders are looked at in a window that has files.
fn in_files(cx: &mut App, to: PathBuf, act: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static) {
    cx.defer(move |cx| {
        let windows = cx.window_stack().unwrap_or_else(|| cx.windows());
        for w in windows.into_iter().filter_map(|w| w.downcast::<Browser>()) {
            let done = w.update(cx, |app, w, cx| {
                if app.page.is_none() {
                    w.activate_window();
                    act(app, w, cx)
                }
                app.page.is_none()
            });
            if done.is_ok_and(|done| done) {
                return;
            }
        }
        launch(Tabs::new(to), cx)
    })
}

impl Browser {
    pub fn about_git(root: PathBuf, w: &mut Window, cx: &mut Cx) -> Self {
        let mut app = Self::with_page(Tabs::new(root.clone()), Some(WINDOW), w, cx);
        app.settle_on(root, w, cx);
        app
    }
    pub fn is_about_git(&self) -> bool {
        self.page == Some(WINDOW)
    }
    /// Another checkout, or the same again.
    pub fn show_checkout(&mut self, root: &Path, w: &mut Window, cx: &mut Cx) {
        if self.pane().path() == root {
            return cx.notify();
        }
        if !self.panel.is_empty() {
            self.dismiss(w, cx)
        }
        self.clear_inspector(0, cx);
        self.tabs = Tabs::new(root.to_owned());
        self.panes = vec![Pane::new(root.to_owned())];
        self.settle_on(root.to_owned(), w, cx)
    }
    fn settle_on(&mut self, root: PathBuf, w: &mut Window, cx: &mut Cx) {
        self.target_tree(&root);
        self.projects.changes_scroll = Default::default();
        let known = self.projects.index.at(&root);
        let merging = known.is_some_and(|(_, tree)| tree.merging.is_some());
        if let Some((repo, _)) = known {
            w.set_window_title(&self.projects.index.prefs.title(repo))
        }
        visit(&root, cx);
        self.watch_git(cx);
        if merging {
            self.open_merge(&root, None, w, cx)
        }
        let from = root.clone();
        let task = cx
            .background_executor()
            .spawn(async move { Entry::read(from) });
        cx.spawn(async move |this, cx| {
            let Some(entry) = task.await else { return };
            this.update(cx, |app, cx| {
                let p = app.current();
                if p.path() != root {
                    return;
                }
                browser::replace_rows(p, Arc::new(vec![entry]), cx);
                p.cursor = Some(0);
                p.selected = HashSet::from([root]).into();
                cx.notify()
            })
            .ok();
        })
        .detach();
        cx.notify()
    }
    /// What would show a folder here goes to a window with files. Says whether
    /// it did.
    pub fn leaves_git(
        &self,
        to: &Path,
        cx: &mut Cx,
        act: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    ) -> bool {
        if self.is_about_git() {
            in_files(cx, to.to_owned(), act)
        }
        self.is_about_git()
    }
    pub fn run_in_git(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) {
        let page = |page: &'static str, cx: &mut Cx| cx.defer(move |cx| Self::open_settings(page, cx));
        match cmd {
            "Close" if !self.panel.is_empty() => self.dismiss(w, cx),
            "Accept" => self.accept(w, cx),
            "Settings" => page("General", cx),
            "Edit Sidebar" => page("Sidebar", cx),
            "About Found" => page(settings::about::PAGE, cx),
            // Its buttons and sheets have commands no menu has.
            _ if OWN.iter().any(|own| own.trim_end_matches('…') == cmd)
                || HUB.contains(&cmd)
                || merge::runs(cmd)
                || matches!(
                    cmd,
                    "Git Apply"
                        | "Target Commit"
                        | "Target Changes"
                        | "Target History"
                        | "GitHub Go"
                        | "GitHub Stop"
                ) =>
            {
                self.aim();
                self.project_action(cmd, w, cx);
            }
            _ if [clean::PANEL, clean::QUESTION, clean::trees::QUESTION].contains(&self.panel) => {
                if !self.clean_action(cmd, w, cx) {
                    self.run_in_settings(cmd, w, cx)
                }
            }
            _ => self.run_in_settings(cmd, w, cx),
        }
        cx.notify()
    }
    /// Commands are about the checkout on show, whatever a menu was about.
    fn aim(&mut self) {
        let root = self.pane().path().to_owned();
        if self.panel.is_empty() && self.projects.target != root {
            self.target_tree(&root)
        }
    }
    pub fn git_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        if !self.panel.is_empty() {
            return self.panel_key(k, w, cx);
        }
        if k.key != "escape" || k.modifiers.modified() || self.editing_text(w, cx).is_some() {
            return;
        }
        if self.has_history_overlay(0) && self.restore_history(0)
            || self.close_github(0, cx)
            || self.close_map_wing(0)
        {
            cx.notify()
        }
    }

    pub fn git_window(&mut self, w: &mut Window, cx: &mut Cx) -> AnyElement {
        self.aim();
        self.inspect(0, inspector::Place::Column, cx);
        self.contents_motion(0, w, cx);
        self.chart(0, w, cx);
        let t = look();
        let paper = theme::over(if t.theme.modern { t.list } else { t.window }, t.panel);
        let width = f32::from(w.viewport_size().width) - SIDE - 2. * PAD - 1.;
        let known = self.projects.index.at(self.pane().path()).is_some();
        let main = col()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .bg(paper)
            .p(px(PAD));
        let main = if !known {
            main.items_center()
                .justify_center()
                .text_color(t.soft)
                .child(tr("This checkout is not there, or was not read yet."))
        } else if self.panel == "Git Diff" {
            main.child(self.diff_page(cx))
        } else {
            main.child(self.contents(0, inspector::Place::Column, width, cx))
                .children(self.history_overlay(0, inspector::Place::Column, width + 2. * PAD, cx))
        };
        col()
            .size_full()
            .bg(theme::over(t.toolbar_base(), t.panel))
            .font_family(t.theme.details)
            .child(self.git_head(w, cx))
            .child(
                row()
                    .items_start()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .border_t_1()
                    .border_color(t.divider)
                    .child(self.git_side(cx))
                    .child(main),
            )
            .into_any_element()
    }
    fn git_head(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let index = &self.projects.index;
        let root = self.pane().path().to_owned();
        let known = index.at(&root);
        let title = known.map_or_else(|| name(&root), |(repo, _)| index.prefs.title(repo));
        let subtitle = known.map_or_else(
            || SharedString::from(paths::short(&root)),
            |(_, tree)| tree.short_root.clone(),
        );
        let left = if w.is_fullscreen() { 16. } else { 88. };
        let names = moves_window(div().id("git-title"), cx)
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .justify_center()
            .pl(px(left))
            .pr(px(4.))
            .child(
                div()
                    .truncate()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(t.soft)
                    .child(subtitle),
            );
        let said = self.message.as_ref().map(|(text, icon)| {
            row()
                .min_w_0()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(t.soft)
                .child(symbol(icon, 12., t.accent_text))
                .child(div().min_w_0().truncate().child(text.clone()))
        });
        let space = moves_window(div().id("git-space"), cx)
            .h_full()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_end()
            .px(px(8.))
            .children(said);
        let head = row()
            .h(px(self.top()))
            .w_full()
            .flex_shrink_0()
            .gap(px(8.))
            .pr(px(12.))
            .child(names);
        let Some((repo, tree)) = known else {
            return head.child(space);
        };
        let remote = repo.remote.is_some() || self.projects.maps[0].has_remote();
        let (ahead, behind) = (tree.ahead, tree.behind);
        // How much there is to push or to pull is on the button for it.
        let with = |label: &str, sign: &str, n: usize| match n {
            0 => tr(label),
            n => format!("{} {sign}{n}", tr(label)),
        };
        // In a narrow window only their signs have room.
        let wide = w.viewport_size().width >= px(1060.);
        let mut act = |cmd: &'static str, icon: &'static str, label: String| match wide {
            true => button(label, cmd, cx).into_any_element(),
            false => tool(cmd, icon, label, move |a, w, cx| a.run(cmd, w, cx), cx)
                .into_any_element(),
        };
        let mut acts = vec![];
        if remote {
            acts.push(act("Fetch", "arrow.down.circle", tr("Fetch")));
            acts.push(act("Pull", "arrow.down.to.line", with("Pull", "↓", behind)));
            acts.push(act("Push", "arrow.up.to.line", with("Push", "↑", ahead)))
        }
        acts.push(act("Switch Branch", BRANCH, tr("Switch Branch…")));
        acts.push(act("Merge Branch", merge::SYMBOL, tr("Merge Branch…")));
        head.child(space)
            .children(acts)
            .child(div().w(px(1.)).h(px(18.)).bg(t.line))
            .child(tool(
                "git-worktree",
                WORKTREES,
                tr("New Worktree…"),
                |a, w, cx| a.run("New Worktree", w, cx),
                cx,
            ))
            .child(tool(
                "git-editor",
                "chevron.left.forwardslash.chevron.right",
                trf("Open in %@", &[&index.prefs.editor]),
                |a, w, cx| a.run("Open in Editor", w, cx),
                cx,
            ))
            .child(tool(
                "git-more",
                "ellipsis.circle",
                tr("More"),
                move |a, w, cx| a.tree_menu(&root, w, cx),
                cx,
            ))
    }
    /// The checkouts of the project, and what changed in the one on show.
    fn git_side(&self, cx: &mut Cx) -> Div {
        let t = look();
        let side = col()
            .w(px(SIDE))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(t.divider)
            .text_size(px(12.5));
        let Some((repo, tree)) = self.projects.index.at(self.pane().path()) else {
            return side;
        };
        let trees: Vec<_> = repo
            .checkouts()
            .enumerate()
            .map(|(n, one)| self.checkout_row(n, repo, one, one.root == tree.root, cx))
            .collect();
        let count = tree.changes.len();
        let has_loose = tree
            .changes
            .iter()
            .any(|c| c.code.as_bytes().get(1) != Some(&b'.') && !c.is_unmerged());
        let head = |text: String| {
            row()
                .h(px(26.))
                .flex_shrink_0()
                .px(px(14.))
                .gap(px(6.))
                .text_size(px(11.))
                .text_color(t.soft)
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().flex_1().min_w_0().truncate().child(text))
        };
        let lines = |sign: &str, n: usize, ink: Rgba| {
            (n > 0).then(|| div().text_color(ink).child(format!("{sign}{}", ui::brief(n))))
        };
        let changed = head(match count {
            0 => tr("Changes"),
            n => counted(n, "1 uncommitted change", "%d uncommitted changes"),
        })
            .children(lines("+", tree.added, t.added))
            .children(lines("−", tree.removed, t.danger))
            .when(has_loose, |d| {
                d.child(tool(
                    "stage-all",
                    "plus.circle",
                    tr("Stage All"),
                    |a, w, cx| {
                        let Some((_, tree)) = a.projects.index.at(a.pane().path()) else {
                            return;
                        };
                        let loose: Vec<PathBuf> = tree
                            .changes
                            .iter()
                            .filter(|c| c.code.as_bytes().get(1) != Some(&b'.') && !c.is_unmerged())
                            .flat_map(|c| std::iter::once(c.file.clone()).chain(c.from.clone()))
                            .collect();
                        if !loose.is_empty() {
                            a.projects.selection = loose;
                            a.submit_action("Stage Selection", String::new(), String::new(), w, cx)
                        }
                    },
                    cx,
                ))
            });
        let list = if count == 0 {
            col()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .text_color(t.soft)
                .child(symbol(UNCOMMITTED, 22., t.faint))
                .child(tree.error.clone().unwrap_or_else(|| tr("Working tree clean")))
        } else {
            let scroll = &self.projects.changes_scroll;
            let rows = uniform_list(
                "git-changes",
                count,
                cx.processor(|a, range: Range<usize>, _, cx| {
                    let Some((_, tree)) = a.projects.index.at(a.pane().path()) else {
                        return Vec::new();
                    };
                    let merging = tree.merging.is_some();
                    let shown = a.projects.diffed.as_ref().filter(|_| a.panel == "Git Diff");
                    let rows = range.filter_map(|i| {
                        let change = tree.changes.get(i)?;
                        let on = shown == Some(&change.file);
                        let row = a.change_row(i, change, merging, cx).w_full();
                        Some(row.when(on, |d| d.bg(look().pressed)))
                    });
                    rows.collect::<Vec<_>>()
                }),
            )
            .track_scroll(scroll)
            .size_full();
            col()
                .flex_1()
                .min_h_0()
                .px(px(8.))
                .child(self.scrolled("git-changes-bar", rows, scroll, cx))
        };
        let commit = tr("Commit Staged…");
        let commit = if tree.merging.is_some() {
            main_button(tr("Finish Merge…"), "Merge Branch", cx)
        } else if tree.has_staged && !is_busy(cx) {
            main_button(commit, "Commit Staged", cx)
        } else {
            disabled_button(commit, "Commit Staged")
        };
        side.child(head(tr("Checkouts")).mt(px(6.)))
            .child(
                col()
                    .id("git-checkouts")
                    .role(Role::List)
                    .flex_shrink_0()
                    .max_h(relative(0.4))
                    .overflow_y_scroll()
                    .px(px(8.))
                    .children(trees),
            )
            .child(changed.mt(px(8.)))
            .child(list)
            .child(
                row()
                    .flex_shrink_0()
                    .p(px(10.))
                    .border_t_1()
                    .border_color(t.line)
                    .child(commit.flex_1()),
            )
    }
    fn checkout_row(&self, n: usize, repo: &Repo, tree: &Tree, on: bool, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let main = repo.root() == tree.root;
        let (ink, soft) = if on { (t.accent_text, t.accent_text) } else { (t.ink, t.soft) };
        let says = ui::told(tree);
        let hint = [vec![tree.short_root.to_string()], says].concat().join("\n");
        let (to, menu) = (tree.root.clone(), tree.root.clone());
        row()
            .id(("git-checkout", n))
            .role(Role::ListItem)
            .aria_label(format!("{}, {hint}", tree.branch))
            .aria_selected(on)
            .h(px(38.))
            .flex_shrink_0()
            .px(px(8.))
            .gap(px(8.))
            .rounded(theme::round(6.))
            .when(on, |d| d.bg(t.pressed))
            .when(!on, |d| d.hover(|s| s.bg(look().hover)))
            .child(symbol_in(16., if main { "folder" } else { WORKTREES }, 13., ink))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .line_height(px(16.))
                            .text_color(ink)
                            .font_weight(FontWeight::MEDIUM)
                            .child(tree.branch.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.5))
                            .line_height(px(13.))
                            .text_color(t.soft)
                            .child(if main {
                                tr("Main folder")
                            } else {
                                worktree_name(repo, &tree.root)
                            }),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(soft)
                    .child(tree.summary.clone()),
            )
            .tooltip(tip(hint))
            .on_click(cx.listener(move |a, _, w, cx| a.show_checkout(&to, w, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |a, _, w, cx| {
                    cx.stop_propagation();
                    a.tree_menu(&menu, w, cx)
                }),
            )
    }
    /// What changed in a file, in place of the history.
    fn diff_page(&self, cx: &mut Cx) -> Div {
        let file = self.projects.diffed.as_ref();
        let file = file.map_or_default(|file| file.display().to_string());
        let head = row()
            .h(px(26.))
            .flex_shrink_0()
            .gap(px(8.))
            .child(symbol(UNCOMMITTED, 14., look().accent_text))
            .child(dialog::heading(file))
            .child(div().flex_1())
            .child(tool("close-diff", "xmark", tr("Close"), |a, w, cx| a.dismiss(w, cx), cx));
        col()
            .size_full()
            .gap(px(10.))
            .child(head)
            .children(self.git_lines())
    }
}
