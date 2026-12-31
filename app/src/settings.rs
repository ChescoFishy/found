//! What is remembered: how folders are shown, all of them or one, and how
//! Found itself behaves.
use super::*;
use serde::{Deserialize, Serialize};

pub mod about;
pub mod finder;
mod form;
mod pages;
mod shortcuts;
pub use form::*;
#[cfg(feature = "snapshots")]
pub use pages::WINDOW;
pub use shortcuts::HotkeyEditor;
pub const MODES: [&str; 3] = ["as Icons", "as List", "as Columns"];
pub const FIELDS: [&str; 7] = [
    "Name",
    "Date Modified",
    "Date Created",
    "Size",
    "Kind",
    "Recently Opened",
    "Most Opened",
];
/// Columns that only some lists have: where a result is, and what Git says
/// about a project.
pub const LOCATION: usize = FIELDS.len();
pub const BRANCH: usize = LOCATION + 1;
pub const CHANGES: usize = BRANCH + 1;
/// What a column is called, which is also the command that sorts by it.
pub fn title(field: usize) -> &'static str {
    match field {
        LOCATION => "Location",
        BRANCH => "Branch",
        CHANGES => "Changes",
        field => FIELDS[field],
    }
}
pub fn titled(cmd: &str) -> Option<usize> {
    (0..=CHANGES).find(|&field| title(field) == cmd)
}
/// Whether the first click on a title begins with the lowest. Newest and
/// largest first: that is what one looks for.
pub fn begins_low(field: usize) -> bool {
    matches!(field, 0 | 4 | LOCATION | BRANCH)
}
/// The command that lets projects have the order of the sidebar again.
pub const PROJECT_ORDER: &str = "Project Order";
/// The sizes the keys and the pinch stop at.
const STEPS: [f32; 7] = [40., 56., 72., 96., 128., 160., 200.];
pub const DEFAULT_SIDEBAR: f32 = 210.;
pub const ZOOM_MIN: f32 = 0.8;
pub const ZOOM_MAX: f32 = 1.6;
const ZOOM_STEPS: [f32; 7] = [0.8, 0.9, 1.0, 1.15, 1.3, 1.45, 1.6];
fn halves() -> f32 {
    0.5
}
fn default_zoom() -> f32 {
    1.0
}
/// From how far along the slider is.
pub fn size_at(part: f32) -> f32 {
    (40. + 160. * part.clamp(0., 1.)).round()
}
pub fn zoom_at(part: f32) -> f32 {
    let raw = ZOOM_MIN + (ZOOM_MAX - ZOOM_MIN) * part.clamp(0., 1.);
    if (raw - 1.0).abs() < 0.03 {
        1.0
    } else {
        (raw * 100.).round() / 100.
    }
}
/// A column of the list. Its field is a place in `FIELDS`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub field: usize,
    pub width: f32,
    pub on: bool,
}
/// What the names in a list keep when someone dragged a column. Without that
/// they have all the room the columns leave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Names {
    /// The least they have, in a list that was `room` wide. Zero is the usual.
    pub least: f32,
    pub room: f32,
    /// What is left empty after the last column.
    pub rest: f32,
}
pub fn narrowest(field: usize) -> f32 {
    match field {
        1 | 2 | 5 => 130.,
        // Zero means automatic. The list applies the minimum for its current signs.
        CHANGES => 1.,
        _ => 60.,
    }
}
/// Show a column or hide it.
pub fn toggle(columns: &mut [Column], field: usize) {
    for c in columns {
        if c.field == field {
            c.on = !c.on;
            // Someone wants it, so it does not wait for room to spare.
            if c.on && c.width == 0. {
                c.width = usual_width(field)
            }
        }
    }
}
/// Move a column to where another one is.
pub fn move_column(columns: &mut [Column], field: usize, to: usize) {
    // Split panes can have different columns, and in different orders.
    let Some(from) = columns.iter().position(|c| c.field == field) else {
        return;
    };
    let part = &mut columns[from.min(to)..=from.max(to)];
    if from < to {
        part.rotate_left(1)
    } else {
        part.rotate_right(1)
    }
}
/// Nothing for those whose width follows the room there is.
pub fn usual_width(field: usize) -> f32 {
    let usual = DEFAULT_COLUMNS.iter().find(|c| c.field == field);
    usual.map_or(0., |c| c.width)
}
const COLUMN_COUNT: usize = FIELDS.len() - 1;
const DEFAULT_COLUMNS: [Column; COLUMN_COUNT] = [
    Column {
        field: 1,
        width: 160.,
        on: true,
    },
    Column {
        field: 2,
        width: 160.,
        on: false,
    },
    Column {
        field: 5,
        width: 160.,
        on: false,
    },
    Column {
        field: 6,
        width: 90.,
        on: false,
    },
    Column {
        field: 3,
        width: 80.,
        on: true,
    },
    Column {
        field: 4,
        width: 140.,
        on: true,
    },
];
fn upgrade_columns(raw: Vec<Column>) -> [Column; COLUMN_COUNT] {
    if raw.len() == COLUMN_COUNT {
        return raw.try_into().unwrap();
    }
    let mut out = Vec::with_capacity(COLUMN_COUNT);
    for c in raw.into_iter().take(COLUMN_COUNT) {
        out.push(c);
    }
    for def in DEFAULT_COLUMNS {
        if out.len() >= COLUMN_COUNT {
            break;
        }
        if !out.iter().any(|c| c.field == def.field) {
            out.push(def);
        }
    }
    while out.len() < COLUMN_COUNT {
        out.push(DEFAULT_COLUMNS[out.len()]);
    }
    out.try_into().unwrap()
}
fn deserialize_columns<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<[Column; COLUMN_COUNT], D::Error> {
    Ok(upgrade_columns(Vec::<Column>::deserialize(d)?))
}
fn deserialize_opt_columns<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<[Column; COLUMN_COUNT]>, D::Error> {
    Ok(Option::<Vec<Column>>::deserialize(d)?.map(upgrade_columns))
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub mode: usize,
    pub sort: (usize, bool),
    pub first: bool,
    pub hidden: bool,
    pub size: f32,
    #[serde(deserialize_with = "deserialize_columns")]
    pub columns: [Column; COLUMN_COUNT],
    pub names: Names,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            mode: 1,
            sort: (0, true),
            first: true,
            hidden: false,
            size: 72.,
            columns: DEFAULT_COLUMNS,
            names: Names::default(),
        }
    }
}
impl Options {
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
                SortBy::Accessed,
                SortBy::Opens,
            ][self.sort.0],
            ascending: self.sort.1,
            folders_first: self.first,
        }
    }
}
/// How the list of projects is shown. It is no folder, so it shares nothing
/// with them. In settings of its own an older version just doesn't see it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectList {
    /// All of them, in the order they have. One without a width has as much as
    /// the pane can spare, until someone drags its edge.
    pub columns: Vec<Column>,
    pub names: Names,
    /// Without it projects have the order of the sidebar.
    pub sort: Option<(usize, bool)>,
}
impl ProjectList {
    /// To begin with, what folders show comes after what only projects have.
    pub fn beside(folders: &[Column]) -> Self {
        let own = [BRANCH, CHANGES, LOCATION].map(|field| (field, true));
        let all = own.into_iter().chain(folders.iter().map(|c| (c.field, c.on)));
        Self {
            columns: all
                .map(|(field, on)| Column {
                    field,
                    width: 0.,
                    on,
                })
                .collect(),
            names: Names::default(),
            sort: None,
        }
    }
    /// What another version or a hand wrote can lack columns, or have some
    /// that nobody knows.
    fn normalize(&mut self, folders: &[Column]) {
        let first = self.columns.is_empty();
        let mut seen = [false; CHANGES + 1];
        self.columns.retain_mut(|c| {
            if c.width > 0. {
                c.width = c.width.clamp(narrowest(c.field), 600.)
            } else {
                c.width = 0.
            }
            let known = seen.get_mut(c.field).filter(|_| c.field > 0);
            known.is_some_and(|seen| !std::mem::replace(seen, true))
        });
        for c in Self::beside(folders).columns {
            if !seen[c.field] {
                self.columns.push(Column {
                    on: c.on && first,
                    ..c
                })
            }
        }
        self.sort = self.sort.filter(|s| s.0 <= CHANGES);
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
    #[serde(deserialize_with = "deserialize_opt_columns")]
    columns: Option<[Column; COLUMN_COUNT]>,
    names: Option<Names>,
    inside: bool,
    reset: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FolderSizes {
    #[default]
    Off,
    Estimated,
    Exact,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlwaysHidden {
    #[default]
    Off,
    Dotfiles,
    All,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum ShelfAction {
    Copy,
    Move,
    #[default]
    Ask,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The step of the introduction to begin with, or nothing once it was seen.
    /// Whoever has settings from before it existed knows Found already.
    #[serde(default)]
    pub welcome: Option<usize>,
    /// Whoever said so gets the introduction for developers.
    pub developer: bool,
    pub theme: usize,
    /// Another one for the dark. Without it `theme` is for both.
    pub night: Option<usize>,
    pub appearance: theme::Appearance,
    /// What was changed about whichever theme is on.
    pub touches: theme::Touches,
    pub saved_themes: Vec<theme::Preset>,
    pub layout: customize::Layout,
    pub no_restore: bool,
    pub hide_tabs: bool,
    /// Older settings only recorded whether the default tab bar was hidden.
    pub tabs_customized: bool,
    pub shelf_action: ShelfAction,
    pub fresh_tabs: bool,
    pub start: Option<PathBuf>,
    pub last: Option<PathBuf>,
    pub base: Options,
    folders: HashMap<PathBuf, Patch>,
    pub project_list: ProjectList,
    /// What the projects in these folders are run and built with.
    pub commands: HashMap<PathBuf, run::Commands>,
    /// To find the folders in here again when another app moves them.
    pub known: HashMap<PathBuf, platform::identity::Identity>,
    pub everywhere: bool,
    pub density: i8,
    /// The part of the room the first of two panes takes.
    #[serde(default = "halves")]
    pub split: f32,
    #[serde(default = "default_zoom")]
    pub zoom: f32,
    pub dates: usize,
    pub hide_extensions: bool,
    /// Opening an archive leaves it to the app for it, which unpacks it.
    pub unpack_archives: bool,
    /// The windows Finder opens come to Found.
    pub redirect: bool,
    /// An icon in the menu bar, and none in the Dock without windows.
    pub menu_bar: bool,
    /// Which app opened each kind of archive before Found did, and which one
    /// showed files.
    pub former_apps: HashMap<String, PathBuf>,
    pub always_hidden: AlwaysHidden,
    pub sizes: bool,
    pub estimate_sizes: bool,
    pub still: bool,
    /// The icons of deleted files go to the Trash. Otherwise they just fade.
    pub fly: bool,
    /// How wide the sidebar is.
    pub side_width: f32,
    /// Even a drag back to the old default width is an explicit choice.
    pub side_resized: bool,
    /// How wide the details beside the files are.
    pub info_width: f32,
    /// The same in the list of projects, whose details are maps.
    pub map_width: f32,
    /// User-customized command shortcuts (command name -> GPUI keystroke or "" for unbound).
    pub shortcuts: HashMap<String, String>,
    /// The last commands that were run from the palette, which offers them first.
    pub lately: Vec<String>,
    /// Do not look for updates without being asked.
    pub no_updates: bool,
    /// When Found last looked, in seconds since 1970.
    pub looked: u64,
    /// The version that should not be offered again.
    pub skipped: String,
    #[serde(skip)]
    pub access_epoch: u64,
}
impl Global for Settings {}
impl Default for Settings {
    fn default() -> Self {
        Self {
            welcome: Some(0),
            developer: false,
            theme: 0,
            night: None,
            appearance: Default::default(),
            touches: Default::default(),
            saved_themes: Vec::new(),
            layout: Default::default(),
            no_restore: false,
            hide_tabs: false,
            tabs_customized: false,
            shelf_action: ShelfAction::default(),
            fresh_tabs: false,
            start: None,
            last: None,
            base: Default::default(),
            folders: Default::default(),
            project_list: Default::default(),
            commands: Default::default(),
            known: Default::default(),
            everywhere: false,
            density: 0,
            split: halves(),
            zoom: 1.0,
            dates: 0,
            hide_extensions: false,
            unpack_archives: false,
            redirect: false,
            menu_bar: false,
            former_apps: Default::default(),
            always_hidden: AlwaysHidden::Off,
            sizes: false,
            estimate_sizes: false,
            still: false,
            fly: false,
            side_width: DEFAULT_SIDEBAR,
            side_resized: false,
            info_width: view::INSPECTOR,
            map_width: view::MAP,
            shortcuts: Default::default(),
            lately: Vec::new(),
            no_updates: false,
            looked: 0,
            skipped: String::new(),
            access_epoch: 0,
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
    pub fn moved(&mut self, moves: &load::Moves) {
        relocate(&mut self.folders, moves)
    }
}
fn relocate<T: Default>(folders: &mut HashMap<PathBuf, T>, moves: &load::Moves) {
    // A destination in a swap is itself moving out of the way.
    let mut changed = vec![];
    folders.retain(|path, patch| {
        if let Some(to) = moves.place(path) {
            changed.push((to, std::mem::take(patch)));
            false
        } else {
            true
        }
    });
    for (to, patch) in changed {
        folders.entry(to).or_insert(patch);
    }
}
impl Settings {
    pub fn theme_in(&self, dark: bool) -> usize {
        self.night.filter(|_| dark).unwrap_or(self.theme)
    }
    /// The theme on show now.
    pub fn worn(&self) -> usize {
        self.theme_in(theme::look().dark)
    }
    /// Choose a theme for the light or for the dark, or for both while they
    /// have the same.
    pub fn set_theme(&mut self, id: usize, dark: bool) {
        match &mut self.night {
            Some(night) if dark => *night = id,
            _ => self.theme = id,
        }
    }
    /// What was changed is kept from one theme to the next. But what is saved
    /// under a name stays with it when that one is left.
    pub fn wear(&mut self, id: usize, dark: bool) {
        let now = (self.theme_in(dark), self.touches);
        if self
            .saved_themes
            .iter()
            .any(|p| (p.theme, p.touches) == now)
        {
            self.touches = Default::default()
        }
        self.set_theme(id, dark)
    }
    pub fn sidebar_width(&self) -> f32 {
        if !self.side_resized
            && self.side_width == DEFAULT_SIDEBAR
            && let Some(t) = theme::all().nth(self.worn())
        {
            return t.chrome.sidebar_width;
        }
        self.side_width
    }
    pub fn always_show_tabs(&self) -> bool {
        !self.hide_tabs
            && (self.tabs_customized
                || theme::all()
                    .nth(self.worn())
                    .is_none_or(|t| t.chrome.single_tab))
    }
    pub fn toggle_tab_bar(&mut self) {
        self.hide_tabs = self.always_show_tabs();
        self.tabs_customized = true;
    }
    pub fn folder_sizes(&self) -> FolderSizes {
        if !self.sizes {
            FolderSizes::Off
        } else if self.estimate_sizes {
            FolderSizes::Estimated
        } else {
            FolderSizes::Exact
        }
    }
    pub fn set_folder_sizes(&mut self, mode: FolderSizes) {
        match mode {
            FolderSizes::Off => self.sizes = false,
            FolderSizes::Estimated => {
                self.sizes = true;
                self.estimate_sizes = true;
            }
            FolderSizes::Exact => {
                self.sizes = true;
                self.estimate_sizes = false;
            }
        }
    }
    pub fn hidden_mode(&self) -> AlwaysHidden {
        if self.always_hidden == AlwaysHidden::All || self.base.hidden {
            AlwaysHidden::All
        } else if self.always_hidden == AlwaysHidden::Dotfiles {
            AlwaysHidden::Dotfiles
        } else {
            AlwaysHidden::Off
        }
    }
    pub fn set_hidden_mode(&mut self, mode: AlwaysHidden) {
        self.always_hidden = mode;
        self.base.hidden = mode == AlwaysHidden::All;
    }
    pub fn hidden_for(&self, o: Options) -> listing::Hidden {
        if o.hidden || self.always_hidden == AlwaysHidden::All {
            listing::Hidden::All
        } else if self.always_hidden == AlwaysHidden::Dotfiles {
            listing::Hidden::Dotfiles
        } else {
            listing::Hidden::None
        }
    }
    /// Where a window begins that no other one leads to.
    pub fn first_folder(&self) -> PathBuf {
        let folder = self.start.clone().or_else(|| self.last.clone());
        folder.unwrap_or_else(home)
    }
    fn inherited(&self, path: &Path, own: bool) -> Options {
        if self.folders.is_empty() {
            return self.base;
        }
        let mut o = self.base;
        let ancestors: smallvec::SmallVec<[&Path; 16]> = path.ancestors().collect();
        for ancestor in ancestors.into_iter().rev() {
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
                o.names = p.names.unwrap_or(o.names);
            }
        }
        o
    }
    pub fn moved(&mut self, moves: &load::Moves) {
        self.layout.moved(moves);
        relocate(&mut self.folders, moves);
        relocate(&mut self.commands, moves);
        found_core::access::relocate(|path| moves.place(path));
        save_access();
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
        if self.folders.is_empty() {
            return Source::Global;
        }
        for a in path.ancestors() {
            let Some(p) = self.folders.get(a) else {
                continue;
            };
            if a == path
                && *p
                    != (Patch {
                        inside: p.inside,
                        reset: p.reset,
                        ..Default::default()
                    })
            {
                return Source::Own;
            }
            if p.reset {
                return Source::Global;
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
    /// What this folder inherits before its own per-field overrides.
    pub fn baseline(&self, path: &Path) -> Options {
        self.inherited(path, false)
    }
    fn set(&mut self, path: PathBuf, o: Options) {
        let b = self.inherited(&path, false);
        let p = self.folders.entry(path.clone()).or_default();
        p.mode = (o.mode != b.mode).then_some(o.mode);
        p.sort = (o.sort != b.sort).then_some(o.sort);
        p.first = (o.first != b.first).then_some(o.first);
        p.size = (o.size != b.size).then_some(o.size);
        p.columns = (o.columns != b.columns).then_some(o.columns);
        p.names = (o.names != b.names).then_some(o.names);
        p.hidden = (o.hidden != b.hidden).then_some(o.hidden);
        if *p == Patch::default() {
            self.folders.remove(&path);
        }
    }
    pub fn set_shortcut(&mut self, cmd: &str, key: &str) {
        let default = menu::entries().find(|e| e.cmd == cmd).map_or("", |e| e.key);
        if key == default {
            self.shortcuts.remove(cmd);
        } else {
            self.shortcuts.insert(cmd.to_owned(), key.to_owned());
        }
    }
    pub fn reset_shortcuts(&mut self) {
        self.shortcuts.clear();
    }
    /// Saved indices can refer to fields that no longer exist.
    pub fn normalize(&mut self) {
        fn columns(mut list: [Column; COLUMN_COUNT]) -> Option<[Column; COLUMN_COUNT]> {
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
        self.touches.normalize();
        if self.theme >= theme::all().count() {
            self.theme = 0;
        }
        self.night = self.night.filter(|&id| id < theme::all().count());
        self.saved_themes.retain_mut(|p| {
            p.touches.normalize();
            p.name = p.name.trim().to_owned();
            !p.name.is_empty() && p.theme < theme::all().count()
        });
        menu::normalize_shortcuts(&mut self.shortcuts);
        self.dates = self.dates.min(3);
        self.density = self.density.clamp(-1, 1);
        self.split = if self.split.is_finite() {
            self.split.clamp(0.2, 0.8)
        } else {
            halves()
        };
        if !self.zoom.is_finite() || self.zoom <= 0. {
            self.zoom = 1.0;
        } else {
            self.zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        }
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
        self.project_list.normalize(&self.base.columns);
    }
    /// Written in the background, in the order it was asked for.
    pub fn store(&self) {
        static WRITER: std::sync::LazyLock<std::sync::mpsc::Sender<Settings>> =
            std::sync::LazyLock::new(|| writer("settings.json"));
        let _ = WRITER.send(self.clone());
    }
    pub fn read() -> Self {
        let path = data_dir().join("settings.json");
        let Ok(kept) = std::fs::read(&path) else {
            return platform::import_settings();
        };
        serde_json::from_slice(&kept).unwrap_or_else(|_| {
            // The next change writes over it, so what is lost here stays in a copy.
            let _ = std::fs::copy(&path, path.with_extension("unread.json"));
            Self::rescue(&kept).unwrap_or_else(platform::import_settings)
        })
    }
    /// Everything that can be read on its own, so that one value of a later
    /// version doesn't cost the favorites and the shortcuts.
    fn rescue(kept: &[u8]) -> Option<Self> {
        type Fields = serde_json::Map<String, serde_json::Value>;
        let mut fields: Fields = serde_json::from_slice(kept).ok()?;
        fields.retain(|key, value| {
            let alone = Fields::from_iter([(key.clone(), value.clone())]);
            serde_json::from_value::<Self>(alone.into()).is_ok()
        });
        serde_json::from_value(fields.into()).ok()
    }
}
pub fn data_dir() -> PathBuf {
    // Never what the one who runs the tests has saved.
    #[cfg(test)]
    return PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/target/test-data"));
    #[cfg(not(test))]
    std::env::var_os("FOUND_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir_for(home(), platform::bundle_id()))
}
#[cfg_attr(test, allow(dead_code))]
fn data_dir_for(home: PathBuf, bundle_id: Option<&str>) -> PathBuf {
    let folder = bundle_id
        .filter(|id| !id.is_empty() && !id.contains('/') && !id.contains('\0'))
        .unwrap_or("app.found");
    home.join("Library/Application Support").join(folder)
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
#[derive(Clone, Serialize, Deserialize)]
struct AccessEntry {
    path: PathBuf,
    count: u32,
    last: i64,
}
pub fn load_access(layout: &customize::Layout) {
    let saved = std::fs::read(data_dir().join("access.json")).ok();
    found_core::access::seed(remembered(saved.as_deref(), layout));
}
/// The visits the sidebar counted stand in only until there is a file. After
/// that it has them too, and one that was cleared has to stay empty.
fn remembered(
    saved: Option<&[u8]>,
    layout: &customize::Layout,
) -> Vec<(PathBuf, found_core::access::Stats)> {
    let Some(saved) = saved else {
        return layout.visit_stats().collect();
    };
    let entries = serde_json::from_slice::<Vec<AccessEntry>>(saved).unwrap_or_default();
    entries
        .into_iter()
        .map(|e| {
            (
                e.path,
                found_core::access::Stats {
                    count: e.count,
                    last_ms: e.last,
                },
            )
        })
        .collect()
}
pub fn record_access(paths: &[PathBuf]) {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let mut changed = false;
    for path in paths {
        if path.is_absolute() {
            found_core::access::record(path, now_ms);
            changed = true;
        }
    }
    if changed {
        save_access();
    }
}
fn save_access() {
    static WRITER: std::sync::LazyLock<std::sync::mpsc::Sender<()>> =
        std::sync::LazyLock::new(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let dir = data_dir();
                let path = dir.join("access.json");
                let tmp = dir.join(format!("access.json.{}.tmp", std::process::id()));
                while rx.recv().is_ok() {
                    for _ in rx.try_iter() {}
                    let entries: Vec<_> = found_core::access::snapshot()
                        .into_iter()
                        .map(|(path, s)| AccessEntry {
                            path,
                            count: s.count,
                            last: s.last_ms,
                        })
                        .collect();
                    let result = std::fs::create_dir_all(&dir)
                        .and_then(|_| std::fs::write(&tmp, serde_json::to_vec(&entries)?))
                        .and_then(|_| std::fs::rename(&tmp, &path));
                    if let Err(e) = result {
                        eprintln!("Cannot save access.json: {e}")
                    }
                }
            });
            tx
        });
    let _ = WRITER.send(());
}
fn clear_access() {
    found_core::access::clear();
    save_access();
}
impl Browser {
    pub fn save(&self, cx: &mut Cx) {
        self.settings.store();
        cx.set_global(self.settings.clone());
        self.settings.appearance.tell(cx);
        menu::sync_dock(cx);
        menu::sync_shortcuts(cx);
    }
    pub fn sync(&mut self, cx: &mut Cx) {
        let prev_epoch = self.settings.access_epoch;
        self.settings = cx.global::<Settings>().clone();
        archive::set_entering(!self.settings.unpack_archives);
        self.custom.invalidate_used();
        let access_cleared = prev_epoch != self.settings.access_epoch;
        if self.page.is_some() {
            // No files are on show there, so there are none to read again.
            return cx.notify();
        }
        for i in 0..self.panes.len() {
            let p = &mut self.panes[i];
            let before = p.opts;
            let mut next = self.settings.get(p.base());
            if p.searching() {
                next.mode = 1
            }
            let turned = before.mode != next.mode;
            let reordered = if p.find.projects {
                p.project_list.sort != self.settings.project_list.sort
            } else {
                before.by() != next.by()
            };
            let next_hidden = if p.find.hidden || p.find.changed || p.only_changes() {
                listing::Hidden::All
            } else {
                self.settings.hidden_for(next)
            };
            let next_sizes = self.settings.folder_sizes();
            let other = p.hidden != next_hidden || p.sizes != next_sizes || access_cleared;
            let whole = p.is_whole();
            if turned {
                p.heading = theme::Heading::Elsewhere;
                p.fold();
                p.scroll = Default::default();
                p.expanded.clear();
                p.reveal = true;
            }
            if reordered && p.searching() && p.hidden == next_hidden {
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
            p.take_view(next, &self.settings.project_list);
        }
        cx.notify();
    }
    /// Whether what is changed about the view is about the list of projects.
    pub fn lists_projects(&self) -> bool {
        self.page.is_none() && self.pane().find.projects
    }
    /// Which view the view options are about.
    pub fn view_on_offer(&self) -> usize {
        if self.lists_projects() {
            1
        } else {
            self.settings.get(self.pane().base()).mode
        }
    }
    /// Change the columns of the list in front: of its folder, or of projects.
    pub fn change_columns(&mut self, cx: &mut Cx, change: impl FnOnce(&mut [Column])) {
        if self.lists_projects() {
            change(&mut self.settings.project_list.columns);
            self.save(cx)
        } else {
            self.change_view(cx, |o| change(&mut o.columns))
        }
    }
    /// The edge of a column was let go: keep how wide all of them are now.
    pub fn keep_columns(&mut self, columns: &[Column], names: Names, cx: &mut Cx) {
        if self.lists_projects() {
            let list = &mut self.settings.project_list;
            if list.columns.len() == columns.len() {
                list.columns.copy_from_slice(columns);
                list.names = names
            }
            self.save(cx)
        } else {
            self.change_view(cx, |o| {
                if o.columns.len() == columns.len() {
                    o.columns.copy_from_slice(columns);
                    o.names = names
                }
            })
        }
    }
    /// Without anything to sort by, projects are as in the sidebar.
    pub fn sort_projects(&mut self, by: Option<(usize, bool)>, cx: &mut Cx) {
        self.settings.project_list.sort = by;
        self.save(cx)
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
    pub fn set_zoom(&mut self, zoom: f32, save: bool, cx: &mut Cx) {
        let zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        if (self.settings.zoom - zoom).abs() > 0.001 || save {
            self.settings.zoom = zoom;
            if save {
                self.save(cx);
            } else {
                cx.set_global(self.settings.clone());
            }
            cx.notify();
        }
    }
    /// The theme options that are sliders. While one is dragged nothing is saved.
    pub fn set_level(&mut self, slider: view::Slider, level: u8, save: bool, cx: &mut Cx) {
        let touches = &mut self.settings.touches;
        let level = Some(level.min(theme::STEPS));
        match slider {
            view::Slider::RowContrast => touches.contrast = level,
            view::Slider::Gradient => touches.gradient = level,
            _ => return,
        }
        if save {
            self.settle_touches();
            self.save(cx)
        } else {
            cx.set_global(self.settings.clone())
        }
        cx.notify()
    }
    fn show_zoom_bar(&mut self, cx: &mut Cx) {
        self.zoom_bar = Some(self.active);
        self.schedule_zoom_hide(1800, cx);
    }
    pub fn schedule_zoom_hide(&mut self, delay_ms: u64, cx: &mut Cx) {
        self.zoom_hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(delay_ms))
                .await;
            this.update(cx, |app, cx| {
                if !app.zoom_hovered && app.pinch.is_none() {
                    app.zoom_bar = None;
                    app.zoom_hide = None;
                    cx.notify();
                }
            })
            .ok();
        }));
    }
    /// Two-finger trackpad pinch-to-zoom across all views: resizes thumbnails in
    /// Icons view and scales rows/icons/text in List and Columns views. Persists
    /// once when the gesture ends so mid-pinch frames stay smooth.
    pub fn pinch(&mut self, e: &PinchEvent, cx: &mut Cx) {
        if self.page.is_some() || (!self.panel.is_empty() && self.panel != "Find") {
            self.pinch = None;
            return;
        }
        let scale = (1. + e.delta).clamp(0.5, 2.0);
        let icons = self.pane().opts.mode == 0 && !self.pane().searching();
        if icons {
            let prev = match self.pinch {
                Some((true, v)) if e.phase != TouchPhase::Started => v,
                _ => self.pane().opts.size,
            };
            let next = (prev * scale).clamp(40., 200.);
            self.pinch = Some((true, next));
            let rounded = next.round();
            if self.pane().opts.size != rounded {
                self.current().opts.size = rounded;
            }
            self.show_zoom_bar(cx);
            if e.phase == TouchPhase::Ended {
                let final_size = self.pinch.take().map_or(rounded, |(_, v)| v.round());
                self.current().opts.size = final_size;
                self.change_view(cx, |o| o.size = final_size);
                self.schedule_zoom_hide(1800, cx);
            }
            cx.notify();
        } else {
            let prev = match self.pinch {
                Some((false, v)) if e.phase != TouchPhase::Started => v,
                _ => self.settings.zoom,
            };
            let next = (prev * scale).clamp(ZOOM_MIN, ZOOM_MAX);
            let shown = if (next - 1.0).abs() < 0.02 { 1.0 } else { next };
            self.pinch = Some((false, next));
            if (self.settings.zoom - shown).abs() > 0.001 {
                self.settings.zoom = shown;
            }
            self.show_zoom_bar(cx);
            if e.phase == TouchPhase::Ended {
                let final_zoom = self.pinch.take().map_or(shown, |(_, v)| v);
                let final_zoom = if (final_zoom - 1.0).abs() < 0.03 {
                    1.0
                } else {
                    (final_zoom * 100.).round() / 100.
                };
                self.settings.zoom = final_zoom.clamp(ZOOM_MIN, ZOOM_MAX);
                self.save(cx);
                self.schedule_zoom_hide(1800, cx);
            }
            cx.notify();
        }
    }
    /// The commands that change settings. Anything else does nothing.
    pub fn option(&mut self, cmd: &str, cx: &mut Cx) {
        if self.lists_projects() {
            let by = match titled(cmd) {
                Some(n) => Some(match self.settings.project_list.sort {
                    Some((now, up)) if now == n => (n, !up),
                    _ => (n, begins_low(n)),
                }),
                None => None,
            };
            if by.is_some() || cmd == PROJECT_ORDER {
                return self.sort_projects(by, cx);
            }
        }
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
            "Clear Open History" => {
                clear_access();
                s.access_epoch = s.access_epoch.wrapping_add(1);
            }
            "Show Folder Sizes" => s.sizes = !s.sizes,
            // One switch for hidden files: respect reset barriers and only
            // follow ancestors whose settings actually apply inside this folder.
            "Show Hidden Files" => {
                let mut own = None;
                for a in path.ancestors() {
                    let Some(p) = s.folders.get(a) else {
                        continue;
                    };
                    if (a == path || p.inside) && p.hidden.is_some() {
                        own = Some(a.to_owned());
                        break;
                    }
                    if p.reset {
                        break;
                    }
                }
                if s.always_hidden == AlwaysHidden::All {
                    s.always_hidden = AlwaysHidden::Off;
                    s.base.hidden = false;
                    if let Some(own) = own {
                        let mut o = s.get(&own);
                        o.hidden = false;
                        s.set(own, o)
                    }
                } else {
                    match own {
                        Some(own) => {
                            let mut o = s.get(&own);
                            o.hidden = !o.hidden;
                            s.set(own, o)
                        }
                        None => s.base.hidden = !s.base.hidden,
                    }
                }
            }
            _ => {
                let p = self.pane();
                let icons = p.opts.mode == 0 && !p.searching();
                if !icons && matches!(cmd, "Larger Icons" | "Smaller Icons" | "Actual Size") {
                    let z = self.settings.zoom;
                    self.settings.zoom = match cmd {
                        "Larger Icons" => ZOOM_STEPS
                            .iter()
                            .find(|s| **s > z + 0.01)
                            .copied()
                            .unwrap_or(ZOOM_MAX),
                        "Smaller Icons" => ZOOM_STEPS
                            .iter()
                            .rev()
                            .find(|s| **s < z - 0.01)
                            .copied()
                            .unwrap_or(ZOOM_MIN),
                        _ => 1.0,
                    };
                    self.show_zoom_bar(cx);
                    return self.save(cx);
                }
                let show_zoom = matches!(cmd, "Larger Icons" | "Smaller Icons" | "Actual Size");
                let size = p.opts.size;
                let change: Box<dyn FnOnce(&mut Options)> =
                    if let Some(n) = MODES.iter().position(|s| *s == cmd) {
                        Box::new(move |o| o.mode = n)
                    } else if let Some(n) = FIELDS.iter().position(|s| *s == cmd) {
                        Box::new(move |o| {
                            let up = if o.sort.0 == n {
                                !o.sort.1
                            } else {
                                begins_low(n)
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
                            "Actual Size" => Box::new(|o| o.size = 72.),
                            _ => return,
                        }
                    };
                if show_zoom {
                    self.show_zoom_bar(cx);
                }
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
    fn window_defaults_yield_to_user_choices() {
        let mut s: Settings =
            serde_json::from_str(r#"{"hide_tabs":false,"side_width":210}"#).unwrap();
        assert!(s.always_show_tabs());
        s.theme = theme::index("Finder-like").unwrap();
        assert!(!s.always_show_tabs());
        assert_eq!(s.sidebar_width(), 181.);
        s.toggle_tab_bar();
        s.side_resized = true;
        let mut saved: Settings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(saved.always_show_tabs());
        assert_eq!(saved.sidebar_width(), 210.);
        saved.toggle_tab_bar();
        saved.theme = 0;
        assert!(!saved.always_show_tabs());
    }
    #[::core::prelude::v1::test]
    fn a_value_nobody_knows_costs_only_itself() {
        // A later version, or a hand, wrote what this one can't read.
        let text = br#"{"theme":3,"appearance":"Sepia","side_width":"wide",
            "shortcuts":{"New Tab":"cmd-y"},"later":[1]}"#;
        assert!(serde_json::from_slice::<Settings>(text).is_err());
        let s = Settings::rescue(text).unwrap();
        assert_eq!((s.theme, s.appearance), (3, theme::Appearance::System));
        assert_eq!(s.side_width, DEFAULT_SIDEBAR);
        assert_eq!(s.shortcuts["New Tab"], "cmd-y");
        for text in ["", "[]", "{\"theme\":3"] {
            assert!(Settings::rescue(text.as_bytes()).is_none(), "{text}");
        }
    }
    #[::core::prelude::v1::test]
    fn another_theme_is_for_the_dark_only_when_asked_for() {
        let [found, departures] = ["Found", "Departures"].map(|n| theme::index(n).unwrap());
        // From before there was a choice: one theme, and what macOS is set to.
        let mut s: Settings = serde_json::from_str(r#"{"theme":3}"#).unwrap();
        s.normalize();
        assert_eq!((s.night, s.appearance), (None, theme::Appearance::System));
        assert_eq!((s.theme_in(false), s.theme_in(true)), (3, 3));
        s.set_theme(found, true);
        assert_eq!((s.theme, s.night), (found, None));
        s.night = Some(found);
        s.set_theme(departures, true);
        assert_eq!((s.theme_in(false), s.theme_in(true)), (found, departures));
        s.appearance = theme::Appearance::Dark;
        let mut read: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        read.normalize();
        assert_eq!((read.theme, read.night), (found, Some(departures)));
        assert_eq!(read.appearance, theme::Appearance::Dark);
        // A theme of a later version.
        read.night = Some(9999);
        read.normalize();
        assert_eq!(read.night, None);
    }
    #[::core::prelude::v1::test]
    fn what_a_saved_theme_changed_stays_with_it() {
        let mut s = Settings::default();
        s.touches.accent = Some(0x20895b);
        s.wear(2, false);
        assert_eq!((s.theme, s.touches.accent), (2, Some(0x20895b)));
        s.saved_themes.push(theme::Preset {
            name: "Fern".into(),
            theme: 2,
            touches: s.touches,
        });
        s.wear(3, false);
        assert_eq!((s.theme, s.touches), (3, Default::default()));
    }
    #[::core::prelude::v1::test]
    fn a_cleared_history_stays_cleared() {
        let mut layout = customize::Layout::default();
        layout.visit(Path::new("/projects"));
        // The first launch with a history takes over what the sidebar knows.
        assert_eq!(remembered(None, &layout).len(), 1);
        assert!(remembered(Some(b"[]"), &layout).is_empty());
        let saved = br#"[{"path": "/a", "count": 2, "last": 5}]"#;
        let all = remembered(Some(saved), &layout);
        assert_eq!((all.len(), all[0].1.count), (1, 2));
    }
    #[::core::prelude::v1::test]
    fn only_a_first_launch_is_welcomed() {
        assert_eq!(Settings::default().welcome, Some(0));
        // From a version that had no introduction yet.
        let old: Settings = serde_json::from_str(r#"{"theme": 3}"#).unwrap();
        assert_eq!((old.welcome, old.theme), (None, 3));
        let midway = serde_json::to_string(&Settings::default()).unwrap();
        let midway: Settings = serde_json::from_str(&midway).unwrap();
        assert_eq!(midway.welcome, Some(0));
    }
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
        s.folders.insert(
            b.into(),
            Patch {
                reset: true,
                ..Default::default()
            },
        );
        assert!(s.source(b) == Source::Global);
        // Customizing a reset folder gives it its own view again instead of staying Global.
        let mut custom = s.get(b);
        custom.mode = 2;
        s.set(b.into(), custom);
        assert!(s.source(b) == Source::Own);
    }
    #[::core::prelude::v1::test]
    fn settings_of_another_version_still_open() {
        let s: Settings = serde_json::from_str(r#"{"theme": 3, "gone": 1}"#).unwrap();
        assert_eq!((s.theme, s.side_width), (3, 210.));
        assert_eq!(s.shelf_action, ShelfAction::Ask);
    }
    #[::core::prelude::v1::test]
    fn shelf_transfer_preference_survives_restart() {
        for shelf_action in [ShelfAction::Ask, ShelfAction::Copy, ShelfAction::Move] {
            let s = Settings {
                shelf_action,
                ..Default::default()
            };
            let saved = serde_json::to_vec(&s).unwrap();
            let loaded: Settings = serde_json::from_slice(&saved).unwrap();
            assert_eq!(loaded.shelf_action, shelf_action);
        }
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
    #[::core::prelude::v1::test]
    fn folder_size_modes_and_always_hidden_persist_and_compose() {
        let mut s = Settings::default();
        assert_eq!(s.folder_sizes(), FolderSizes::Off);
        assert_eq!(s.hidden_for(s.base), listing::Hidden::None);

        s.set_folder_sizes(FolderSizes::Estimated);
        assert!(s.sizes && s.estimate_sizes);
        assert_eq!(s.folder_sizes(), FolderSizes::Estimated);

        s.set_folder_sizes(FolderSizes::Exact);
        assert!(s.sizes && !s.estimate_sizes);
        assert_eq!(s.folder_sizes(), FolderSizes::Exact);

        s.set_folder_sizes(FolderSizes::Off);
        assert!(!s.sizes);
        assert_eq!(s.folder_sizes(), FolderSizes::Off);

        // Older settings.json with only "sizes": true stays Exact.
        let legacy: Settings = serde_json::from_str(r#"{"sizes": true}"#).unwrap();
        assert_eq!(legacy.folder_sizes(), FolderSizes::Exact);
        assert_eq!(legacy.always_hidden, AlwaysHidden::Off);

        s.set_hidden_mode(AlwaysHidden::Dotfiles);
        assert_eq!(s.hidden_mode(), AlwaysHidden::Dotfiles);
        assert!(!s.base.hidden);
        assert_eq!(s.hidden_for(s.base), listing::Hidden::Dotfiles);
        let mut o = s.base;
        o.hidden = true;
        assert_eq!(s.hidden_for(o), listing::Hidden::All);

        s.set_hidden_mode(AlwaysHidden::All);
        assert_eq!(s.hidden_mode(), AlwaysHidden::All);
        assert!(s.base.hidden);
        assert_eq!(s.hidden_for(s.base), listing::Hidden::All);

        s.set_hidden_mode(AlwaysHidden::Off);
        assert_eq!(s.hidden_mode(), AlwaysHidden::Off);
        assert!(!s.base.hidden);
        assert_eq!(s.hidden_for(s.base), listing::Hidden::None);

        // Older 4-column settings.json upgrades cleanly with Last Opened & Times Opened added.
        let legacy_cols: Settings = serde_json::from_str(
            r#"{"base":{"columns":[
                {"field":1,"width":180,"on":true},
                {"field":2,"width":160,"on":false},
                {"field":3,"width":90,"on":true},
                {"field":4,"width":140,"on":true}
            ]}}"#,
        )
        .unwrap();
        assert_eq!(legacy_cols.base.columns.len(), FIELDS.len() - 1);
        assert_eq!(legacy_cols.base.columns[0].width, 180.);
        assert!(
            legacy_cols
                .base
                .columns
                .iter()
                .any(|c| c.field == 5 && !c.on)
        );
        assert!(
            legacy_cols
                .base
                .columns
                .iter()
                .any(|c| c.field == 6 && !c.on)
        );
    }
    #[::core::prelude::v1::test]
    fn the_list_of_projects_has_columns_of_its_own() {
        // From before there were any: as folders show theirs, after its own.
        let mut s: Settings = serde_json::from_str(
            r#"{"base":{"columns":[{"field":3,"width":99,"on":true},{"field":1,"width":180,"on":false}]}}"#,
        )
        .unwrap();
        s.normalize();
        let shown = |s: &Settings| -> Vec<usize> {
            let on = s.project_list.columns.iter().filter(|c| c.on);
            on.map(|c| c.field).collect()
        };
        assert_eq!(shown(&s), [BRANCH, CHANGES, LOCATION, 3, 4]);
        assert_eq!(s.project_list.columns.len(), CHANGES);
        // From then on neither changes the other.
        let folders = s.base;
        toggle(&mut s.project_list.columns, BRANCH);
        toggle(&mut s.project_list.columns, 1);
        move_column(&mut s.project_list.columns, LOCATION, 0);
        s.project_list.sort = Some((CHANGES, false));
        toggle(&mut s.base.columns, 4);
        let mut read: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        read.normalize();
        assert_eq!(shown(&read), [LOCATION, CHANGES, 3, 1, 4]);
        assert_eq!(read.project_list, s.project_list);
        toggle(&mut s.base.columns, 4);
        assert_eq!(s.base, folders);
    }
    #[::core::prelude::v1::test]
    fn columns_nobody_knows_do_not_break_the_list_of_projects() {
        let mut s: Settings = serde_json::from_str(
            r#"{"project_list":{"sort":[42,true],"columns":[
                {"field":9,"width":5000,"on":true},{"field":77,"width":80,"on":true},
                {"field":0,"width":80,"on":true},{"field":3,"width":-4,"on":true},
                {"field":9,"width":90,"on":false}]}}"#,
        )
        .unwrap();
        s.normalize();
        let list = &s.project_list;
        assert_eq!(list.sort, None);
        let on: Vec<_> = list.columns.iter().filter(|c| c.on).collect();
        assert_eq!(on.iter().map(|c| (c.field, c.width)).collect::<Vec<_>>(), [(9, 600.), (3, 0.)]);
        let mut all: Vec<_> = list.columns.iter().map(|c| c.field).collect();
        all.sort();
        assert_eq!(all, (1..=CHANGES).collect::<Vec<_>>());
    }
    #[::core::prelude::v1::test]
    fn custom_shortcuts_persist_and_reset_cleanly() {
        let mut s = Settings::default();
        s.set_shortcut("Rename", "f2");
        s.set_shortcut("New Tab", "");
        s.set_shortcut("Copy", "cmd-c");
        assert_eq!(s.shortcuts.get("Rename").map(String::as_str), Some("f2"));
        assert_eq!(s.shortcuts.get("New Tab").map(String::as_str), Some(""));
        assert!(!s.shortcuts.contains_key("Copy"));

        let json = serde_json::to_string(&s).unwrap();
        let mut loaded: Settings = serde_json::from_str(&json).unwrap();
        loaded.normalize();
        assert_eq!(loaded.shortcuts, s.shortcuts);

        loaded.set_shortcut("Rename", "");
        assert!(!loaded.shortcuts.contains_key("Rename"));
        loaded.reset_shortcuts();
        assert!(loaded.shortcuts.is_empty());
    }
    #[::core::prelude::v1::test]
    fn developer_builds_keep_their_own_data_directory() {
        let base = PathBuf::from("/Users/test");
        assert_eq!(
            data_dir_for(base.clone(), Some("app.found")),
            PathBuf::from("/Users/test/Library/Application Support/app.found")
        );
        assert_eq!(
            data_dir_for(base.clone(), Some("app.found.dev")),
            PathBuf::from("/Users/test/Library/Application Support/app.found.dev")
        );
        assert_eq!(
            data_dir_for(base.clone(), None),
            PathBuf::from("/Users/test/Library/Application Support/app.found")
        );
        assert_eq!(
            data_dir_for(base, Some("../bad")),
            PathBuf::from("/Users/test/Library/Application Support/app.found")
        );
    }
}
