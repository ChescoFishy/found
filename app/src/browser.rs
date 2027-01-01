use super::*;
use history::{History, Return, Seen};
/// The selected paths. Every change gives a new revision, so what is worked
/// out from a selection, such as its size, is worked out once.
#[derive(Default)]
pub struct Selection {
    paths: HashSet<PathBuf>,
    pub revision: u64,
}
impl From<HashSet<PathBuf>> for Selection {
    fn from(paths: HashSet<PathBuf>) -> Self {
        Self {
            paths,
            revision: revision(),
        }
    }
}
impl std::ops::Deref for Selection {
    type Target = HashSet<PathBuf>;
    fn deref(&self) -> &Self::Target {
        &self.paths
    }
}
impl std::ops::DerefMut for Selection {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.revision = revision();
        &mut self.paths
    }
}
fn revision() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Relaxed)
}
/// Facts about the selection, valid while neither it nor the rows change.
#[derive(Default)]
pub struct Picked {
    stamp: (u64, u64),
    pub drag: drag::Drag,
    pub bytes: u64,
    /// The number of items of each sort that `bytes` leaves out or includes.
    pub folders: usize,
    /// The same with archives, which open like one.
    ways: usize,
    /// How many of them `bytes` leaves out, which are folders nobody measured.
    pub unmeasured: usize,
    /// At least one selected folder size is a lower-bound estimate.
    pub estimated: bool,
    /// All of them are in the same folder.
    pub together: bool,
    /// Whether any selected item is inside an archive.
    pub has_packed: bool,
    /// Whether every selected item is inside an archive or is an archive file.
    pub all_extractable: bool,
}
#[derive(Default)]
pub struct Pane {
    pub query: String,
    pub find: search::Find,
    pub search_task: Option<Task<()>>,
    pub size_task: Option<Task<()>>,
    pub history: History,
    /// How it was here before, until the files are read.
    pub back: Option<Return>,
    pub rows: Arc<Vec<Entry>>,
    /// Tells one listing from another.
    pub revision: u64,
    pub picked: Picked,
    pub selected: Selection,
    /// Bring the selection into view once the rows are there.
    pub reveal: bool,
    pub cursor: Option<usize>,
    /// Where the cursor was if its file is gone, for the arrows to go on from.
    pub gap: Option<usize>,
    pub anchor: Option<usize>,
    pub scroll: UniformListScrollHandle,
    pub ticket: u64,
    pub loading: bool,
    pub columns: usize,
    pub opts: settings::Options,
    /// In place of what the folder has, if projects are on show.
    pub project_list: settings::ProjectList,
    pub changes: projects::ChangeLayout,
    /// The edge of one of the columns is being dragged.
    pub held: bool,
    /// How wide the names are meanwhile, or nothing if that follows the room.
    pub name: Option<f32>,
    /// How wide the names are on show, and what is empty after the last column.
    pub named: f32,
    pub spare: f32,
    /// How wide someone made the place of what a search finds.
    pub place: Option<f32>,
    pub hidden: listing::Hidden,
    pub watch: Option<platform::Cancellation>,
    /// Let go of when nobody waits for what is being read.
    pub leash: Option<archive::Leash>,
    pub expanded: HashSet<PathBuf>,
    pub sizes: settings::FolderSizes,
    pub width: f32,
    pub grid: files::Grid,
    /// The columns of the list, by field, and how wide they are.
    pub fields: Vec<(usize, f32)>,
    /// How wide the list is with all of them, which can be more than shows.
    pub whole: f32,
    /// How far it is scrolled to the side, and its titles with it.
    pub sideways: ScrollHandle,
    /// Goes up with every folder shown, for it to come in from its side.
    pub arrival: u64,
    pub heading: theme::Heading,
    /// The columns before and after the one with the keyboard.
    pub before: Vec<columns::Level>,
    pub after: Option<columns::Level>,
    pub after_watch: Option<platform::Cancellation>,
    pub after_leash: Option<archive::Leash>,
    /// Of the one with the keyboard, if it was entered from another.
    pub here_watch: Option<platform::Cancellation>,
    pub across: ScrollHandle,
    /// Why the folder can't be read, as the engine numbers it.
    pub error: Option<i32>,
    /// Only what changed since the last commit is on show.
    pub only: Option<projects::changed::Only>,
    /// Files that are hidden, if there are no others.
    pub unseen: usize,
    /// The cursor was last moved with the keyboard, so it should be seen.
    pub by_keys: bool,
    /// Cached result of `run::looks_like_project(&self.rows)`, keyed by `(revision, ptr)`.
    project_hint: std::cell::Cell<Option<(u64, usize, bool)>>,
}
impl Pane {
    pub fn new(path: PathBuf) -> Self {
        Self {
            arrival: revision(),
            history: History::at(path),
            columns: 1,
            ..Default::default()
        }
    }
    pub fn path(&self) -> &Path {
        &self.history.path
    }
    /// Other rows are on show, however they came to be.
    pub fn renew(&mut self) {
        self.revision = revision()
    }
    /// Whether the current rows look like a project, cached until rows change.
    pub fn looks_like_project(&self) -> bool {
        let key = (self.revision, Arc::as_ptr(&self.rows) as usize);
        if let Some((rev, ptr, yes)) = self.project_hint.get()
            && (rev, ptr) == key
        {
            return yes;
        }
        let yes = run::looks_like_project(&self.rows);
        self.project_hint.set(Some((key.0, key.1, yes)));
        yes
    }
    pub fn select(&mut self, i: usize, m: Modifiers) {
        let Some(e) = self.rows.get(i) else { return };
        if !m.platform {
            self.selected.clear()
        }
        if m.shift {
            let a = self.anchor.unwrap_or(i).min(self.rows.len() - 1);
            self.selected.extend(
                self.rows[a.min(i)..=a.max(i)]
                    .iter()
                    .map(|r| r.path.clone()),
            );
        } else {
            self.anchor = Some(i);
            if !self.selected.insert(e.path.clone()) {
                self.selected.remove(&e.path);
            }
        }
        self.cursor = Some(i);
        self.gap = None;
        self.scroll
            .scroll_to_item(i / self.columns, ScrollStrategy::Nearest);
    }
    fn stamp(&self) -> (u64, u64) {
        (self.selected.revision, self.revision)
    }
    /// Whether a folder is selected. Every menu and button asks in every frame.
    pub fn has_folder(&self) -> bool {
        if self.picked.stamp == self.stamp() {
            return self.picked.folders > 0;
        }
        self.chosen().any(|e| e.is_folder())
    }
    /// The same for all that opens in here.
    pub fn leads_on(&self) -> bool {
        if self.picked.stamp == self.stamp() {
            return self.picked.ways > 0;
        }
        let mut rows = self.rows.iter();
        rows.any(|e| archive::leads_in(e) && self.selected.contains(&e.path))
    }
    /// Whether all selected items are live in the same folder.
    /// Whether all that is selected is in one folder. Results of a search and
    /// what is open in a list need not be.
    pub fn is_together(&self) -> bool {
        if self.picked.stamp == self.stamp() {
            return self.picked.together;
        }
        let mut folders = self.selected.iter().map(|p| p.parent());
        let first = folders.next();
        folders.all(|f| Some(f) == first)
    }
    /// Whether any of what is selected is in an archive.
    pub fn has_packed(&self) -> bool {
        if self.picked.stamp == self.stamp() {
            return self.picked.has_packed;
        }
        self.selected.iter().any(|p| archive::is_inside(p))
    }
    /// Whether every selected item is inside an archive or is an archive file.
    pub fn all_extractable(&self) -> bool {
        if self.picked.stamp == self.stamp() {
            return self.picked.all_extractable;
        }
        self.selected
            .iter()
            .all(|p| archive::is_inside(p) || archive::is_file(p))
    }
    /// Called before drawing. A walk through the rows, but only after a change.
    pub fn pick(&mut self) {
        let stamp = self.stamp();
        if self.picked.stamp == stamp {
            return;
        }
        let mut p = Picked {
            stamp,
            together: true,
            all_extractable: true,
            ..Default::default()
        };
        let show_sizes = self.shows_sizes();
        let mut files = Vec::with_capacity(self.selected.len());
        for e in self.chosen() {
            p.folders += usize::from(e.is_folder());
            p.ways += usize::from(archive::leads_in(e));
            let inside = archive::is_inside(&e.path);
            p.has_packed |= inside;
            p.all_extractable &= inside || archive::is_archive(e);
            // A folder's own size without what is in it would only mislead.
            match e.size.filter(|_| !e.is_dir || show_sizes) {
                Some(size) => p.bytes += size,
                None => p.unmeasured += 1,
            }
            p.estimated |= e.is_dir && show_sizes && e.size_estimated;
            files.push((e.path.clone(), e.is_dir));
        }
        if files.len() < self.selected.len() {
            p.has_packed = self.selected.iter().any(|path| archive::is_inside(path));
            p.all_extractable = self
                .selected
                .iter()
                .all(|path| archive::is_inside(path) || archive::is_file(path));
        }
        if files.is_empty() {
            p.together = false;
        } else {
            let parent = files[0].0.parent();
            p.together = files.iter().all(|(p, _)| p.parent() == parent);
        }
        p.drag = drag::Drag::new(files);
        self.picked = p
    }
    /// How many lines are on show, which is how far a page goes.
    fn page(&self) -> usize {
        let state = self.scroll.0.borrow();
        let shown = state.base_handle.bounds().size.height;
        let all = state.last_item_size.map_or(px(0.), |s| s.contents.height);
        let lines = self.rows.len().div_ceil(self.columns.max(1)) as f32;
        ((lines * (shown / all.max(px(1.)))) as usize).max(2) - 1
    }
    /// The selection, in the order of the rows. Looking up ten thousand paths
    /// takes half a frame. Going through a folder with the arrow keys the one
    /// that is chosen is at the cursor, and behind the last there is no need
    /// to look.
    pub fn chosen(&self) -> impl Iterator<Item = &Entry> {
        let from = match self.cursor {
            Some(i) if self.selected.len() == 1 => i,
            _ => 0,
        };
        let (before, after) = self.rows.split_at(from.min(self.rows.len()));
        let rows = after.iter().chain(before);
        // A project that is open has two rows for one folder.
        let mut last = None;
        rows.filter(|e| self.selected.contains(&e.path))
            .filter(move |e| {
                !self.find.projects || last.replace(&e.path) != Some(&e.path)
            })
            .take(self.selected.len())
    }
    /// Whether the cursor is on the other row for the same folder: the title of
    /// a project, or its first place.
    pub fn is_other(&self, j: usize) -> bool {
        let Some(at) = self.cursor.filter(|_| self.find.projects && self.selected.len() == 1) else {
            return false;
        };
        at.abs_diff(j) == 1
            && at.max(j) < self.rows.len()
            && projects::is_first_place(&self.rows, at.max(j))
    }
    pub fn paths(&self) -> Vec<PathBuf> {
        self.chosen().map(|e| e.path.clone()).collect()
    }
}
pub fn replace_rows(p: &mut Pane, rows: Arc<Vec<Entry>>, cx: &mut Cx) {
    p.revision = revision();
    let old = std::mem::replace(&mut p.rows, rows);
    cx.background_executor()
        .spawn(async move { drop(old) })
        .detach();
}
impl Browser {
    pub fn go(&mut self, to: PathBuf, cx: &mut Cx) {
        let there = to.clone();
        if self.leaves_git(&to, cx, move |app, _, cx| app.go(there.clone(), cx)) {
            return;
        }
        let p = self.current();
        let from = p.path().to_owned();
        let seen = p.seen();
        p.fold();
        p.history.here = Some(seen);
        let same = to == from;
        let heading = if same {
            theme::Heading::Elsewhere
        } else if to.starts_with(&from) {
            theme::Heading::Inward
        } else if from.starts_with(&to) {
            theme::Heading::Outward
        } else {
            theme::Heading::Elsewhere
        };
        p.history.visit(to);
        self.arrive(from, heading, !same, None, cx)
    }
    /// `seen` is how it was here before, for going back to that.
    fn arrive(
        &mut self,
        from: PathBuf,
        heading: theme::Heading,
        new: bool,
        seen: Option<Arc<Seen>>,
        cx: &mut Cx,
    ) {
        self.message = None;
        self.rename_after = None;
        if matches!(
            self.panel,
            "Find" | "Rename" | "Go to Folder" | beside::PANEL
        ) {
            self.panel = ""
        }
        let p = &mut self.panes[self.active];
        p.back = None;
        p.query.clear();
        p.find = Default::default();
        p.search_task = None;
        p.heading = heading;
        p.arrival = revision();
        replace_rows(p, Arc::default(), cx);
        // Going out leaves the folder one comes from chosen.
        let inside = from.strip_prefix(p.path()).ok();
        let first = inside.and_then(|rest| rest.components().next());
        p.selected = first
            .map(|name| p.path().join(name))
            .into_iter()
            .collect::<HashSet<_>>()
            .into();
        p.reveal = true;
        p.cursor = None;
        p.gap = None;
        p.anchor = None;
        p.scroll = Default::default();
        p.across = Default::default();
        p.sideways = Default::default();
        p.name = None;
        p.place = None;
        p.error = None;
        p.unseen = 0;
        p.expanded.clear();
        let path = p.path().to_owned();
        if let Some(seen) = seen {
            p.come_back(seen, self.settings.get(&path).mode)
        }
        if new && !p.find.projects {
            self.settings.layout.visit(&path);
            settings::record_access(std::slice::from_ref(&path));
        }
        self.settings.last = Some(path);
        self.save(cx);
        self.persist(cx);
        self.load(self.active, cx);
    }
    fn step(&mut self, forward: bool, cx: &mut Cx) {
        self.step_by(forward, 1, cx)
    }
    pub fn step_by(&mut self, forward: bool, steps: usize, cx: &mut Cx) {
        let p = self.current();
        if !p.history.can(forward) {
            return;
        }
        let from = p.path().to_owned();
        let seen = p.seen();
        p.fold();
        p.history.here = Some(seen);
        for _ in 0..steps {
            p.history.step(forward);
        }
        let heading = if forward {
            theme::Heading::Inward
        } else {
            theme::Heading::Outward
        };
        let seen = self.current().history.here.take();
        self.arrive(from, heading, true, seen, cx)
    }
    pub fn run(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) {
        // Menus say when something asks for more; here it is one command.
        let cmd = match cmd {
            "View Options for This Folder…" => "View Options",
            "Open Selection" => "Open",
            cmd => cmd.strip_suffix('…').unwrap_or(cmd),
        };
        #[cfg(feature = "snapshots")]
        if snap::leaves(cmd) {
            return;
        }
        if self.is_about_git() {
            return self.run_in_git(cmd, w, cx);
        }
        if self.page == Some(menubar_panel::PAGE) {
            return self.run_in_bar(cmd, w, cx);
        }
        if self.page.is_some() {
            return self.run_in_settings(cmd, w, cx);
        }
        // Letters are for finding a file. Once something is done with it the
        // next ones are for another.
        if !matches!(cmd, "Select All" | "Quick Look") {
            self.end_typing()
        }
        // As with a click somewhere else, the name typed so far counts.
        if self.panel == "Rename" && menu::goes_on(cmd) {
            self.leave_field(w, cx)
        }
        if self.panel == "Confirm" && !menu::leaves(cmd) {
            // Until a question is answered nothing else happens.
            match cmd {
                "Keep Both" | "Merge" | "Replace" | "Skip" | "Delete Permanently" => {
                    self.answer(cmd, cx);
                    w.focus(&self.focus, cx)
                }
                "Cancel" | "Dismiss" => self.dismiss(w, cx),
                _ => {}
            }
            return cx.notify();
        }
        if self.panel == "Sidebar Name" && matches!(cmd, "Dismiss" | "Ask to Reset") {
            self.accept_name(true, w, cx);
        }
        if self.update_command(cmd, w, cx)
            || self.routine_command(cmd, w, cx)
            || self.project_action(cmd, w, cx)
            || self.customize(cmd, w, cx)
            || self.search_command(cmd, cx)
            || self.workspace_action(cmd, w, cx)
            || self.pane_action(cmd, w, cx)
            || self.run_action(cmd, w, cx)
        {
            return;
        }
        if self.theme_command(cmd, cx) {
            return;
        }
        let p = self.pane();
        match cmd {
            "Home" => self.go(home(), cx),
            "Applications" => self.go("/Applications".into(), cx),
            "Desktop" | "Documents" | "Downloads" => self.go(home().join(cmd), cx),
            "Minimize" => w.minimize_window(),
            "Zoom" => w.zoom_window(),
            "Hide Found" => cx.hide(),
            "Hide Others" => cx.hide_other_apps(),
            "Show All" => cx.unhide_other_apps(),
            "About Found" => cx.defer(|cx| Browser::open_settings(settings::about::PAGE, cx)),
            "Back" if p.find.projects => {
                self.leave_field(w, cx);
                self.end_search(cx);
            }
            "Back" => self.step(false, cx),
            "Forward" => self.step(true, cx),
            // In columns that is the one before.
            "Enclosing Folder" if !p.before.is_empty() => self.across(false, cx),
            "Enclosing Folder" => {
                if let Some(parent) = p.path().parent() {
                    self.go(parent.to_owned(), cx)
                }
            }
            "Open" => self.open(false, cx),
            // Columns of folders have nothing in common to choose from.
            "Select All" if let Some(hits) = self.typed_paths() => {
                self.end_typing();
                self.current().selected = hits.into()
            }
            "Select All" => {
                self.current().selected = p
                    .rows
                    .iter()
                    .map(|e| e.path.clone())
                    .collect::<HashSet<_>>()
                    .into();
                self.follow(cx);
            }
            "Toggle Sidebar" => {
                self.toggle_sidebar(w);
                self.persist(cx)
            }
            "Quit Found" => menu::quit(cx),
            "Settings" => cx.defer(|cx| Browser::open_settings("General", cx)),
            "View Options" => self.panel = if self.panel == cmd { "" } else { cmd },
            "Accept" => self.accept(w, cx),
            "Dismiss" => self.dismiss(w, cx),
            _ => self.file_action(cmd, w, cx),
        }
        cx.notify();
    }
    pub fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let k = &e.keystroke;
        let m = k.modifiers;
        let key = k.key.as_str();
        if key == "escape" && self.put_back(w, cx) {
            return;
        }
        if self.page == Some(intro::PAGE) {
            return self.intro_key(k, w, cx);
        }
        if self.is_about_git() {
            return self.git_key(k, w, cx);
        }
        if self.page == Some(menubar_panel::PAGE) {
            return self.bar_key(k, w, cx);
        }
        if self.page.is_some() {
            if self.routine_key(k, w, cx) {
                return;
            }
            if self.theme_prompt_open() {
                match key {
                    "enter" if !m.modified() => self.accept_theme(w, cx),
                    "escape" => self.dismiss(w, cx),
                    _ => {}
                }
                return;
            }
            if !self.panel.is_empty() {
                if !self.customize_key(k, w, cx) {
                    self.panel_key(k, w, cx);
                }
                return;
            }
            if self.slider_key(k, cx) || self.picker_key(k, cx) {
                return;
            }
            if self.page == Some("Sidebar") {
                self.customize_key(k, w, cx);
            } else if self.page == Some("Shortcuts")
                && key == "escape"
                && !m.modified()
                && self.input.focus_handle(cx).is_focused(w)
            {
                if !self.input.read(cx).content.is_empty() {
                    self.input.update(cx, |input, cx| {
                        input.set(String::new(), 0, w, cx);
                    });
                } else {
                    w.focus(&self.focus, cx);
                }
                cx.notify();
            }
            return;
        }
        if matches!(self.panel, "Find" | "Command Palette") {
            return self.search_key(k, w, cx);
        }
        if self.panel == beside::PANEL {
            return self.beside_key(k, w, cx);
        }
        if !self.panel.is_empty() {
            return self.panel_key(k, w, cx);
        }
        if self.slider_key(k, cx) {
            return;
        }
        if self.editing_text(w, cx).is_some() {
            return;
        }
        if key == "escape" && self.forget_marks(cx) {
            return;
        }
        if key == "escape" && self.has_history_overlay(self.active) && self.restore_history(self.active) {
            return cx.notify();
        }
        if key == "escape" && self.close_github(self.active, cx) {
            return;
        }
        if key == "escape" && self.close_map_wing(self.active) {
            return cx.notify();
        }
        if key == "escape" && self.pane().searching() {
            return self.end_search(cx);
        }
        if self.is_typing() && !m.modified() {
            match key {
                "escape" => {
                    self.end_typing();
                    return cx.notify();
                }
                "backspace" => return self.type_name(None, cx),
                "space" if self.wants_space() => return self.type_name(Some(" "), cx),
                _ => {}
            }
        }
        // With a command key these are in the menus.
        let cmd = match key {
            _ if self.result_key(k).is_some() => self.result_key(k).unwrap_or_default(),
            "tab" if !m.modified() => "Switch Pane",
            "enter" if !m.modified() => "Rename",
            "space" if !m.modified() => "Quick Look",
            _ if m.platform || m.control => return,
            _ => "",
        };
        if !cmd.is_empty() {
            if self.enabled(cmd) {
                self.run(cmd, w, cx)
            } else {
                self.refuse(cmd, cx);
            }
            return;
        }
        let p = self.pane();
        let last = p.rows.len().saturating_sub(1);
        // What took the place of a file that is gone is the next one down.
        let gap = p.gap.unwrap_or(0);
        let j = p.cursor.unwrap_or(gap);
        let i = match key {
            "up" => j.saturating_sub(p.columns),
            "down" => p.cursor.map_or(gap, |j| j + p.columns),
            "right" if p.opts.mode == 0 => p.cursor.map_or(gap, |j| j + 1),
            "left" if p.opts.mode == 0 => j.saturating_sub(1),
            "right" | "left" if p.opts.mode == 1 => {
                let Some(j) = p.cursor else { return };
                let Some(e) = p.rows.get(j) else { return };
                let first = p.find.projects && projects::is_first_place(&p.rows, j);
                if !first && p.expanded.contains(&e.path) == (key == "left") {
                    return self.expand(self.active, j, cx);
                }
                // From inside a folder that is open, out to the folder.
                let project = p.find.projects.then(|| self.projects.index.project_row(&e.path));
                let project = project.flatten().filter(|row| first || row.linked);
                let above = match &project {
                    Some(row) => Some(row.main.as_path()),
                    None => e.path.parent(),
                };
                match p.rows.iter().position(|r| Some(r.path.as_path()) == above) {
                    Some(i) if key == "left" => i,
                    _ => return,
                }
            }
            "right" | "left" => return self.across(key == "right", cx),
            "home" => 0,
            "end" => last,
            "pageup" => j.saturating_sub(p.page() * p.columns),
            "pagedown" => j + p.page() * p.columns,
            "escape" => {
                self.current().selected.clear();
                self.follow(cx);
                cx.notify();
                return;
            }
            _ => {
                let Some(ch) = k.key_char.as_ref() else {
                    return;
                };
                // Anything else that has no letter has no file either.
                if ch.chars().any(char::is_control) {
                    return;
                }
                let letter = ch.clone();
                return self.type_name(Some(&letter), cx);
            }
        };
        self.end_typing();
        self.current().select(i.min(last), m);
        self.current().by_keys = true;
        self.follow(cx);
        cx.notify();
    }
}
