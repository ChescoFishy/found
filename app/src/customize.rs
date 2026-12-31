//! Window-independent layout. Sidebar references never double as file drags.
use super::*;
use platform::Disk;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use view::{col, row, symbol};

mod editor;
mod marks;
mod places;
mod toolbar;
pub(crate) use marks::Side;
pub(crate) use places::moves;
use places::{sidebar_corner, sidebar_selection};

const FAVORITES: u64 = 0;
const MOST_USED: u64 = 1;
const LOCATIONS: u64 = 2;
// Earlier versions assigned 3 and up to user-created sections.
const PROJECTS: u64 = u64::MAX;
fn custom_section(id: u64) -> bool {
    id > LOCATIONS && id != PROJECTS
}
const COUNTS: [usize; 5] = [3, 5, 8, 10, 15];
/// Folders asked about each time Found comes to the front. A slow disk behind
/// one of them should not hold up hundreds.
const PROBES: usize = 60;

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct Place {
    path: PathBuf,
    label: String,
    icon: String,
    color: usize,
    hidden: bool,
}
impl Place {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }
    fn title(&self, disks: &[Disk]) -> String {
        if !self.label.is_empty() {
            return self.label.clone();
        }
        if self.path == trash_path() {
            return tr("Trash");
        }
        match disks.iter().find(|d| d.path == self.path) {
            Some(disk) => disk.name.clone(),
            None => paths::shown(&self.path),
        }
    }
    fn symbol<'a>(&'a self, disks: &'a [Disk]) -> &'a str {
        if !self.icon.is_empty() {
            return &self.icon;
        }
        if let Some(disk) = disks.iter().find(|d| d.path == self.path) {
            return disk.symbol;
        }
        place_symbol(&self.path)
    }
    /// The color someone gave it, or none for the theme's own.
    fn color(&self) -> Option<Rgba> {
        let color = platform::tags::COLORS.get(self.color)?;
        (self.color > 0).then(|| rgb(*color))
    }
}
/// The symbol of a command in the toolbar, or of a way to view a folder.
pub fn command_symbol(cmd: &str) -> Option<&'static str> {
    toolbar::command_symbol(cmd)
}
pub fn place_symbol(path: &Path) -> &'static str {
    standard_symbol(path).unwrap_or(if is_volume(path) {
        "externaldrive"
    } else {
        "folder"
    })
}
/// Folders that macOS makes have a symbol of their own.
fn standard_symbol(path: &Path) -> Option<&'static str> {
    if path == trash_path() {
        return Some("trash");
    }
    if path == cloud_path() {
        return Some("icloud");
    }
    if path == Path::new("/Applications") {
        return Some("square.grid.2x2");
    }
    match path.strip_prefix(home_dir()).ok()?.to_str()? {
        "" => Some("house"),
        "Desktop" => Some("menubar.dock.rectangle"),
        "Documents" => Some("doc"),
        "Downloads" => Some("arrow.down.circle"),
        "Pictures" => Some("photo"),
        "Movies" => Some("film"),
        "Music" => Some("music.note"),
        _ => None,
    }
}
/// What stands before the name of a folder in a tab.
pub fn tab_symbol(path: &Path) -> &'static str {
    standard_symbol(path).unwrap_or("folder")
}
fn trash_path() -> &'static Path {
    static TRASH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    TRASH.get_or_init(|| home_dir().join(".Trash"))
}
pub fn trash() -> PathBuf {
    trash_path().to_path_buf()
}
fn cloud_path() -> &'static Path {
    static CLOUD: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    CLOUD.get_or_init(|| home_dir().join("Library/Mobile Documents/com~apple~CloudDocs"))
}
fn cloud() -> PathBuf {
    cloud_path().to_path_buf()
}
fn is_volume(p: &Path) -> bool {
    p.parent() == Some(Path::new("/Volumes"))
}
fn automatic(p: &Path) -> bool {
    p == Path::new("/") || p == trash_path() || p == cloud_path() || is_volume(p)
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct Section {
    id: u64,
    label: String,
    hidden: bool,
    collapsed: bool,
    items: Vec<Place>,
}
impl Section {
    fn new(id: u64, paths: Vec<PathBuf>) -> Self {
        Self {
            id,
            items: paths.into_iter().map(Place::new).collect(),
            ..Self::default()
        }
    }
    fn title(&self) -> String {
        if self.label.is_empty() {
            tr(match self.id {
                FAVORITES => "Favorites",
                MOST_USED => "Most Used",
                LOCATIONS => "Locations",
                PROJECTS => "Projects",
                _ => "New Section",
            })
        } else {
            self.label.clone()
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
struct Visits {
    count: u32,
    last: u64,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
enum IconStyle {
    Outline,
    Filled,
    Tile,
    #[default]
    #[serde(other)]
    Theme,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Layout {
    sections: Vec<Section>,
    excluded: HashSet<PathBuf>,
    visits: HashMap<PathBuf, Visits>,
    count: usize,
    size: i8,
    spacing: i8,
    style: IconStyle,
    toolbar: toolbar::Toolbar,
}
impl Default for Layout {
    fn default() -> Self {
        let h = home();
        let places = vec![
            "/Applications".into(),
            h.clone(),
            h.join("Desktop"),
            h.join("Documents"),
            h.join("Downloads"),
            h.join("Pictures"),
        ];
        Self {
            sections: vec![
                Section::new(FAVORITES, places),
                Section::new(MOST_USED, vec![]),
                Section::new(LOCATIONS, vec![trash()]),
                Section::new(PROJECTS, vec![]),
            ],
            excluded: Default::default(),
            visits: Default::default(),
            size: 0,
            spacing: 0,
            style: IconStyle::Theme,
            count: 5,
            toolbar: Default::default(),
        }
    }
}
impl Layout {
    // Import the old standalone section only once. The layout owns it from then on.
    pub fn include_projects(&mut self, hidden: bool, collapsed: bool) -> bool {
        if self.section(PROJECTS).is_none() {
            self.sections.push(Section {
                hidden,
                collapsed,
                ..Section::new(PROJECTS, vec![])
            });
            return true;
        }
        false
    }
    pub fn shows_projects(&self) -> bool {
        self.section(PROJECTS).is_some_and(|s| !s.hidden)
    }
    pub fn toggle_projects(&mut self) {
        if let Some(s) = self.section_mut(PROJECTS) {
            s.hidden ^= true;
        }
    }
    /// Put right what an older version or someone's own editing left out. Other
    /// code relies on these sections being there.
    pub fn normalize(&mut self) {
        let mut seen = HashSet::new();
        self.sections.retain(|s| seen.insert(s.id));
        let mut placed = HashSet::new();
        for s in &mut self.sections {
            s.items
                .retain(|p| p.path.is_absolute() && placed.insert(p.path.clone()));
            for p in &mut s.items {
                p.color = p.color.min(platform::tags::COLORS.len() - 1)
            }
        }
        for s in [FAVORITES, MOST_USED, LOCATIONS] {
            if !seen.contains(&s) {
                let at = (s as usize).min(self.sections.len());
                self.sections.insert(at, Section::new(s, vec![]))
            }
        }
        if let Some(s) = self.section_mut(LOCATIONS) {
            for (at, path) in [(0, PathBuf::from("/")), (usize::MAX, trash())] {
                if !placed.contains(&path) {
                    s.items.insert(at.min(s.items.len()), Place::new(path))
                }
            }
        }
        self.include_projects(false, false);
        self.size = self.size.clamp(-1, 1);
        self.spacing = self.spacing.clamp(-1, 1);
        if !COUNTS.contains(&self.count) {
            self.count = 5
        }
        self.toolbar.normalize()
    }
    fn section(&self, id: u64) -> Option<&Section> {
        self.sections.iter().find(|s| s.id == id)
    }
    fn section_mut(&mut self, id: u64) -> Option<&mut Section> {
        self.sections.iter_mut().find(|s| s.id == id)
    }
    /// What someone called a place, if they did.
    pub fn name_of(&self, path: &Path) -> Option<String> {
        let label = &self.item(path)?.label;
        (!label.is_empty()).then(|| label.clone())
    }
    fn item(&self, path: &Path) -> Option<&Place> {
        self.sections
            .iter()
            .flat_map(|s| &s.items)
            .find(|p| p.path == path)
    }
    fn item_mut(&mut self, path: &Path) -> Option<&mut Place> {
        self.sections
            .iter_mut()
            .flat_map(|s| &mut s.items)
            .find(|p| p.path == path)
    }
    fn take(&mut self, path: &Path) -> Option<Place> {
        self.sections.iter_mut().find_map(|s| {
            let i = s.items.iter().position(|p| p.path == path)?;
            Some(s.items.remove(i))
        })
    }
    fn place(&mut self, paths: Vec<PathBuf>, section: u64, before: Option<&Path>) {
        if matches!(section, MOST_USED | PROJECTS) || self.section(section).is_none() {
            return;
        }
        let mut placed = HashSet::new();
        let mut items = vec![];
        for path in paths {
            if !placed.insert(path.clone()) {
                continue;
            }
            let mut place = self.take(&path).unwrap_or_else(|| Place::new(path));
            place.hidden = false;
            items.push(place);
        }
        if items.is_empty() {
            return;
        }
        let s = self.section_mut(section).unwrap();
        s.hidden = false;
        s.collapsed = false;
        let i = s
            .items
            .iter()
            .position(|p| Some(p.path.as_path()) == before)
            .unwrap_or(s.items.len());
        s.items.splice(i..i, items);
    }
    fn include(&mut self, paths: &[PathBuf]) {
        for path in paths {
            if self.item(path).is_some() {
                continue;
            }
            if let Some(s) = self.section_mut(LOCATIONS) {
                let index =
                    s.items.len() - usize::from(s.items.last().is_some_and(|p| p.path == trash()));
                s.items.insert(index, Place::new(path.clone()));
            }
        }
    }
    fn ranked(&self, min: u32) -> Vec<&PathBuf> {
        use std::cmp::Reverse;
        let time = now();
        let mut rows = self
            .visits
            .iter()
            .filter(|(_, v)| v.count >= min)
            .collect::<Vec<_>>();
        rows.sort_by_cached_key(|(path, v)| {
            let score =
                found_core::fuzzy::frecency_score(v.count, time.saturating_sub(v.last) as i64);
            (Reverse((score, v.count, v.last)), *path)
        });
        rows.into_iter().map(|(p, _)| p).collect()
    }
    pub fn visit_stats(&self) -> impl Iterator<Item = (PathBuf, found_core::access::Stats)> + '_ {
        self.visits.iter().map(|(p, v)| {
            (
                p.clone(),
                found_core::access::Stats {
                    count: v.count,
                    last_ms: (v.last as i64).saturating_mul(1000),
                },
            )
        })
    }
    pub fn visit(&mut self, path: &Path) {
        if !path.is_absolute() {
            return;
        }
        let record = self.visits.entry(path.into()).or_default();
        record.count = record.count.saturating_add(1);
        record.last = now();
        if self.visits.len() > 200 {
            let keep = self
                .ranked(1)
                .into_iter()
                .take(200)
                .cloned()
                .collect::<HashSet<_>>();
            self.visits.retain(|p, _| keep.contains(p));
        }
    }
    fn most_used(&self, missing: &HashSet<PathBuf>) -> Vec<Place> {
        let visible = self
            .sections
            .iter()
            .filter(|s| !s.hidden)
            .flat_map(|s| &s.items)
            .filter(|p| !p.hidden)
            .map(|p| &p.path)
            .collect::<HashSet<_>>();
        self.ranked(2)
            .into_iter()
            .filter(|p| {
                !visible.contains(*p) && !missing.contains(*p) && !self.excluded.contains(*p)
            })
            .take(self.count)
            .map(|p| {
                self.item(p)
                    .cloned()
                    .unwrap_or_else(|| Place::new(p.clone()))
            })
            .collect()
    }
    /// Folders someone keeps in the sidebar, for the palette to mark.
    pub fn is_favorite(&self, path: &Path) -> bool {
        let shown = self.sections.iter().filter(|s| !s.hidden);
        shown
            .flat_map(|s| &s.items)
            .any(|p| !p.hidden && p.path == path)
    }
    pub fn places(&self) -> Vec<PathBuf> {
        let mut seen = HashSet::new();
        self.ranked(1)
            .into_iter()
            .chain(
                self.sections
                    .iter()
                    .filter(|s| !s.hidden)
                    .flat_map(|s| &s.items)
                    .filter(|p| !p.hidden)
                    .map(|p| &p.path),
            )
            .filter(|p| seen.insert(*p))
            .cloned()
            .collect()
    }
    /// Folders shown in the macOS Dock menu: top recent/favorite folders sorted
    /// alphabetically by display name, just like Finder's Dock menu.
    pub fn dock_folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = self
            .places()
            .into_iter()
            .filter(|p| *p != trash() && *p != Path::new("/"))
            .take(10)
            .collect();
        folders.sort_by_cached_key(|p| {
            let shown = paths::shown(p);
            (found_core::name::sort_key(&shown), p.clone())
        });
        folders
    }
    pub fn ranked_places(&self) -> Vec<(PathBuf, i32)> {
        let time = now();
        self.places()
            .into_iter()
            .map(|p| {
                let score = self.visits.get(&p).map_or(0, |v| {
                    found_core::fuzzy::frecency_score(v.count, time.saturating_sub(v.last) as i64)
                });
                (p, score)
            })
            .collect()
    }
    pub fn was_visited(&self, path: &Path) -> bool {
        self.visits.contains_key(path)
    }
    fn count_in(&mut self, visits: impl IntoIterator<Item = (PathBuf, Visits)>) {
        for (p, v) in visits {
            let target = self.visits.entry(p).or_default();
            target.count = target.count.saturating_add(v.count);
            target.last = target.last.max(v.last)
        }
    }
    pub fn toolbar_hidden(&self) -> bool {
        self.toolbar.hidden
    }
    pub fn moved(&mut self, moves: &load::Moves) {
        let follow = |p: &Path| moves.place(p);
        // A shortcut already at the destination wins. Remove the obsolete
        // reference instead of scheduling discovery of the same move again.
        let mut occupied = self
            .sections
            .iter()
            .flat_map(|s| &s.items)
            .filter(|p| follow(&p.path).is_none())
            .map(|p| p.path.clone())
            .collect::<HashSet<_>>();
        for s in &mut self.sections {
            s.items.retain_mut(|p| {
                if let Some(next) = follow(&p.path) {
                    if !occupied.insert(next.clone()) {
                        return false;
                    }
                    p.path = next
                }
                true
            })
        }
        self.excluded = self
            .excluded
            .drain()
            .map(|p| follow(&p).unwrap_or(p))
            .collect();
        let visits = std::mem::take(&mut self.visits);
        self.count_in(
            visits
                .into_iter()
                .map(|(p, v)| (follow(&p).unwrap_or(p), v)),
        );
        for item in &mut self.toolbar.items {
            if let toolbar::Tool::Folder(p) = item
                && let Some(next) = follow(p)
            {
                *p = next
            }
        }
        // Two shortcuts can have become one.
        self.toolbar.normalize()
    }
}
/// What becomes of the visits when a layout is put back.
#[derive(Clone, Copy)]
enum History {
    /// They go on: undoing a rename is not a reason to forget them.
    Keep,
    /// Clearing them is undone: the old ones count together with the new.
    Join,
    Clear,
}
/// A sidebar and toolbar to go back to.
#[derive(Clone)]
pub struct Kept {
    layout: Layout,
    history: History,
    name: &'static str,
}
impl Kept {
    fn new(before: Layout, now: &Layout) -> Self {
        let toolbar = before.toolbar != now.toolbar;
        Self {
            history: if before.visits == now.visits {
                History::Keep
            } else {
                History::Join
            },
            name: if toolbar {
                "Customize Toolbar"
            } else {
                "Edit Sidebar"
            },
            layout: before,
        }
    }
    pub fn name(&self) -> &'static str {
        self.name
    }
    pub fn moved(&mut self, moves: &load::Moves) {
        self.layout.moved(moves)
    }
    /// Put it back and return what was there. Folding a section is no edit, so
    /// sections stay as open as they are.
    pub fn restore(self, now: &mut Layout) -> Self {
        let mut back = self.layout;
        for s in &mut back.sections {
            if let Some(shown) = now.section(s.id) {
                s.collapsed = shown.collapsed
            }
        }
        let visits = match self.history {
            History::Clear => HashMap::new(),
            _ => now.visits.clone(),
        };
        match self.history {
            History::Join => back.count_in(visits),
            _ => back.visits = visits,
        }
        Self {
            layout: std::mem::replace(now, back),
            history: match self.history {
                History::Keep => History::Keep,
                History::Join => History::Clear,
                History::Clear => History::Join,
            },
            name: self.name,
        }
    }
}
impl Browser {
    fn layout_edit(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Layout)) {
        let before = self.settings.layout.clone();
        change(&mut self.settings.layout);
        if before == self.settings.layout {
            return;
        }
        let kept = Kept::new(before, &self.settings.layout);
        self.remember(operations::Work::Layout(Box::new(kept)), cx);
        self.save(cx);
        // What was added has not been looked for yet.
        self.scan_places(cx);
        cx.notify()
    }
}
#[derive(Default)]
pub struct Editor {
    selection: places::Selection,
    marks: marks::Marks,
    scroll: ScrollHandle,
    /// What is being named, in the sidebar itself or in its editor.
    naming: Option<places::Selection>,
    /// A new section: naming it belongs to making it, so undo takes both.
    fresh: bool,
    /// Where the pointer was when a popover was asked for.
    at: Point<Pixels>,
    /// The popover came from the editor and leads back to it.
    from_editor: bool,
    missing: HashSet<PathBuf>,
    disks: Vec<Disk>,
    /// The free and the whole size of the disks in this Mac or plugged into it.
    room: HashMap<PathBuf, (u64, u64)>,
    /// Most Used as last shown. It waits to change while the pointer is there.
    used: Vec<PathBuf>,
    used_at: Option<Instant>,
    used_dirty: bool,
    hovered: bool,
    watch: Option<platform::Cancellation>,
    scan: u64,
}
impl Editor {
    pub fn new(layout: &Layout) -> Self {
        // A disk from last time may be gone. It shows once it is found.
        let places = layout.sections.iter().flat_map(|s| &s.items);
        let disks = places.filter(|p| is_volume(&p.path));
        Self {
            missing: disks.map(|p| p.path.clone()).collect(),
            used_dirty: true,
            ..Self::default()
        }
    }
    pub fn invalidate_used(&mut self) {
        self.used_dirty = true;
    }
    pub fn disks(&self) -> &[Disk] {
        &self.disks
    }
    /// What is open belongs to Edit Sidebar and leads back to it.
    pub fn in_editor(&self) -> bool {
        self.from_editor
    }
    pub fn at(&self) -> Point<Pixels> {
        self.at
    }
    pub fn is_missing(&self, path: &Path) -> bool {
        self.missing.contains(path)
    }
}
pub fn is_panel(panel: &str) -> bool {
    matches!(
        panel,
        "Edit Sidebar" | "Icon and Color" | "Customize Toolbar" | "Reset the sidebar?"
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn ranking_excludes_pins_and_pool_merges_on_move() {
        let mut l = Layout::default();
        let a = Path::new("/a");
        let b = Path::new("/b");
        l.visit(a);
        l.visit(b);
        l.visit(a);
        let missing = HashSet::new();
        assert_eq!(l.most_used(&missing)[0].path, a);
        l.place(vec![a.into(), b.into()], FAVORITES, None);
        assert!(l.most_used(&missing).is_empty());
        l.moved(&load::Moves::new(&vec![(a.into(), b.into())], vec![]));
        assert!(l.item(a).is_none());
        assert!(l.item(b).is_some());
        assert_eq!(l.visits[b].count, 3);
        let folder = |p: &Path| toolbar::Tool::Folder(p.into());
        l.toolbar.items = vec![folder(a), folder(b)];
        l.moved(&load::Moves::new(&vec![(a.into(), b.into())], vec![]));
        assert_eq!(l.toolbar.items, [folder(b)]);
    }
    #[::core::prelude::v1::test]
    fn a_swap_keeps_both_shortcuts_and_their_visits() {
        let mut l = Layout::default();
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        l.place(vec![a.into(), b.into()], FAVORITES, None);
        l.item_mut(a).unwrap().color = 4;
        l.visit(a);
        l.visit(b);
        l.visit(b);
        let pairs: operations::Pairs = vec![(a.into(), b.into()), (b.into(), a.into())];
        l.moved(&load::Moves::new(&pairs, vec![]));
        assert_eq!(l.item(b).unwrap().color, 4);
        assert_eq!((l.visits[a].count, l.visits[b].count), (2, 1));
    }
    #[::core::prelude::v1::test]
    fn moving_preserves_color_and_uniqueness() {
        let mut l = Layout::default();
        let a = Path::new("/a");
        l.place(vec![a.into()], FAVORITES, None);
        l.item_mut(a).unwrap().color = 4;
        l.place(vec![a.into(), a.into()], LOCATIONS, Some(&trash()));
        assert_eq!(
            l.section(LOCATIONS)
                .unwrap()
                .items
                .iter()
                .filter(|p| p.path == a)
                .count(),
            1
        );
        assert_eq!(l.item(a).unwrap().color, 4);
        l.place(vec![a.into()], MOST_USED, None);
        assert_eq!(l.section(MOST_USED).unwrap().items.len(), 0);
    }
    #[::core::prelude::v1::test]
    fn damaged_layouts_are_put_right() {
        let mut l: Layout = serde_json::from_str(
            r#"{"sections": [{"id": 7, "items": [{"path": "/a", "color": 99}, {"path": "/a"}, {"path": "b"}]},
                {"id": 7}], "size": 9, "count": 4}"#,
        )
        .unwrap();
        l.normalize();
        assert_eq!(l.sections.len(), 5);
        assert_eq!(l.section(7).unwrap().items.len(), 1);
        assert!(l.item(Path::new("/")).is_some() && l.item(&trash()).is_some());
        assert_eq!((l.size, l.count), (1, 5));
        let before = l.clone();
        l.normalize();
        assert!(l == before);
    }
}
