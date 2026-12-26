use super::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct History {
    pub path: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
}
impl History {
    fn visit(&mut self, to: PathBuf) {
        if to != self.path {
            self.back.push(std::mem::replace(&mut self.path, to));
            self.forward.clear();
        }
    }
    fn step(&mut self, forward: bool) -> bool {
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        let Some(path) = from.pop() else { return false };
        to.push(std::mem::replace(&mut self.path, path));
        true
    }
}
#[derive(Default)]
pub struct Pane {
    pub history: History,
    pub rows: Arc<Vec<Entry>>,
    pub drag: Option<drag::Drag>,
    pub selected: HashSet<PathBuf>,
    pub cursor: Option<usize>,
    pub anchor: Option<usize>,
    pub scroll: UniformListScrollHandle,
    pub ticket: u64,
    pub loading: bool,
    pub columns: usize,
    pub opts: settings::Options,
    pub watch: Option<platform::Cancellation>,
    pub expanded: HashSet<PathBuf>,
    pub sizes: bool,
    pub cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub child: Arc<Vec<Entry>>,
    pub error: String,
}
impl Pane {
    pub fn new(path: PathBuf) -> Self {
        Self {
            history: History {
                path,
                ..Default::default()
            },
            columns: 1,
            ..Default::default()
        }
    }
    pub fn path(&self) -> &Path {
        &self.history.path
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
        self.scroll
            .scroll_to_item(i / self.columns, ScrollStrategy::Nearest);
    }
    pub fn paths(&self) -> Vec<PathBuf> {
        self.rows
            .iter()
            .filter(|e| self.selected.contains(&e.path))
            .map(|e| e.path.clone())
            .collect()
    }
}
pub fn replace_rows(p: &mut Pane, rows: Arc<Vec<Entry>>, cx: &mut Cx) {
    let old = std::mem::replace(&mut p.rows, rows);
    cx.background_executor()
        .spawn(async move { drop(old) })
        .detach();
}
impl Browser {
    pub fn go(&mut self, to: PathBuf, cx: &mut Cx) {
        let p = self.current();
        let prev = p.path().to_owned();
        p.history.visit(to);
        self.arrive(prev, cx);
    }
    fn arrive(&mut self, prev: PathBuf, cx: &mut Cx) {
        self.message.clear();
        let p = self.current();
        replace_rows(p, Arc::default(), cx);
        p.selected = HashSet::from([prev]);
        p.cursor = None;
        p.anchor = None;
        p.scroll = Default::default();
        p.error.clear();
        p.expanded.clear();
        p.child = Default::default();
        self.load(self.active, cx);
    }
    fn step(&mut self, forward: bool, cx: &mut Cx) {
        let prev = self.pane().path().to_owned();
        if self.current().history.step(forward) {
            self.arrive(prev, cx)
        }
    }
    fn open(&mut self, cx: &mut Cx) {
        let p = self.pane();
        let paths = p.paths();
        if paths.len() == 1 && p.rows.iter().any(|r| r.path == paths[0] && r.is_folder()) {
            self.go(paths[0].clone(), cx)
        } else {
            for path in paths {
                platform::open(path)
            }
        }
    }
    pub fn run(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) {
        if matches!(self.panel, "Actions" | "Tags") {
            self.panel = ""
        }
        if self.panel == "Confirm"
            && !matches!(
                cmd,
                "Keep Both"
                    | "Merge"
                    | "Replace"
                    | "Skip"
                    | "Delete Permanently"
                    | "Cancel"
                    | "Dismiss"
            )
        {
            return;
        }
        let p = self.pane();
        match cmd {
            "Back" => self.step(false, cx),
            "Forward" => self.step(true, cx),
            "Enclosing Folder" => {
                if let Some(parent) = p.path().parent() {
                    self.go(parent.to_owned(), cx)
                }
            }
            "Open" => self.open(cx),
            "Reload" => self.load(self.active, cx),
            "Select All" => {
                self.current().selected = p.rows.iter().map(|e| e.path.clone()).collect()
            }
            "Toggle Sidebar" => self.sidebar = !self.sidebar,
            "New Window" => launch(p.path().to_owned(), cx),
            "Close" => w.remove_window(),
            "Quit Found" => cx.quit(),
            "Settings" => self.panel = "General",
            "View Options" | "General" | "Views" | "Files" => self.panel = cmd,
            "Dismiss" => self.dismiss(w, cx),
            _ => self.file_action(cmd, w, cx),
        }
        cx.notify();
    }
    pub fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let k = &e.keystroke;
        let m = k.modifiers;
        let key = k.key.as_str();
        if !self.panel.is_empty() {
            self.panel_key(k, w, cx);
            return;
        }
        if !m.platform
            && (key == "enter" || key == "space" && self.typing.0.elapsed().as_secs() > 0)
        {
            self.run(
                if key == "enter" {
                    "Rename"
                } else {
                    "Quick Look"
                },
                w,
                cx,
            );
            return;
        }
        if m.platform {
            let cmd = match key {
                "n" if m.shift => "New Folder",
                "n" if m.alt => "New File",
                "t" if m.alt => "Open in Terminal",
                "x" => "Cut",
                "c" if m.alt => "Copy Path",
                "c" => "Copy",
                "v" if m.alt => "Move Item Here",
                "v" => "Paste",
                "backspace" if m.shift => "Empty Trash",
                "backspace" if m.alt => "Delete Immediately",
                "backspace" => "Move to Trash",
                "z" if m.shift => "Redo",
                "z" => "Undo",
                "d" => "Duplicate",
                "y" => "Quick Look",
                "g" if m.shift => "Go to Folder",
                "1" => "as Icons",
                "2" => "as List",
                "3" => "as Columns",
                "+" | "=" => "Larger Icons",
                "-" => "Smaller Icons",
                "." if m.shift => "Show Hidden Files",
                "," => "Settings",
                "j" => "View Options",
                "q" => "Quit Found",
                "w" => "Close",
                "n" => "New Window",
                "a" => "Select All",
                "o" | "down" => "Open",
                "up" => "Enclosing Folder",
                "[" | "left" => "Back",
                "]" | "right" => "Forward",
                "r" => "Reload",
                "s" if m.control => "Toggle Sidebar",
                _ => return,
            };
            self.run(cmd, w, cx);
            return;
        }
        let p = self.pane();
        let last = p.rows.len().saturating_sub(1);
        let j = p.cursor.unwrap_or(0);
        let i = match key {
            "up" => j.saturating_sub(p.columns),
            "down" => p.cursor.map_or(0, |j| j + p.columns),
            "right" if p.opts.mode == 0 => j + 1,
            "left" if p.opts.mode == 0 => j.saturating_sub(1),
            "right" | "left" if p.opts.mode == 1 => {
                if let Some(e) = p.rows.get(j)
                    && p.expanded.contains(&e.path) == (key == "left")
                {
                    self.expand(self.active, j, cx)
                }
                return;
            }
            "right" | "left" => {
                self.run(
                    if key == "left" {
                        "Enclosing Folder"
                    } else {
                        "Open"
                    },
                    w,
                    cx,
                );
                return;
            }
            "home" => 0,
            "end" => last,
            "pageup" => j.saturating_sub(18 * p.columns),
            "pagedown" => j + 18 * p.columns,
            "escape" => {
                self.current().selected.clear();
                cx.notify();
                return;
            }
            _ => {
                let Some(ch) = k.key_char.as_ref() else {
                    return;
                };
                if self.typing.0.elapsed().as_secs() > 0 {
                    self.typing.1.clear()
                }
                self.typing.0 = Instant::now();
                self.typing.1.push_str(&ch.to_lowercase());
                let Some(i) = self
                    .pane()
                    .rows
                    .iter()
                    .position(|r| r.name.to_lowercase().starts_with(&self.typing.1))
                else {
                    return;
                };
                i
            }
        };
        self.current().select(i.min(last), m);
        self.follow(cx);
        cx.notify();
    }
}
