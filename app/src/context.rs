//! What a right click offers. The menus themselves are the system's; each line
//! carries what it does, and does it once the menu has closed.
use super::*;
use locale::trf;
use platform::{Line, Mark, tags};

type Act = Box<dyn FnOnce(&mut Browser, &mut Window, &mut Cx)>;
#[derive(Default)]
pub struct Choices {
    lines: Vec<Line>,
    acts: Vec<Act>,
}
impl Choices {
    pub fn add(
        &mut self,
        title: impl Into<String>,
        act: impl FnOnce(&mut Browser, &mut Window, &mut Cx) + 'static,
    ) -> &mut Self {
        self.line(title.into(), true, Some(false), None, act)
    }
    pub fn line(
        &mut self,
        title: String,
        enabled: bool,
        on: Option<bool>,
        mark: Option<Mark>,
        act: impl FnOnce(&mut Browser, &mut Window, &mut Cx) + 'static,
    ) -> &mut Self {
        let id = self.acts.len();
        self.acts.push(Box::new(act));
        self.lines.push(Line::Pick {
            title,
            id,
            enabled,
            on,
            mark,
        });
        self
    }
    /// A command as the menu bar has it: dimmed and checked by the same rules.
    pub fn command(&mut self, app: &Browser, cmd: &'static str) -> &mut Self {
        self.named(app, tr(cmd), cmd)
    }
    pub fn named(&mut self, app: &Browser, title: String, cmd: &'static str) -> &mut Self {
        let (enabled, on) = (app.enabled(cmd), app.is_on(cmd));
        self.line(title, enabled, Some(on), None, move |app, w, cx| {
            app.run(cmd, w, cx)
        })
    }
    pub fn commands(&mut self, app: &Browser, all: &[&'static str]) -> &mut Self {
        for cmd in all {
            self.command(app, cmd);
        }
        self
    }
    /// A line between groups, never first, last or twice in a row.
    pub fn rule(&mut self) -> &mut Self {
        if !matches!(self.lines.last(), None | Some(Line::Rule)) {
            self.lines.push(Line::Rule)
        }
        self
    }
    pub fn share(&mut self, files: Vec<PathBuf>) -> &mut Self {
        self.lines.push(Line::Share(files));
        self
    }
    pub fn sub(&mut self, title: String, fill: impl FnOnce(&mut Self)) -> &mut Self {
        let outside = std::mem::take(&mut self.lines);
        fill(self);
        let inside = std::mem::replace(&mut self.lines, outside);
        if !inside.is_empty() {
            self.lines.push(Line::Sub(title, inside))
        }
        self
    }
    /// The menu alone, when all there is to choose is in one submenu.
    pub fn open_inside(mut self, w: &Window, cx: &mut Cx) {
        if let [Line::Sub(..)] = &*self.lines
            && let Some(Line::Sub(_, inside)) = self.lines.pop()
        {
            self.lines = inside
        }
        self.open(w, cx)
    }
    pub fn open(mut self, w: &Window, cx: &mut Cx) {
        if matches!(self.lines.last(), Some(Line::Rule)) {
            self.lines.pop();
        }
        let answer = platform::popup(self.lines);
        let mut acts = self.acts;
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(id) = answer.recv().await
                && id < acts.len()
            {
                let act = acts.swap_remove(id);
                this.update_in(cx, |app, w, cx| {
                    act(app, w, cx);
                    cx.notify()
                })
                .ok();
            }
        })
        .detach()
    }
}

pub const SORT: [&str; 7] = [
    "Name",
    "Kind",
    "Date Modified",
    "Date Created",
    "Recently Opened",
    "Most Opened",
    "Size",
];

/// The same for projects, after their own order.
pub const SORT_PROJECTS: [&str; 10] = [
    "Name",
    "Branch",
    "Changes",
    "Location",
    "Size",
    "Kind",
    "Date Modified",
    "Date Created",
    "Recently Opened",
    "Most Opened",
];

