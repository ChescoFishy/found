//! What is remembered: how folders are shown, all of them or one, and how
//! Found itself behaves. Kept apart from the Swift app's settings.
use super::*;
use serde::{Deserialize, Serialize};

mod form;
mod pages;
pub use form::*;
pub const MODES: [&str; 3] = ["as Icons", "as List", "as Columns"];
pub const FIELDS: [&str; 5] = ["Name", "Date Modified", "Date Created", "Size", "Kind"];
/// The sizes the keys and the pinch stop at.
const STEPS: [f32; 7] = [40., 56., 72., 96., 128., 160., 200.];
/// From how far along the slider is.
pub fn size_at(part: f32) -> f32 {
    (40. + 160. * part.clamp(0., 1.)).round()
}
/// A column of the list. Its field is a place in `FIELDS`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub field: usize,
    pub width: f32,
    pub on: bool,
}
pub fn narrowest(field: usize) -> f32 {
    if matches!(field, 1 | 2) { 130. } else { 60. }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Options {
    pub mode: usize,
    pub sort: (usize, bool),
    pub first: bool,
    pub hidden: bool,
    pub size: f32,
    pub columns: [Column; 4],
}
impl Default for Options {
    fn default() -> Self {
        Self {
            mode: 1,
            sort: (0, true),
            first: true,
            hidden: false,
            size: 72.,
            columns: [
                (1, 160., true),
                (2, 160., false),
                (3, 80., true),
                (4, 140., true),
            ]
            .map(|(field, width, on)| Column { field, width, on }),
        }
    }
}
impl Options {
    pub fn toggle(&mut self, field: usize) {
        for c in &mut self.columns {
            if c.field == field {
                c.on = !c.on
            }
        }
    }
    /// What decides the order of the rows.
    pub fn by(self) -> ((usize, bool), bool) {
        (self.sort, self.first)
    }
    pub fn order(self) -> Order {
        Order {
            by: [
                SortBy::Name,
                SortBy::Modified,
                SortBy::Created,
                SortBy::Size,
                SortBy::Kind,
            ][self.sort.0],
            ascending: self.sort.1,
            folders_first: self.first,
        }
    }
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Patch {
    mode: Option<usize>,
    sort: Option<(usize, bool)>,
    first: Option<bool>,
    hidden: Option<bool>,
    size: Option<f32>,
    columns: Option<[Column; 4]>,
    inside: bool,
    reset: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: usize,
    pub layout: customize::Layout,
    pub no_restore: bool,
    pub hide_tabs: bool,
    pub fresh_tabs: bool,
    pub start: Option<PathBuf>,
    pub last: Option<PathBuf>,
    pub base: Options,
    folders: HashMap<PathBuf, Patch>,
    /// To find the folders in here again when another app moves them.
    pub known: HashMap<PathBuf, platform::identity::Identity>,
    pub everywhere: bool,
    pub density: i8,
    pub dates: usize,
    pub hide_extensions: bool,
    pub sizes: bool,
    pub still: bool,
    /// How wide the sidebar is.
    pub side_width: f32,
}
impl Global for Settings {}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: 0,
            layout: Default::default(),
            no_restore: false,
            hide_tabs: false,
            fresh_tabs: false,
            start: None,
            last: None,
            base: Default::default(),
            folders: Default::default(),
            known: Default::default(),
            everywhere: false,
            density: 0,
            dates: 0,
            hide_extensions: false,
            sizes: false,
            still: false,
            side_width: 210.,
        }
    }
}
/// Where the view of a folder comes from.
#[derive(Clone, PartialEq)]
pub enum Source {
    Global,
    Own,
    Enclosing(PathBuf),
}
impl Source {
    pub fn words(&self) -> String {
        match self {
            Self::Global => tr("Follows the global settings"),
            Self::Own => tr("Has its own settings"),
            Self::Enclosing(p) => locale::trf("Follows the settings of “%@”", &[&paths::shown(p)]),
        }
    }
}
/// The part of the settings that undo gives back: how folders are shown.
#[derive(Clone)]
pub struct Views {
    base: Options,
    folders: HashMap<PathBuf, Patch>,
}
impl Views {
    pub fn moved(&mut self, from: &Path, to: &Path) {
        relocate(&mut self.folders, from, to)
    }
}
fn relocate(folders: &mut HashMap<PathBuf, Patch>, from: &Path, to: &Path) {
    let inside: Vec<_> = folders
        .keys()
        .filter(|p| p.starts_with(from))
        .cloned()
        .collect();
    for old in inside {
        let rest = old.strip_prefix(from).unwrap();
        // Joining nothing would add a slash at the end.
        let new = if rest.as_os_str().is_empty() {
            to.to_owned()
        } else {
            to.join(rest)
        };
        if let Some(p) = folders.remove(&old) {
            folders.entry(new).or_insert(p);
        }
    }
}
impl Settings {
    /// Where a window begins that no other one leads to.
    pub fn first_folder(&self) -> PathBuf {
        let folder = self.start.clone().or_else(|| self.last.clone());
        folder.unwrap_or_else(home)
    }
    fn inherited(&self, path: &Path, own: bool) -> Options {
        let mut o = self.base;
        for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
            let Some(p) = self.folders.get(ancestor) else {
                continue;
            };
            if p.reset {
                o = self.base
            }
            if if ancestor == path { own } else { p.inside } {
                o.mode = p.mode.unwrap_or(o.mode);
                o.sort = p.sort.unwrap_or(o.sort);
                o.first = p.first.unwrap_or(o.first);
                o.hidden = p.hidden.unwrap_or(o.hidden);
                o.size = p.size.unwrap_or(o.size);
                o.columns = p.columns.unwrap_or(o.columns);
            }
        }
        o
    }
    pub fn moved(&mut self, from: &Path, to: &Path) {
        self.layout.moved(from, to);
        relocate(&mut self.folders, from, to)
    }
    /// The folders that have a view of their own.
    pub fn viewed(&self) -> impl Iterator<Item = &PathBuf> {
        self.folders.keys()
    }
    pub fn swap(&mut self, views: Views) -> Views {
        Views {
            base: std::mem::replace(&mut self.base, views.base),
            folders: std::mem::replace(&mut self.folders, views.folders),
        }
    }
    pub fn source(&self, path: &Path) -> Source {
        for a in path.ancestors() {
            let Some(p) = self.folders.get(a) else {
                continue;
            };
            if p.reset {
                return Source::Global;
            }
            if a == path
                && *p
                    != (Patch {
                        inside: p.inside,
                        ..Default::default()
                    })
            {
                return Source::Own;
            }
            if p.inside && a != path {
                return Source::Enclosing(a.to_owned());
            }
            if p.inside {
                return Source::Own;
            }
        }
        Source::Global
    }
    /// Folders below this one that keep settings of their own.
    pub fn exceptions(&self, path: &Path) -> usize {
        let below = |a: &&PathBuf| *a != path && a.starts_with(path);
        self.folders.keys().filter(below).count()
    }
    pub fn applies_inside(&self, path: &Path) -> bool {
        self.folders.get(path).is_some_and(|p| p.inside)
    }
    pub fn own_views(&self) -> usize {
        self.folders.len()
    }
    pub fn get(&self, path: &Path) -> Options {
        self.inherited(path, true)
    }
    fn set(&mut self, path: PathBuf, o: Options) {
        let b = self.inherited(&path, false);
        let p = self.folders.entry(path.clone()).or_default();
        p.mode = (o.mode != b.mode).then_some(o.mode);
        p.sort = (o.sort != b.sort).then_some(o.sort);
        p.first = (o.first != b.first).then_some(o.first);
        p.size = (o.size != b.size).then_some(o.size);
        p.columns = (o.columns != b.columns).then_some(o.columns);
        p.hidden = (o.hidden != b.hidden).then_some(o.hidden);
        if *p == Patch::default() {
            self.folders.remove(&path);
        }
    }
    /// Saved indices can refer to fields that no longer exist.
    pub fn normalize(&mut self) {
        fn columns(mut list: [Column; 4]) -> Option<[Column; 4]> {
            let mut seen = [false; FIELDS.len()];
            for c in &mut list {
                if c.field == 0 || std::mem::replace(seen.get_mut(c.field)?, true) {
                    return None;
                }
                c.width = c.width.clamp(narrowest(c.field), 600.);
            }
            Some(list)
        }
        self.layout.normalize();
        self.dates = self.dates.min(3);
        let defaults = Options::default();
        if self.base.mode >= MODES.len() {
            self.base.mode = defaults.mode;
        }
        if self.base.sort.0 >= FIELDS.len() {
            self.base.sort = defaults.sort;
        }
        self.base.size = self.base.size.clamp(40., 200.);
        self.base.columns = columns(self.base.columns).unwrap_or(defaults.columns);
        for patch in self.folders.values_mut() {
            patch.mode = patch.mode.filter(|&m| m < MODES.len());
            patch.sort = patch.sort.filter(|s| s.0 < FIELDS.len());
            patch.size = patch.size.map(|s| s.clamp(40., 200.));
            patch.columns = patch.columns.and_then(columns);
        }
    }
    pub fn read() -> Self {
        let path = data_dir().join("settings.json");
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(platform::import_settings)
    }
}
pub fn data_dir() -> PathBuf {
    std::env::var_os("FOUND_GPUI_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join("Library/Application Support/app.found.Found.gpui"))
}
// One writer so rapid changes cannot land out of order. Coalesce pending saves.
pub fn writer<T: Serialize + Send + 'static>(file: &'static str) -> std::sync::mpsc::Sender<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let dir = data_dir();
        let path = dir.join(file);
        let tmp = dir.join(format!("{file}.{}.tmp", std::process::id()));
        while let Ok(mut data) = rx.recv() {
            for next in rx.try_iter() {
                data = next;
            }
            let result = std::fs::create_dir_all(&dir)
                .and_then(|_| std::fs::write(&tmp, serde_json::to_vec_pretty(&data)?))
                .and_then(|_| std::fs::rename(&tmp, &path));
            if let Err(e) = result {
                eprintln!("Cannot save {file}: {e}")
            }
        }
    });
    tx
}
impl Browser {
    pub fn save(&self, cx: &mut Cx) {
        static WRITER: std::sync::LazyLock<std::sync::mpsc::Sender<Settings>> =
            std::sync::LazyLock::new(|| writer("settings.json"));
        let _ = WRITER.send(self.settings.clone());
        cx.set_global(self.settings.clone());
    }
    pub fn sync(&mut self, cx: &mut Cx) {
        self.settings = cx.global::<Settings>().clone();
        for i in 0..self.panes.len() {
            let p = &mut self.panes[i];
            let before = p.opts;
            let mut next = self.settings.get(p.base());
            if !p.query.is_empty() {
                next.mode = 1
            }
            let turned = before.mode != next.mode;
            let reordered = before.by() != next.by();
            let other = before.hidden != next.hidden || p.sizes != self.settings.sizes;
            let whole = p.is_whole();
            if turned {
                p.fold();
                p.scroll = Default::default();
                p.expanded.clear();
                p.reveal = true;
            }
            if reordered && !p.query.is_empty() && before.hidden == next.hidden {
                self.resort(i, next, cx)
            } else if reordered || turned || other {
                if whole && !other {
                    self.rearrange(i, next, cx)
                } else {
                    self.load(i, cx)
                }
            }
            // What needs no reading shows at once.
            let p = &mut self.panes[i];
            p.opts = next;
        }
        cx.notify();
    }
    /// Change how the folder on show looks, or all of them, as chosen.
    pub fn change_view(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Options)) {
        let path = self.pane().base().to_owned();
        let s = &mut self.settings;
        let global = self.page.is_some()
            || self.panel != "View Options"
                && s.everywhere
                && s.source(&path) == Source::Global
                && !s.folders.contains_key(&path);
        let mut o = if global { s.base } else { s.get(&path) };
        change(&mut o);
        if global {
            s.base = o
        } else {
            s.set(path, o)
        }
        self.save(cx)
    }
    /// Follows a finger: shown at once, written when it lets go would lose it.
    pub fn resize_icons(&mut self, size: f32, cx: &mut Cx) {
        let size = size.clamp(40., 200.);
        if self.page.is_some() || self.panel == "View Options" {
            // There the slider is about later, whatever is on show now.
            self.change_view(cx, |o| o.size = size);
            return cx.notify();
        }
        if self.pane().opts.mode == 0 && self.pane().opts.size != size {
            self.current().opts.size = size;
            self.change_view(cx, |o| o.size = size);
            cx.notify()
        }
    }
    /// The commands that change settings. Anything else does nothing.
    pub fn option(&mut self, cmd: &str, cx: &mut Cx) {
        let path = self.pane().base().to_owned();
        if matches!(
            cmd,
            "Forget All" | "Replace Inside" | "Use as Default" | "Use Global"
        ) {
            self.remember(
                operations::Work::Views(Box::new(Views {
                    base: self.settings.base,
                    folders: self.settings.folders.clone(),
                })),
                cx,
            )
        }
        let s = &mut self.settings;
        match cmd {
            "Apply Inside" => {
                let o = s.get(&path);
                let p = s.folders.entry(path.clone()).or_default();
                p.inside = !p.inside;
                if !p.inside {
                    // Without anything of its own there is nothing to keep.
                    s.set(path, o)
                }
            }
            "Use as Default" => {
                s.base = s.get(&path);
                s.folders.remove(&path);
            }
            "Use Global" => {
                s.folders.remove(&path);
                if s.source(&path) != Source::Global {
                    let reset = Patch {
                        reset: true,
                        ..Default::default()
                    };
                    s.folders.insert(path, reset);
                }
            }
            "Replace Inside" => s.folders.retain(|a, _| a == &path || !a.starts_with(&path)),
            "Forget All" => s.folders.clear(),
            "Show Folder Sizes" => s.sizes = !s.sizes,
            // One switch for hidden files: a folder says otherwise only in its
            // own view options.
            "Show Hidden Files" => {
                let own = path
                    .ancestors()
                    .find(|a| s.folders.get(*a).is_some_and(|p| p.hidden.is_some()))
                    .map(Path::to_owned);
                match own {
                    Some(own) => {
                        let mut o = s.get(&own);
                        o.hidden = !o.hidden;
                        s.set(own, o)
                    }
                    None => s.base.hidden = !s.base.hidden,
                }
            }
            _ => {
                let size = self.pane().opts.size;
                let change: Box<dyn FnOnce(&mut Options)> =
                    if let Some(n) = MODES.iter().position(|s| *s == cmd) {
                        Box::new(move |o| o.mode = n)
                    } else if let Some(n) = FIELDS.iter().position(|s| *s == cmd) {
                        // Newest and largest first: that is what one looks for.
                        Box::new(move |o| {
                            let up = if o.sort.0 == n {
                                !o.sort.1
                            } else {
                                n == 0 || n == 4
                            };
                            o.sort = (n, up)
                        })
                    } else {
                        match cmd {
                            "Folders First" => Box::new(|o| o.first = !o.first),
                            "Larger Icons" => {
                                let next = STEPS.iter().find(|s| **s > size + 1.);
                                let next = next.copied().unwrap_or(200.);
                                Box::new(move |o| o.size = next)
                            }
                            "Smaller Icons" => {
                                let next = STEPS.iter().rev().find(|s| **s < size - 1.);
                                let next = next.copied().unwrap_or(40.);
                                Box::new(move |o| o.size = next)
                            }
                            _ => return,
                        }
                    };
                return self.change_view(cx, change);
            }
        }
        self.save(cx);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn a_folder_says_where_its_view_comes_from() {
        let mut s = Settings::default();
        let (a, b) = (Path::new("/a"), Path::new("/a/b"));
        let mut o = s.base;
        o.mode = 0;
        s.set(a.into(), o);
        assert!(s.source(a) == Source::Own && s.source(b) == Source::Global);
        s.folders.get_mut(a).unwrap().inside = true;
        assert!(s.source(b) == Source::Enclosing(a.into()));
        o.mode = 2;
        s.set(b.into(), o);
        assert!(s.source(b) == Source::Own && s.exceptions(a) == 1);
        s.folders.get_mut(b).unwrap().reset = true;
        assert!(s.source(b) == Source::Global);
    }
    #[::core::prelude::v1::test]
    fn settings_of_another_version_still_open() {
        let s: Settings = serde_json::from_str(r#"{"theme": 3, "gone": 1}"#).unwrap();
        assert_eq!((s.theme, s.side_width), (3, 210.));
    }
    #[::core::prelude::v1::test]
    fn damaged_view_settings_cannot_index_past_the_fields() {
        let mut json = serde_json::to_value(Settings::default()).unwrap();
        json["base"]["sort"] = serde_json::json!([99, true]);
        json["base"]["columns"][1]["field"] = 99.into();
        json["folders"]["/test"] = serde_json::json!({"sort": [6, true], "mode": 15});
        json["dates"] = 42.into();
        let mut s: Settings = serde_json::from_value(json).unwrap();
        s.normalize();
        for o in [s.base, s.get(Path::new("/test"))] {
            let _ = o.order();
            assert!(o.mode < MODES.len());
            for c in o.columns {
                assert!((1..FIELDS.len()).contains(&c.field));
            }
        }
        assert!(s.dates < 4);
    }
    #[::core::prelude::v1::test]
    fn sparse_overrides_follow_ancestors() {
        let mut s = Settings::default();
        let root = Path::new("/a");
        let child = Path::new("/a/b");
        let mut o = s.base;
        o.mode = 2;
        s.set(root.into(), o);
        s.folders.get_mut(root).unwrap().inside = true;
        o.size = 100.;
        s.set(child.into(), o);
        s.base.hidden = true;
        assert!(s.get(child).hidden);
        assert_eq!(s.get(child).mode, 2);
        s.folders.remove(root);
        assert_eq!(s.get(child).mode, 1);
        assert_eq!(s.get(child).size, 100.);
        assert_eq!(s.get(Path::new("/ab")).size, 72.);
    }
}
