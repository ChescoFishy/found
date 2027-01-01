use super::*;
use std::ops::Range;
use theme::look;
use ui::{BRANCH, counted, note, tool};
use view::*;

pub const PANEL: &str = "Git Merge";
/// The command, and what stands for it.
const MERGE: &str = "Merge Branch";
pub const SYMBOL: &str = "arrow.triangle.merge";
const WIDTH: f32 = 700.;
/// The rows of branches and of files.
const LINE: f32 = 28.;
const FILE: f32 = 44.;

/// What the sheet has to do, besides being opened.
pub fn runs(cmd: &str) -> bool {
    matches!(
        cmd,
        MERGE
            | "Merge Now"
            | "Another Branch"
            | "Look at Merge"
            | "Open Conflicts"
            | "Finish Merge"
            | "Abort Merge"
            | "Abort Now"
            | "Keep Merging"
    )
}
/// A branch as it is called where it was picked. One that is only on a remote
/// may have lost the name of that.
#[derive(Clone)]
pub struct Wanted {
    pub name: String,
    pub here: bool,
}
impl Wanted {
    pub(super) fn find(&self, all: &[Source]) -> Option<Source> {
        let same = |s: &&Source| s.remote != self.here && s.name == self.name;
        let short = |s: &&Source| {
            s.remote && s.name.split_once('/').is_some_and(|(_, name)| name == self.name)
        };
        let found = all.iter().find(same);
        let found = found.or_else(|| all.iter().find(short).filter(|_| !self.here));
        found.cloned()
    }
}
#[derive(Default)]
enum Stage {
    #[default]
    Looking,
    /// Which branch it is about.
    Choosing,
    Shown(Box<Preview>),
    /// It began, here or anywhere else.
    UnderWay(Vec<Conflict>),
    Stuck(String),
}
#[derive(Default)]
pub struct State {
    root: PathBuf,
    id: PathBuf,
    sources: Arc<Vec<Source>>,
    source: Option<Source>,
    stage: Stage,
    /// Whether to give up on it is being asked.
    stops: bool,
    /// Why the last thing did not work.
    trouble: Option<String>,
    serial: u64,
    scroll: UniformListScrollHandle,
}
impl State {
    pub(in crate::projects) fn is_at(&self, root: &Path) -> bool {
        !self.root.as_os_str().is_empty() && self.root.starts_with(root)
    }
    /// What there is to say about it in a test.
    #[cfg(feature = "snapshots")]
    pub fn told(&self) -> String {
        match &self.stage {
            Stage::Looking => "looking".into(),
            Stage::Choosing => format!("choosing of {}", self.sources.len()),
            Stage::Shown(p) => {
                let all = p.conflicts.as_ref().map_or(0, Vec::len);
                let stands = if p.blocked.is_some() { " blocked" } else { "" };
                format!(
                    "{} → {} commits {} files {} conflicts {all}{stands}",
                    p.source.name, p.target, p.commits, p.files
                )
            }
            Stage::UnderWay(all) => {
                let ready = all.iter().filter(|c| c.standing == Standing::Ready).count();
                format!("under way ready {ready}/{}", all.len())
            }
            Stage::Stuck(why) => format!("stuck {why}"),
        }
    }
}
/// What there is to see, read away from the windows.
enum Seen {
    UnderWay(Vec<Conflict>),
    Branches,
    Preview(Preview),
}
fn see(root: &Path, id: &Path, source: Option<&Source>) -> Result<Seen> {
    git::validate(root, id)?;
    if let Some(all) = conflicts(root)? {
        return Ok(Seen::UnderWay(all));
    }
    match source {
        Some(source) => preview(root, id, source).map(Seen::Preview),
        None => Ok(Seen::Branches),
    }
}
/// A few names in one line.
fn listed(files: &[PathBuf], most: usize) -> String {
    let mut names: Vec<_> = files.iter().take(most).map(|f| f.display().to_string()).collect();
    if files.len() > most {
        names.push(trf("and %d more", &[&(files.len() - most)]))
    }
    names.join("\n")
}
fn commits(n: usize) -> String {
    counted(n, "1 commit", "%d commits")
}
impl Conflict {
    fn says(&self) -> String {
        let sides = tr(match self.sides {
            Sides::BothChanged => "Changed on both sides",
            Sides::BothAdded => "Added on both sides",
            Sides::DeletedThere => "Changed here, deleted there",
            Sides::DeletedHere => "Deleted here, changed there",
            Sides::Moved => "Renamed or deleted on one side",
        });
        let next = match self.standing {
            Standing::Marked(n) => counted(n, "1 conflict left", "%d conflicts left"),
            Standing::Ready => tr("No conflicts left"),
            Standing::Asks => tr("Check it, then mark it"),
        };
        format!("{sides}  ·  {next}")
    }
}