impl Browser {
    pub fn sort_lines(&self, m: &mut Choices) {
        if self.lists_projects() {
            m.command(self, settings::PROJECT_ORDER).rule();
            m.commands(self, &SORT_PROJECTS);
        } else {
            m.commands(self, &SORT)
                .rule()
                .command(self, "Folders First");
        }
    }
    pub fn paste_title(&self) -> String {
        match (self.clip.files, self.clip.cut) {
            (0, _) => tr("Paste"),
            (n, true) => trf("Move %@ Here", &[&locale::count(n)]),
            (n, false) => trf("Paste %@", &[&locale::count(n)]),
        }
    }
    /// The menu of an empty place in a folder.
    pub fn folder_menu(&mut self, w: &Window, cx: &mut Cx) {
        self.check_clip(cx);
        let mut m = Choices::default();
        if archive::covers(self.pane().path()) {
            m.named(self, self.extract_title(), "Extract Here");
            m.command(self, "Extract To…").rule();
        }
        m.commands(self, &["New Folder", "New File"]).rule();
        m.named(self, self.paste_title(), "Paste").rule();
        if self.clip.text {
            m.command(self, "Go to Copied Path");
        }
        m.commands(self, &["Copy Path", "Open in Terminal"]).rule();
        if !self.pane().find.projects && self.in_repo() {
            m.sub(tr("Git"), |m| {
                m.commands(
                    self,
                    &[
                        projects::changed::ONLY,
                        "Git Changes",
                        "Git History",
                        "New Worktree…",
                        "Switch Branch…",
                        "Copy Relative Path",
                        "Open in Editor",
                        "Open Remote",
                    ],
                );
            });
        } else {
            m.command(self, "Initialize Repository…");
        }
        m.sub(tr("Project"), |m| self.run_lines(m, cx));
        m.sub(tr("Sort By"), |m| self.sort_lines(m));
        if self.lists_projects() {
            m.named(self, tr("View Options"), "View Options for This Folder…");
        } else {
            m.command(self, "View Options for This Folder…");
        }
        m.open(w, cx)
    }
    /// The menu of what is selected. Which apps can open it is asked first,
    /// away from the main thread, as that reads the file.
    pub fn file_menu(&mut self, w: &Window, cx: &mut Cx) {
        self.check_clip(cx);
        let p = self.pane();
        let paths = p.paths();
        let Some(first) = paths.first().cloned() else {
            return self.folder_menu(w, cx);
        };
        let folders = p.picked_folders();
        if folders > 0 {
            return self.show_file_menu(paths, folders, vec![], w, cx);
        }
        let ticket = p.ticket;
        let sel_rev = p.selected.revision;
        let task = cx.background_executor().spawn(async move {
            if archive::is_within(&first) {
                platform::apps_for_type(platform::extension(&name(&first)))
            } else {
                platform::apps_for(&first)
            }
        });
        cx.spawn_in(w, async move |this, cx| {
            let apps = task.await;
            this.update_in(cx, |app, w, cx| {
                let p = app.pane();
                if p.ticket == ticket && p.selected.revision == sel_rev && app.panel.is_empty() {
                    app.show_file_menu(paths, folders, apps, w, cx)
                }
            })
            .ok();
        })
        .detach()
    }
    fn show_file_menu(
        &mut self,
        paths: Vec<PathBuf>,
        folders: usize,
        apps: Vec<PathBuf>,
        w: &Window,
        cx: &mut Cx,
    ) {
        let mut m = Choices::default();
        m.command(self, "Open");
        if self.pane().leads_on() {
            m.command(self, "Open in New Tab");
        }
        let archives = self.can_extract();
        if folders == 0 {
            if archives && !archive::covers(self.pane().path()) {
                m.command(self, "Open in Default App");
            }
            m.sub(tr("Open With"), |m| {
                for (i, path) in apps.into_iter().enumerate() {
                    let title = name(&path);
                    let title = title.strip_suffix(".app").unwrap_or(&title);
                    let title = if i == 0 {
                        trf("%@ (default)", &[&title])
                    } else {
                        title.to_owned()
                    };
                    let files = paths.clone();
                    let mark = Some(Mark::App(path.clone()));
                    m.line(title, true, Some(false), mark, move |app, _, cx| {
                        if files.iter().any(|p| archive::is_inside(p)) {
                            let open =
                                |_: &mut Self, files, _: &mut Cx| platform::open_with(path, files);
                            return app.take_out(files, u64::MAX, cx, open);
                        }
                        settings::record_access(&files);
                        platform::open_with(path, files)
                    });
                }
            });
        }
        if self.pane().find.projects && paths.len() == 1 {
            m.sub(tr("Git"), |m| self.tree_choices(m, &paths[0]));
        }
        if self.pane().searching() {
            m.command(self, "Show in Its Folder");
        }
        if archives {
            m.rule().named(self, self.extract_title(), "Extract Here");
            m.command(self, "Extract To…");
        }
        let packed = self.is_sealed("Rename");
        if packed {
            m.rule()
                .commands(self, &["Quick Look", "Copy", "Copy Path"])
                .rule();
            if self.panes.len() == 2 {
                m.command(self, "Copy to Other Pane");
                if self.enabled("Open in Other Pane") {
                    m.command(self, "Open in Other Pane");
                }
            }
            // All the rest would change it, or give others what they can't read.
            return m.open(w, cx);
        }
        m.rule().command(self, "Move to Trash").rule();
        m.commands(self, &["Rename", "Duplicate", "Compress", "Quick Look"]);
        m.sub(tr("Tags"), |m| self.tag_lines(m));
        m.rule().commands(self, &["Cut", "Copy"]);
        if self.clip.files > 0 && folders == 1 && paths.len() == 1 {
            let into = trf("Paste into “%@”", &[&name(&paths[0])]);
            m.add(into, |app, w, cx| app.run("Paste Into", w, cx));
        }
        m.commands(self, &["Copy Path", "Add to Shelf"]).rule();
        if self.panes.len() == 2 {
            m.commands(self, &["Copy to Other Pane", "Move to Other Pane"]);
            if self.enabled("Open in Other Pane") {
                m.command(self, "Open in Other Pane");
            }
            m.rule();
        }
        if folders == 1 && paths.len() == 1 {
            m.sub(tr("Project"), |m| self.run_lines(m, cx));
        }
        if folders > 0 {
            m.command(self, "Add to Sidebar");
        }
        if !self.pane().find.projects && self.in_repo() {
            m.sub(tr("Git"), |m| {
                m.commands(
                    self,
                    &[
                        "Copy Relative Path",
                        "Stage Selection",
                        "Unstage Selection",
                        "Git Changes",
                    ],
                );
            });
        }
        m.share(paths);
        m.open(w, cx)
    }
    pub fn tag_lines(&self, m: &mut Choices) {
        for id in tags::ORDER {
            let cmd = tags::NAMES[id];
            let mark = Some(Mark::Dot(tags::COLORS[id]));
            let (enabled, on) = (self.enabled(cmd), self.is_on(cmd));
            m.line(tr(cmd), enabled, Some(on), mark, move |app, w, cx| {
                app.run(cmd, w, cx)
            });
        }
        m.rule().command(self, tags::NAMES[0]);
    }
    /// The menu of one step of the path, or of the rest of its bar.
    pub fn path_menu(&mut self, i: usize, path: PathBuf, w: &Window, cx: &mut Cx) {
        self.check_clip(cx);
        let mut m = Choices::default();
        m.add(tr("Edit Path"), move |app, w, cx| {
            app.activate(i, cx);
            app.run("Go to Folder…", w, cx)
        });
        if self.clip.text {
            m.add(tr("Go to Copied Path"), move |app, w, cx| {
                app.activate(i, cx);
                app.run("Go to Copied Path", w, cx)
            });
        }
        m.rule();
        let to = path.clone();
        m.add(tr("Open in New Tab"), move |app, _, cx| app.new_tab(to, cx));
        let text = path.display().to_string();
        m.add(tr("Copy Path"), move |app, _, cx| app.copy_text(text, cx));
        if self.clip.files > 0 && !archive::covers(&path) {
            m.add(
                trf("Paste into “%@”", &[&name(&path)]),
                move |app, _, cx| app.paste_into(path, cx),
            );
        }
        m.open(w, cx)
    }
}