impl Browser {
    pub(in crate::projects) fn open_merge(
        &mut self,
        root: &Path,
        wanted: Option<Wanted>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.target_tree(root);
        let serial = self.projects.merge.serial;
        self.projects.merge = State {
            root: root.to_owned(),
            id: self.projects.id.clone(),
            serial,
            ..Default::default()
        };
        self.prompt(PANEL, String::new(), w, cx);
        self.input.update(cx, |input, _| input.hint(tr("Search branches…")));
        self.look_at_merge(wanted, cx)
    }
    /// Look again, for what is chosen now or for this branch.
    fn look_at_merge(&mut self, wanted: Option<Wanted>, cx: &mut Cx) {
        let state = &mut self.projects.merge;
        state.serial += 1;
        let serial = state.serial;
        let (root, id) = (state.root.clone(), state.id.clone());
        let chosen = state.source.clone();
        let own = self.projects.index.at(&root).map(|(_, tree)| tree.branch.clone());
        let task = cx.background_executor().spawn(async move {
            let mut all = sources(&root).unwrap_or_default();
            all.retain(|s| s.remote || Some(&s.name) != own.as_ref());
            let source = match &wanted {
                Some(wanted) => wanted.find(&all),
                None => chosen,
            };
            let seen = see(&root, &id, source.as_ref());
            (all, source, seen)
        });
        cx.spawn(async move |this, cx| {
            let (all, source, seen) = task.await;
            this.update(cx, |app, cx| {
                let state = &mut app.projects.merge;
                if state.serial != serial {
                    return;
                }
                state.sources = Arc::new(all);
                state.source = source;
                state.stage = match seen {
                    Ok(Seen::UnderWay(all)) => Stage::UnderWay(all),
                    Ok(Seen::Branches) => Stage::Choosing,
                    Ok(Seen::Preview(p)) => Stage::Shown(Box::new(p)),
                    Err(why) => Stage::Stuck(why),
                };
                // Only the list of branches has something to type.
                if app.panel == PANEL && !matches!(app.projects.merge.stage, Stage::Choosing) {
                    app.soon(cx, |app, w, cx| w.focus(&app.focus, cx))
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
        cx.notify()
    }
    /// Something changed in a checkout, maybe a file with a conflict in it.
    pub(in crate::projects) fn merge_came(&mut self, old: Option<&Index>, cx: &mut Cx) {
        let state = &self.projects.merge;
        let waits = matches!(state.stage, Stage::Looking | Stage::Choosing);
        if self.panel != PANEL || is_busy(cx) || waits {
            return;
        }
        if let Some(old) = old
            && let (Some((prev, _)), Some((now, _))) =
                (old.at(&state.root), self.projects.index.at(&state.root))
            && std::ptr::eq(prev, now)
        {
            return;
        }
        self.look_at_merge(None, cx)
    }
    /// Window regained focus: refresh an open merge sheet even if opened from
    /// Projects or for another worktree.
    pub fn merge_activated(&mut self, cx: &mut Cx) {
        if self.panel != PANEL {
            return;
        }
        let root = self.projects.merge.root.clone();
        if !root.as_os_str().is_empty() {
            visit(&root, cx);
        }
        self.merge_came(None, cx)
    }
    fn matching_sources(&self, cx: &App) -> Vec<Source> {
        let typed = self.input.read(cx).content.trim().to_lowercase();
        let all = self.projects.merge.sources.iter();
        all.filter(|s| s.name.to_lowercase().contains(&typed)).cloned().collect()
    }
    fn merge_from(&mut self, source: Source, cx: &mut Cx) {
        let state = &mut self.projects.merge;
        state.source = Some(source);
        state.stage = Stage::Looking;
        state.trouble = None;
        self.look_at_merge(None, cx)
    }
    /// Return, which never begins something with conflicts.
    pub fn accept_merge(&mut self, w: &mut Window, cx: &mut Cx) {
        match &self.projects.merge.stage {
            _ if self.projects.merge.stops => {}
            Stage::Choosing => {
                if let Some(first) = self.matching_sources(cx).into_iter().next() {
                    self.merge_from(first, cx)
                }
            }
            Stage::Shown(p) if p.blocked.is_none() && p.conflicts.as_ref().is_some_and(Vec::is_empty) => {
                self.merge_action("Merge Now", w, cx)
            }
            Stage::UnderWay(all) if all.iter().all(|c| c.standing == Standing::Ready) => {
                self.merge_action("Finish Merge", w, cx)
            }
            _ => {}
        }
    }
    pub(in crate::projects) fn merge_action(
        &mut self,
        cmd: &'static str,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if cmd != MERGE && (self.panel != PANEL || is_busy(cx)) {
            return;
        }
        let state = &mut self.projects.merge;
        let (root, id) = (state.root.clone(), state.id.clone());
        match cmd {
            MERGE => {
                let at = self.git_path().and_then(|path| self.projects.index.at(path));
                if let Some(root) = at.map(|(_, tree)| tree.root.clone()) {
                    self.open_merge(&root, None, w, cx)
                }
            }
            "Another Branch" => self.open_merge(&root, None, w, cx),
            "Look at Merge" => {
                state.trouble = None;
                self.look_at_merge(None, cx)
            }
            "Abort Merge" | "Keep Merging" => state.stops = cmd == "Abort Merge",
            "Open Conflicts" => {
                if let Stage::UnderWay(all) = &state.stage {
                    let left = all.iter().filter(|c| c.standing != Standing::Ready && c.there);
                    let files: Vec<_> = left.map(|c| root.join(&c.file)).collect();
                    self.edit_files(files)
                }
            }
            "Merge Now" => {
                if let Stage::Shown(shown) = &state.stage {
                    let shown = shown.clone();
                    let done = trf("“%1$@” merged into “%2$@”", &[&shown.source.name, &shown.target]);
                    self.merge_work(move || merge(&root, &id, &shown), done, cx)
                }
            }
            "Finish Merge" => self.merge_work(
                move || finish(&root, &id).map(|_| Outcome::Merged),
                tr("Merge finished"),
                cx,
            ),
            "Abort Now" => self.merge_work(
                move || abort(&root, &id).map(|_| Outcome::Merged),
                tr("Merge stopped. The files are as before."),
                cx,
            ),
            _ => {}
        }
        cx.notify()
    }
    fn edit_files(&self, files: Vec<PathBuf>) {
        if !files.is_empty() {
            platform::open_with(self.projects.index.prefs.editor.clone().into(), files)
        }
    }
    /// Git at work. The sheet stays as long as there is something left to do.
    fn merge_work(
        &mut self,
        work: impl FnOnce() -> Result<Outcome> + Send + 'static,
        done: String,
        cx: &mut Cx,
    ) {
        if is_busy(cx) {
            return;
        }
        let root = self.projects.merge.root.clone();
        self.projects.merge.trouble = None;
        self.projects.merge.stops = false;
        // What was still being looked at is not so anymore.
        self.projects.merge.serial += 1;
        cx.global_mut::<Library>().busy = true;
        let task = cx.background_executor().spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err(tr("Unknown Git operation")))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            cx.update(|cx| {
                cx.global_mut::<Library>().busy = false;
                let requests = &cx.global::<Library>().requests;
                let _ = requests.send(Request::Visit(root.clone()));
            });
            this.update(cx, |app, cx| {
                let open = app.panel == PANEL && app.projects.merge.root == root;
                match result {
                    Ok(Outcome::Merged) => {
                        if open {
                            app.soon(cx, |app, w, cx| {
                                if app.panel == PANEL {
                                    app.dismiss(w, cx)
                                }
                            })
                        }
                        app.announce(done, "checkmark", cx)
                    }
                    Ok(Outcome::Conflicts) => {
                        if open {
                            app.look_at_merge(None, cx)
                        } else {
                            let says = tr("The merge has conflicts to resolve");
                            app.announce(says, "exclamationmark.triangle", cx)
                        }
                    }
                    Err(why) if open => {
                        app.projects.merge.trouble = Some(why);
                        app.look_at_merge(None, cx)
                    }
                    Err(why) if app.panel.is_empty() => app.fail(tr(MERGE), why),
                    Err(why) => app.announce(why, "exclamationmark.triangle", cx),
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
        cx.notify()
    }
    fn mark_resolved(&mut self, file: PathBuf, cx: &mut Cx) {
        let (root, id) = (self.projects.merge.root.clone(), self.projects.merge.id.clone());
        let work = move || resolve(&root, &id, &file).map(|_| Outcome::Conflicts);
        self.merge_work(work, String::new(), cx)
    }

    /// Above everything about a checkout in which something was begun.
    pub fn merge_banner(&self, i: usize, cx: &mut Cx) -> Option<Div> {
        let (_, tree) = self.mapped(i)?;
        let what = tree.doing?;
        let t = look();
        let left = tree.changes.iter().filter(|c| c.is_unmerged()).count();
        let root = tree.root.clone();
        let (title, says, label) = match &tree.merging {
            Some(name) => (
                trf("Merging “%@”", &[name]),
                match left {
                    0 => tr("Ready to be finished"),
                    n => counted(n, "1 file with conflicts", "%d files with conflicts"),
                },
                tr(if left > 0 { "Resolve…" } else { "Finish…" }),
            ),
            None => (
                trf("%@ in progress", &[&tr(what)]),
                tr("Finish it or stop it in the terminal."),
                tr("Terminal"),
            ),
        };
        let merging = tree.merging.is_some();
        let words = |text: String| div().truncate().child(text);
        Some(
            row()
                .flex_shrink_0()
                .gap(px(9.))
                .p(px(8.))
                .rounded(theme::round(8.))
                .bg(t.button)
                .text_size(px(12.))
                .child(symbol_in(
                    18.,
                    if merging { SYMBOL } else { "exclamationmark.triangle" },
                    14.,
                    t.accent_text,
                ))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            words(title.clone())
                                .id(("merge-banner-title", i))
                                .font_weight(FontWeight::SEMIBOLD)
                                .tooltip(tip(title)),
                        )
                        .child(words(says).text_size(px(11.)).text_color(t.soft)),
                )
                .child(clean::act(
                    format!("merge-banner-{i}"),
                    label,
                    merging,
                    move |app, w, cx| match merging {
                        true => app.open_merge(&root, None, w, cx),
                        false => app.project_terminal(root.clone()),
                    },
                    cx,
                )),
        )
    }

    pub fn merge_sheet(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let state = &self.projects.merge;
        let busy = is_busy(cx);
        let looking = matches!(state.stage, Stage::Looking);
        let known = self.projects.index.at(&state.root);
        let branch = known.map(|(_, tree)| tree.branch.clone()).unwrap_or_default();
        let under_way = matches!(state.stage, Stage::UnderWay(_));
        let head = row()
            .gap(px(9.))
            .flex_shrink_0()
            .child(symbol(SYMBOL, 16., t.accent))
            .child(dialog::heading(tr(if under_way { "Merge in Progress" } else { MERGE })))
            .child(div().flex_1())
            .when(busy || looking, |d| {
                d.child(note(tr(if busy { "Working…" } else { "Looking…" })))
            })
            .when(!busy && !looking, |d| {
                d.child(tool(
                    "merge-look",
                    "arrow.clockwise",
                    tr("Look Again"),
                    |app, w, cx| app.run("Look at Merge", w, cx),
                    cx,
                ))
            })
            .child(tool(
                "merge-close",
                "xmark",
                tr("Close"),
                |app, w, cx| app.dismiss(w, cx),
                cx,
            ));
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height);
        // Nothing of a list is cut off by the low window it is in.
        let room = (height - 300.).max(90.);
        let sheet = dialog::sheet((width - 44.).min(WIDTH))
            .text_size(px(13.))
            .child(head);
        let from = match (&state.source, known) {
            (_, Some((_, Tree { merging: Some(name), .. }))) if under_way => Some(name.clone()),
            (Some(source), _) => Some(source.name.clone()),
            _ => None,
        };
        let sheet = sheet.child(self.merge_route(from, branch, cx));
        let sheet = match &state.stage {
            Stage::Looking => sheet,
            Stage::Choosing => self.merge_choices(sheet, room, cx),
            Stage::Shown(p) => self.merge_preview(sheet, p, busy, cx),
            Stage::UnderWay(all) => self.merge_conflicts(sheet, all, room, busy, cx),
            Stage::Stuck(why) => sheet.child(says("exclamationmark.triangle.fill", t.danger, why.clone(), None)).child(
                row()
                    .justify_end()
                    .gap(px(8.))
                    .child(button(tr("Another Branch…"), "Another Branch", cx))
                    .child(main_button(tr("Close"), "Dismiss", cx)),
            ),
        };
        sheet.children(state.trouble.clone().map(|why| {
            div()
                .id("merge-trouble")
                .max_h(px(110.))
                .overflow_y_scroll()
                .child(says("exclamationmark.triangle.fill", t.danger, why, None))
        }))
    }
    /// From where to where, and in which folder.
    fn merge_route(&self, from: Option<String>, to: String, _: &mut Cx) -> Div {
        let t = look();
        let place = |name: Option<String>| {
            let known = name.is_some();
            row()
                .min_w_0()
                .h(px(26.))
                .px(px(10.))
                .gap(px(6.))
                .rounded(theme::round(7.))
                .bg(t.button)
                .child(symbol(BRANCH, 11., t.accent_text))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .when(!known, |d| d.text_color(t.soft))
                        .child(name.unwrap_or_else(|| tr("Choose a branch"))),
                )
        };
        col()
            .flex_shrink_0()
            .gap(px(7.))
            .child(
                row()
                    .min_w_0()
                    .gap(px(9.))
                    .child(place(from))
                    .child(symbol("arrow.right", 12., t.soft))
                    .child(place(Some(to))),
            )
            .child(note(paths::short(&self.projects.merge.root)).truncate())
    }
    fn merge_choices(&self, sheet: Div, room: f32, cx: &mut Cx) -> Div {
        let t = look();
        let all = Arc::new(self.matching_sources(cx));
        let count = all.len();
        let scroll = &self.projects.merge.scroll;
        let list = if count == 0 {
            row()
                .h(px(LINE * 3.))
                .justify_center()
                .child(note(tr("No other branches")))
        } else {
            let rows = uniform_list(
                "merge-branches",
                count,
                cx.processor(move |_, range: Range<usize>, _, cx| {
                    let rows = range.filter_map(|n| Some((n, all.get(n)?.clone())));
                    rows.map(|(n, source)| source_row(n, source, cx)).collect::<Vec<_>>()
                }),
            )
            .track_scroll(scroll)
            .size_full();
            let height = (count as f32 * LINE).min(LINE * 10.5).min(room);
            div()
                .h(px(height))
                .child(self.scrolled("merge-branches-bar", rows, scroll, cx))
        };
        sheet
            .child(field(&self.input))
            .child(list.flex_shrink_0().border_color(t.line))
            .child(
                row()
                    .justify_end()
                    .child(button(tr("Cancel"), "Dismiss", cx)),
            )
    }
    fn merge_preview(&self, sheet: Div, p: &Preview, busy: bool, cx: &mut Cx) -> Div {
        let t = look();
        let brings = trf(
            "%1$@ and %2$@ come in",
            &[&commits(p.commits), &counted(p.files, "1 changed file", "%d changed files")],
        );
        let how = if p.forward {
            trf("“%@” has nothing of its own and only moves forward.", &[&p.target])
        } else {
            trf("A merge commit is added to “%@”. Nothing is pushed.", &[&p.target])
        };
        let sheet = sheet.child(says("tray.and.arrow.down", t.accent_text, brings, Some(how)));
        let clean = p.conflicts.as_ref().is_some_and(Vec::is_empty);
        let sheet = sheet.child(match &p.conflicts {
            Some(files) if files.is_empty() => {
                says("checkmark.circle.fill", t.added, tr("No conflicts"), None)
            }
            Some(files) => says(
                "exclamationmark.triangle.fill",
                t.danger,
                counted(
                    files.len(),
                    "1 file will have conflicts",
                    "%d files will have conflicts",
                ),
                Some(listed(files, 5)),
            ),
            None => says(
                "questionmark.circle",
                t.soft,
                tr("This version of Git can’t tell whether there will be conflicts"),
                None,
            ),
        });
        let blocked = p.blocked.is_some();
        let sheet = match &p.blocked {
            Some(Blocked { why, files }) => {
                sheet.child(says("hand.raised.fill", t.danger, why.clone(), Some(listed(files, 5))))
            }
            None if !clean => sheet.child(note(tr(
                "You can merge anyway and resolve them one by one, or stop the merge and be back here.",
            ))),
            None => sheet,
        };
        let go = tr(if clean { "Merge Now" } else { "Merge Anyway" });
        let go = match blocked || busy {
            true => disabled_button(go, "Merge Now"),
            false if clean => main_button(go, "Merge Now", cx),
            false => button(go, "Merge Now", cx),
        };
        sheet.child(
            row()
                .flex_shrink_0()
                .gap(px(8.))
                .child(button(tr("Another Branch…"), "Another Branch", cx))
                .child(div().flex_1())
                .child(button(tr("Cancel"), "Dismiss", cx))
                .child(go),
        )
    }
    fn merge_conflicts(
        &self,
        sheet: Div,
        all: &[Conflict],
        room: f32,
        busy: bool,
        cx: &mut Cx,
    ) -> Div {
        let t = look();
        let ready = all.iter().filter(|c| c.standing == Standing::Ready).count();
        let left = all.len() - ready;
        let sheet = sheet.child(match left {
            0 => says(
                "checkmark.circle.fill",
                t.added,
                tr("All conflicts are resolved"),
                Some(tr("Finish the merge to commit it. Nothing is pushed.")),
            ),
            n => says(
                "exclamationmark.triangle.fill",
                t.danger,
                counted(n, "1 file with conflicts", "%d files with conflicts"),
                Some(tr("Open each one, keep what it should say and save it.")),
            ),
        });
        let count = all.len();
        let scroll = &self.projects.merge.scroll;
        let sheet = sheet.when(count > 0, |sheet| {
            let rows = uniform_list(
                "merge-files",
                count,
                cx.processor(move |app, range: Range<usize>, _, cx| {
                    let Stage::UnderWay(all) = &app.projects.merge.stage else {
                        return vec![];
                    };
                    range
                        .filter_map(|n| Some(app.conflict_row(n, all.get(n)?, cx)))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(scroll)
            .size_full();
            let height = (count as f32 * FILE).min(FILE * 6.5).min(room);
            sheet.child(
                div()
                    .flex_shrink_0()
                    .h(px(height))
                    .child(self.scrolled("merge-files-bar", rows, scroll, cx)),
            )
        });
        if self.projects.merge.stops {
            return sheet
                .child(says(
                    "exclamationmark.triangle.fill",
                    t.danger,
                    tr("Stop this merge?"),
                    Some(tr(
                        "The files go back to how they were before it. What was done to resolve conflicts is lost.",
                    )),
                ))
                .child(
                    row()
                        .flex_shrink_0()
                        .justify_end()
                        .gap(px(8.))
                        .child(button(tr("Keep Merging"), "Keep Merging", cx))
                        .child(dialog::risky(button(tr("Abort Merge"), "Abort Now", cx))),
                );
        }
        let finish = tr("Finish Merge");
        let editor = &self.projects.index.prefs.editor;
        let openable = all
            .iter()
            .filter(|c| c.standing != Standing::Ready && c.there)
            .count();
        sheet.child(
            row()
                .flex_shrink_0()
                .gap(px(8.))
                .child(match busy {
                    true => disabled_button(tr("Abort Merge…"), "Abort Merge"),
                    false => button(tr("Abort Merge…"), "Abort Merge", cx),
                })
                .child(div().flex_1())
                .when(openable > 1, |d| {
                    d.child(button(trf("Open All in %@", &[editor]), "Open Conflicts", cx))
                })
                .child(match left > 0 || busy {
                    true => disabled_button(finish, "Finish Merge"),
                    false => main_button(finish, "Finish Merge", cx),
                }),
        )
    }
    fn conflict_row(&self, n: usize, c: &Conflict, cx: &mut Cx) -> Div {
        let t = look();
        let (icon, ink) = match c.standing {
            Standing::Marked(_) => ("exclamationmark.triangle.fill", t.danger),
            Standing::Ready => ("checkmark.circle.fill", t.added),
            Standing::Asks => ("questionmark.circle", t.accent_text),
        };
        let path = self.projects.merge.root.join(&c.file);
        let editor = self.projects.index.prefs.editor.clone();
        let label = c.file.display().to_string();
        let mut line = row()
            .h(px(FILE))
            .w_full()
            .gap(px(9.))
            .child(symbol_in(18., icon, 13., ink))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis_middle()
                            .font_weight(FontWeight::MEDIUM)
                            .child(label.clone()),
                    )
                    .child(note(c.says()).truncate().text_size(px(11.))),
            );
        if c.standing == Standing::Asks {
            let file = c.file.clone();
            line = line.child(clean::act(
                format!("merge-mark-{n}"),
                tr("Mark as Resolved"),
                false,
                move |app, _, cx| app.mark_resolved(file.clone(), cx),
                cx,
            ))
        }
        if !c.there {
            return line;
        }
        let (edit, open) = (path.clone(), path);
        line.child(
            clean::act(
                format!("merge-edit-{n}"),
                tr("Open in Editor"),
                false,
                move |app, _, _| app.edit_files(vec![edit.clone()]),
                cx,
            )
            .aria_label(format!("{label}: {}", trf("Open in %@", &[&editor])))
            .tooltip(tip(trf("Open in %@", &[&editor]))),
        )
        .child(
            clean::act(
                format!("merge-open-{n}"),
                tr("Default App"),
                false,
                move |_, _, _| platform::open(vec![open.clone()]),
                cx,
            )
            .aria_label(format!("{label}: {}", tr("Open in the app for this kind of file")))
            .tooltip(tip(tr("Open in the app for this kind of file"))),
        )
    }
}
/// A sign, what it means, and more about it.
fn says(icon: &str, ink: Rgba, title: String, more: Option<String>) -> Div {
    row()
        .flex_shrink_0()
        .items_start()
        .gap(px(9.))
        .child(symbol_in(18., icon, 14., ink).pt(px(3.)))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .children(more.map(note)),
        )
}
fn source_row(n: usize, source: Source, cx: &mut Cx) -> Stateful<Div> {
    let t = look();
    let name = source.name.clone();
    row()
        .id(("merge-source", n))
        .role(Role::Button)
        .aria_label(name.clone())
        .h(px(LINE))
        .w_full()
        .px(px(8.))
        .gap(px(8.))
        .rounded(theme::round(5.))
        .hover(|s| s.bg(look().hover))
        .child(symbol_in(
            16.,
            if source.remote { "cloud" } else { BRANCH },
            12.,
            t.accent_text,
        ))
        .child(div().flex_1().min_w_0().truncate().child(name))
        .on_click(cx.listener(move |app, _, _, cx| app.merge_from(source.clone(), cx)))
}
