//! The command palette: folders and files you go to, what is in this folder,
//! and every command that would do something now, in one list by what you type.
use super::*;
use found_core::fuzzy;
use std::borrow::Cow;
use std::cmp::Reverse;
use theme::look;
use unicode_segmentation::UnicodeSegmentation;
use view::*;

/// Of each sort no more than these are kept.
const MOST: usize = 60;
/// While another sort follows, so it can be seen that it does.
const FEW: usize = 6;
const ROW: f32 = 30.;
const INPUT_HEIGHT: f32 = 50.;
const FOOTER_HEIGHT: f32 = 30.;
const PAD: f32 = 6.;
const MOST_ROWS: usize = 13;

/// As high as its rows, as long as whole ones fit into the window.
fn palette_height(window_height: f32, rows: usize) -> f32 {
    let frame = INPUT_HEIGHT + 2. * PAD + FOOTER_HEIGHT + 2.;
    let room = ((window_height - 96. - frame) / ROW).floor().max(1.);
    frame + room.min(rows.clamp(1, MOST_ROWS) as f32) * ROW
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sort {
    Folders,
    Files,
    Commands,
    Themes,
}
const SORTS: [(Sort, &str); 4] = [
    (Sort::Folders, "Folders"),
    (Sort::Files, "Files"),
    (Sort::Commands, "Commands"),
    (Sort::Themes, "Themes"),
];
#[derive(Clone, Debug, PartialEq)]
enum Target {
    Folder(PathBuf),
    File(PathBuf),
    Command(&'static str),
    Theme(&'static str),
    /// Look for what was typed in everything below this folder.
    Search(String),
}
impl Target {
    fn sort(&self) -> Sort {
        match self {
            Self::Folder(_) => Sort::Folders,
            Self::File(_) => Sort::Files,
            Self::Command(_) | Self::Search(_) => Sort::Commands,
            Self::Theme(_) => Sort::Themes,
        }
    }
    fn path(&self) -> Option<&Path> {
        match self {
            Self::Folder(p) | Self::File(p) => Some(p),
            _ => None,
        }
    }
}
#[derive(Clone)]
struct Candidate {
    title: String,
    /// Where it is, if that is not here.
    detail: String,
    symbol: &'static str,
    target: Target,
    score: i32,
    /// Opened or visited before. Only these are offered before typing.
    used: bool,
    /// Other names someone could look for.
    names: Vec<String>,
}
impl Candidate {
    fn new(title: String, target: Target, symbol: &'static str, score: i32) -> Self {
        Self {
            title,
            detail: String::new(),
            symbol,
            target,
            score,
            used: false,
            names: vec![],
        }
    }
}
#[derive(Clone)]
struct Match {
    candidate: Candidate,
    positions: Vec<u32>,
    score: i32,
}
enum Row {
    Head(&'static str),
    Item(Match),
}
#[derive(Default)]
pub struct Palette {
    /// What the rows are for, or will be once `ranking` is done.
    query: Option<String>,
    rows: Vec<Row>,
    revision: u64,
    /// The state of the pane the rows were made from.
    ticket: u64,
    cursor: usize,
    /// A temporary override for this window only, cleared when the selection changes.
    pub preview_theme: Option<usize>,
    scroll: UniformListScrollHandle,
    ranking: Option<Task<()>>,
    /// Return can come before the rows do. It holds for this query only, so
    /// it never runs what stood first for the one before.
    activate: Option<bool>,
}
impl Palette {
    fn chosen(&self) -> Option<&Match> {
        match self.rows.get(self.cursor)? {
            Row::Item(m) => Some(m),
            Row::Head(_) => None,
        }
    }
    fn select(&mut self, row: usize) {
        if self.cursor != row {
            self.preview_theme = None;
            self.cursor = row;
        }
    }
    fn toggle_preview(&mut self, name: &str) {
        self.preview_theme = if self.preview_theme.is_some() {
            None
        } else {
            theme::index(name)
        };
    }
    /// To the next row that can be chosen, from the last one to the first.
    fn step(&mut self, down: bool) {
        let count = self.rows.len();
        let mut at = self.cursor;
        for _ in 0..count {
            at = (at + if down { 1 } else { count - 1 }) % count;
            if matches!(self.rows[at], Row::Item(_)) {
                break;
            }
        }
        self.select(at);
        // With what is above it, the heading of the first is on show again.
        let seen = if at == 1 { 0 } else { at };
        self.scroll.scroll_to_item(seen, ScrollStrategy::Nearest)
    }
}

/// For commands that are not in the toolbar.
const SYMBOLS: &[(&str, &str)] = &[
    ("About Found", "info.circle"),
    ("Check for Updates", "arrow.down.circle"),
    ("Settings", "gearshape"),
    ("Routines", "wand.and.stars"),
    ("Hide Found", "eye.slash"),
    ("Hide Others", "eye.slash"),
    ("Show All", "macwindow.on.rectangle"),
    ("Quit Found", "power"),
    ("Open", "arrow.up.forward.app"),
    ("Close", "xmark"),
    ("Reopen Closed Tab", "arrow.counterclockwise"),
    ("Remove All Tags", "tag.slash"),
    ("Add to Shelf", "tray.and.arrow.down"),
    ("Copy Shelf Here", "tray.and.arrow.up"),
    ("Move Shelf Here", "tray.and.arrow.up"),
    ("Clear Shelf", "tray"),
    ("Copy to Other Pane", "arrow.right.square"),
    ("Move to Other Pane", "arrow.left.arrow.right"),
    ("Switch Pane", "arrow.right.to.line"),
    ("Swap Panes", "arrow.left.arrow.right.square"),
    ("Open in Other Pane", "rectangle.righthalf.inset.filled"),
    ("Same Folder in Other Pane", "equal.square"),
    ("Compare Panes", "plus.forwardslash.minus"),
    ("Select Differences", "checklist"),
    ("Neighboring Folders", "list.bullet.indent"),
    ("Copy Name", "textformat"),
    ("Copy Path from Home", "house"),
    ("Copy Path from Project", "shippingbox"),
    ("Copy Path from Other Pane", "arrow.turn.up.right"),
    ("Delete Immediately", "xmark.bin"),
    ("Find", "magnifyingglass"),
    ("Select All", "checkmark.circle"),
    ("Actual Size", "1.magnifyingglass"),
    ("Toggle Sidebar", "sidebar.leading"),
    ("Always Show Tab Bar", "menubar.rectangle"),
    ("Show Path Bar", "rectangle.bottomthird.inset.filled"),
    ("Edit Sidebar", "sidebar.squares.leading"),
    ("View Options for This Folder", "slider.horizontal.3"),
    ("Hide Toolbar", "rectangle.topthird.inset.filled"),
    ("Customize Toolbar", "wrench.and.screwdriver"),
    ("Reset Toolbar", "arrow.counterclockwise"),
    ("Back", "chevron.left"),
    ("Forward", "chevron.right"),
    ("Home", "house"),
    ("Desktop", "menubar.dock.rectangle"),
    ("Documents", "doc"),
    ("Downloads", "arrow.down.circle"),
    ("Applications", "square.grid.2x2"),
    ("Go to Copied Path", "doc.on.clipboard"),
    ("Open in Default App", "arrow.up.forward.app"),
    ("Extract Here", "tray.and.arrow.down"),
    ("Extract To", "square.and.arrow.down"),
    ("Minimize", "minus"),
    ("Zoom", "arrow.up.left.and.arrow.down.right"),
    ("Show Next Tab", "arrow.right.square"),
    ("Show Previous Tab", "arrow.left.square"),
    ("Last Tab", "arrow.right.to.line"),
    ("Duplicate Tab", "plus.square.on.square"),
    ("Move Tab to New Window", "macwindow.badge.plus"),
    ("Close Other Tabs", "xmark.square"),
    ("Merge All Windows", "macwindow.on.rectangle"),
    ("Projects", projects::PROJECTS),
    ("Refresh Projects", "arrow.clockwise"),
    ("Find Projects", "magnifyingglass"),
    ("Add Project", "plus"),
    ("Add Scan Folder", "folder.badge.plus"),
    ("Clone Repository", "arrow.down.circle"),
    ("Initialize Repository", "plus.circle"),
    ("New Branch", projects::BRANCH),
    ("New Worktree", projects::WORKTREES),
    ("Switch Branch", projects::BRANCH),
    ("Git Changes", "doc.text.magnifyingglass"),
    ("Show Only Changes", "line.3.horizontal.decrease.circle"),
    ("Git History", "clock"),
    ("Stage Selection", "plus.circle"),
    ("Unstage Selection", "minus.circle"),
    ("Commit Staged", "checkmark.circle"),
    ("Fetch", "arrow.triangle.2.circlepath"),
    ("Pull", "arrow.down.to.line"),
    ("Push", "arrow.up.to.line"),
    ("Open Remote", "globe"),
    ("Open in Editor", "chevron.left.forwardslash.chevron.right"),
    ("Copy Relative Path", "doc.on.doc"),
    ("Repository Cleanup", "arrow.3.trianglepath"),
    ("Developer Settings", "hammer"),
    ("Stop", "stop.circle"),
    ("Show Output", "text.alignleft"),
    ("Set Up Run and Build", "hammer"),
];
fn command_symbol(e: &menu::Entry) -> Option<&'static str> {
    let cmd = e.cmd.trim_end_matches('…');
    let own = || SYMBOLS.iter().find(|s| s.0 == cmd).map(|s| s.1);
    // The names of tags and of what to sort by say little on their own.
    let group = || match e.sub {
        "Tags" => Some("tag"),
        "Sort By" => Some("arrow.up.arrow.down"),
        "Go to Tab" => Some("rectangle.stack"),
        "Appearance" => Some(match cmd {
            "Light" => "sun.max",
            "Dark" => "moon",
            _ => "circle.lefthalf.filled",
        }),
        _ => None,
    };
    customize::command_symbol(cmd).or_else(own).or_else(group)
}
/// What other apps call these, in English and in Spanish.
const NAMES: &[(&str, &[&str], &[&str])] = &[
    (
        "Settings…",
        &["Preferences", "Options"],
        &["Preferencias", "Opciones"],
    ),
    (
        "Routines…",
        &["Rules", "Automation", "Move Files Automatically"],
        &["Reglas", "Automatización", "Mover archivos solos"],
    ),
    (
        "Move to Trash",
        &["Delete", "Remove"],
        &["Eliminar", "Borrar"],
    ),
    ("Delete Immediately…", &["Remove", "Erase"], &["Borrar"]),
    ("Two Panes", &["Split View", "Dual Pane"], &["Dividir"]),
    ("Compare Panes", &["Diff", "Sync"], &["Diferencias"]),
    ("Switch Pane", &["Focus Other Pane"], &["Enfocar"]),
    (
        "Copy Path from Project",
        &["Copy Relative Path"],
        &["Copiar ruta relativa"],
    ),
    (
        "Neighboring Folders…",
        &["Siblings", "Next Folder"],
        &["Hermanas"],
    ),
    ("Open in Terminal", &["Shell", "Console"], &["Consola"]),
    ("Run", &["Start", "Launch", "Dev Server"], &["Iniciar"]),
    ("Build", &["Make"], &["Construir"]),
    (
        "Get Info",
        &["Inspector", "Properties", "Details"],
        &["Propiedades", "Detalles"],
    ),
    ("Quick Look", &["Preview"], &["Previsualizar"]),
    ("Compress", &["Zip", "Archive"], &["Archivar"]),
    (
        "Extract Here",
        &["Unzip", "Unpack"],
        &["Descomprimir", "Desempaquetar"],
    ),
    ("Duplicate", &["Clone"], &["Clonar"]),
    (
        "New Folder",
        &["Create Folder", "mkdir"],
        &["Crear carpeta"],
    ),
    ("New File", &["Create File", "touch"], &["Crear archivo"]),
    (
        "Show Hidden Files",
        &["Dotfiles", "Invisible Files"],
        &["Archivos invisibles"],
    ),
    ("Find", &["Search"], &["Buscar"]),
    (
        "Go to Folder…",
        &["Type Path", "Location"],
        &["Escribir ruta"],
    ),
    ("Enclosing Folder", &["Up", "Parent Folder"], &["Subir"]),
    ("Larger Icons", &["Zoom In", "Bigger"], &["Acercar"]),
    ("Smaller Icons", &["Zoom Out"], &["Alejar"]),
    ("Actual Size", &["Reset Zoom"], &[]),
    ("Light", &["Light Mode", "Day"], &["Modo claro", "Día"]),
    ("Dark", &["Dark Mode", "Night"], &["Modo oscuro", "Noche"]),
    ("as Icons", &["Grid View", "Icon View"], &["Cuadrícula"]),
    ("as List", &["List View", "Table"], &["Tabla"]),
    ("as Columns", &["Column View"], &[]),
    (
        "Toggle Sidebar",
        &["Hide Sidebar", "Show Sidebar"],
        &["Ocultar barra lateral"],
    ),
    ("Check for Updates…", &["Upgrade", "Version"], &["Versión"]),
    ("Quit Found", &["Exit"], &["Cerrar Found"]),
];
/// Offered before anything is typed, if they can do something: with something
/// selected what is done to that, otherwise what a folder is good for.
const FOR_FILES: &[&str] = &[
    "Quick Look",
    "Rename",
    "Copy Path",
    "Duplicate",
    "Compress",
    "Move to Trash",
];
const FOR_FOLDERS: &[&str] = &[
    "New Folder",
    "Open in Terminal",
    "Go to Folder…",
    "Two Panes",
    "Show Hidden Files",
];
/// Commands remembered from last time.
const LATELY: usize = 5;

/// As the list of files shows it.
fn title(e: &Entry) -> Cow<'_, str> {
    let shown = match e.name.strip_suffix(".app") {
        Some(name) if e.is_package => name,
        _ => &e.name,
    };
    if shown.contains(':') {
        shown.replace(':', "/").into()
    } else {
        shown.into()
    }
}
/// What `typed` is worth as the beginning of a word in one of the other names,
/// and which. Letters in order are not enough there.
fn other_name<'a>(typed: &str, names: &'a [String]) -> Option<(i32, &'a str)> {
    let typed = found_core::name::fold(typed);
    let begins = |name: &str| {
        let name = found_core::name::fold(name);
        name.starts_with(&typed) || name.contains(&format!(" {typed}"))
    };
    let named = names.iter().filter(|n| typed.len() > 1 && begins(n));
    let scores = named.filter_map(|n| Some((fuzzy::score_one(&typed, n)?.0 - 14, n.as_str())));
    scores.max_by_key(|(score, _)| *score)
}
/// Whether someone could mean this: what was found is in one piece, or begins
/// where a word does. "orb" is not about "Sort By", though the letters are there.
fn is_meant(typed: &str, title: &str, positions: &[u32]) -> bool {
    let Some(first) = positions.first().map(|p| *p as usize) else {
        return true;
    };
    let letters = title.char_indices().map(|(at, _)| at as u32);
    let found: Vec<_> = letters
        .enumerate()
        .filter(|(_, at)| positions.contains(at))
        .map(|(n, _)| n)
        .collect();
    let before = title.get(..first).and_then(|t| t.chars().next_back());
    let begins = before.is_none_or(|c| !c.is_alphanumeric())
        || before.is_some_and(char::is_lowercase) && title[first..].starts_with(char::is_uppercase);
    typed.contains(' ') || begins || found.windows(2).all(|w| w[1] == w[0] + 1)
}
/// What was put together in the window for a ranking in the background.
struct Source {
    known: Vec<Candidate>,
    /// Opened before, wherever that was, and how well that speaks for them.
    opened: Vec<(PathBuf, i32)>,
    rows: Arc<Vec<Entry>>,
    root: PathBuf,
}
fn rank(text: &str, source: &Source) -> Vec<Row> {
    let typed = text.trim();
    if typed.starts_with(['/', '~', '$']) {
        return path_rows(typed, &source.root);
    }
    let Source {
        known,
        opened,
        rows,
        root,
    } = source;
    let mut found: Vec<Match> = vec![];
    let take = |found: &mut Vec<Match>, all: &[Candidate]| {
        let titles: Vec<_> = all.iter().map(|c| c.title.as_str()).collect();
        // How often one goes somewhere decides among names that fit as well,
        // not over one that fits better.
        let weight = |c: &Candidate| match c.target {
            Target::Folder(_) if !typed.is_empty() => c.score / 2,
            _ => c.score,
        };
        let scores: Vec<_> = all.iter().map(weight).collect();
        let mut hits: HashMap<usize, (i32, Vec<u32>)> = fuzzy::rank(typed, &titles, &scores, 0)
            .into_iter()
            .map(|m| (m.index, (m.score, m.positions)))
            .collect();
        for (i, c) in all.iter().enumerate() {
            if let Some((score, _)) = other_name(typed, &c.names) {
                let score = score + weight(c) / 4;
                let hit = hits.entry(i).or_default();
                hit.0 = hit.0.max(score)
            }
        }
        let mut hits: Vec<_> = hits.into_iter().collect();
        hits.sort_unstable_by_key(|(i, _)| *i);
        found.extend(hits.into_iter().map(|(i, (score, positions))| {
            let mut candidate = all[i].clone();
            // Nothing in the title says why it is here.
            if positions.is_empty()
                && matches!(candidate.target, Target::Command(_))
                && let Some((_, name)) = other_name(typed, &candidate.names)
            {
                candidate.detail = name.to_owned()
            }
            Match {
                candidate,
                positions,
                score,
            }
        }))
    };
    take(&mut found, known);
    let taken: HashSet<_> = known.iter().filter_map(|c| c.target.path()).collect();
    let away: Vec<_> = opened
        .iter()
        .filter(|(p, _)| p.parent() != Some(root) && !taken.contains(p.as_path()))
        .map(|(path, score)| {
            let target = Target::File(path.clone());
            let mut c = Candidate::new(paths::shown(path), target, "doc", *score);
            c.detail = path.parent().map(paths::short).unwrap_or_default();
            c.used = true;
            c
        })
        .collect();
    take(&mut found, &away);
    // What is in this folder is on show already until something is typed. The
    // names are only borrowed: of thousands, sixty become rows.
    if !typed.is_empty() {
        let entries: Vec<_> = rows.iter().filter(|e| !taken.contains(&*e.path)).collect();
        let names: Vec<_> = entries.iter().map(|e| title(e)).collect();
        let titles: Vec<_> = names.iter().map(|n| n.as_ref()).collect();
        let scores: Vec<_> = entries
            .iter()
            .map(|e| if e.is_folder() { 70 } else { 60 })
            .collect();
        for m in fuzzy::rank(typed, &titles, &scores, MOST) {
            let e = entries[m.index];
            let target = if archive::leads_in(e) {
                Target::Folder(e.path.clone())
            } else {
                Target::File(e.path.clone())
            };
            let score = scores[m.index];
            let mut c = Candidate::new(names[m.index].to_string(), target, "folder", score);
            // Results of a search, and what is open in the list.
            if let Some(above) = e.path.parent().filter(|p| *p != root) {
                c.detail = paths::short(above)
            }
            found.push(Match {
                candidate: c,
                positions: m.positions,
                score: m.score,
            })
        }
    }
    let mut out = sorted(typed, found);
    if !typed.is_empty() {
        let title = locale::trf("Search for “%@”", &[&typed]);
        let mut c = Candidate::new(title, Target::Search(typed.into()), "magnifyingglass", 0);
        c.detail = locale::trf("in “%@”", &[&paths::shown(root)]);
        out.push(Row::Item(Match {
            candidate: c,
            positions: vec![],
            score: 0,
        }))
    }
    out
}
/// Under a heading each, the sort with the best one first.
fn sorted(typed: &str, mut found: Vec<Match>) -> Vec<Row> {
    let meant = |m: &Match| is_meant(typed, &m.candidate.title, &m.positions);
    found.retain(meant);
    found.sort_by_key(|m| Reverse(m.score));
    let best = found.first().map_or(0, |m| m.score);
    let mut groups: Vec<(&str, Vec<Match>)> = vec![];
    for (sort, name) in SORTS {
        let mut all: Vec<_> = found
            .iter()
            .filter(|m| m.candidate.target.sort() == sort)
            // Letters scattered all over a name are noise next to a real hit.
            .filter(|m| typed.is_empty() || m.score * 2 > best)
            .cloned()
            .collect();
        if typed.is_empty() && matches!(sort, Sort::Folders | Sort::Files) {
            // Whoever has not been anywhere yet is offered the favorites.
            if all.iter().any(|m| m.candidate.used) {
                all.retain(|m| m.candidate.used)
            }
            all.truncate(if sort == Sort::Folders { 5 } else { 3 })
        }
        if !all.is_empty() {
            groups.push((name, all))
        }
    }
    if !typed.is_empty() {
        groups.sort_by_key(|(_, all)| Reverse(all[0].score))
    }
    let last = groups.len().saturating_sub(1);
    let mut rows = vec![];
    for (i, (name, all)) in groups.into_iter().enumerate() {
        if last > 0 {
            rows.push(Row::Head(name))
        }
        let most = if i < last && !typed.is_empty() {
            FEW
        } else {
            200
        };
        // Files that were opened can be gone since. Only those that would be
        // on show are looked at.
        let there = |m: &Match| match &m.candidate.target {
            Target::File(path) if m.candidate.used => {
                Entry::read(path.clone()).is_some_and(|e| !e.is_folder())
            }
            _ => true,
        };
        rows.extend(all.into_iter().filter(there).take(most).map(Row::Item))
    }
    // All the files of a sort were gone.
    let mut kept: Vec<Row> = vec![];
    for row in rows {
        if matches!(row, Row::Head(_)) && matches!(kept.last(), Some(Row::Head(_))) {
            kept.pop();
        }
        kept.push(row)
    }
    if matches!(kept.last(), Some(Row::Head(_))) {
        kept.pop();
    }
    kept
}
/// A path is completed as in Go to Folder.
fn path_rows(typed: &str, root: &Path) -> Vec<Row> {
    let found = paths::complete(typed, root);
    let own = paths::candidates(typed, Some(root)).into_iter();
    let own = own.filter_map(|p| archive::entry(&p)).next().map(|e| {
        let folder = archive::leads_in(&e);
        let place = paths::Place::from(e.path);
        (folder, place)
    });
    let more = found.places.into_iter().map(|p| (true, p));
    own.into_iter()
        .chain(more)
        .take(MOST)
        .map(|(folder, place)| {
            let shown = paths::shown(&place.path);
            // A translated name has other letters than the ones typed.
            let own = shown == name(&place.path);
            let detail = place.path.parent().map(paths::short).unwrap_or_default();
            let target = if folder {
                Target::Folder(place.path)
            } else {
                Target::File(place.path)
            };
            let mut candidate = Candidate::new(shown, target, "folder", 0);
            candidate.detail = detail;
            Row::Item(Match {
                candidate,
                positions: if own { place.marks } else { vec![] },
                score: 0,
            })
        })
        .collect()
}
/// The parts of a title to stand out, whole letters with all their accents.
pub fn marked(title: &str, positions: &[u32]) -> Vec<std::ops::Range<usize>> {
    title
        .grapheme_indices(true)
        .map(|(at, letter)| at..at + letter.len())
        .filter(|r| positions.iter().any(|p| r.contains(&(*p as usize))))
        .collect()
}
/// The places from the sidebar and the ones visited, each once.
fn places(
    ranked: Vec<(PathBuf, i32)>,
    favorite: impl Fn(&Path) -> bool,
    disks: &[platform::Disk],
) -> Vec<Candidate> {
    let mut all: Vec<Candidate> = vec![];
    for (path, score) in ranked {
        let pinned = favorite(&path);
        let disk = disks.iter().find(|d| d.path == path);
        let extra = match (pinned, score, disk) {
            (_, 0, Some(_)) => 140,
            (true, 0, _) => 180,
            (true, ..) => 240,
            (_, _, Some(_)) => 200,
            _ => 100,
        };
        let symbol = customize::place_symbol(&path);
        let title = disk.map_or_else(|| paths::shown(&path), |d| d.name.clone());
        let detail = match path.parent() {
            // Everyone knows where these are.
            _ if symbol != "folder" => String::new(),
            above => above.map(paths::short).unwrap_or_default(),
        };
        let mut c = Candidate::new(title, Target::Folder(path), symbol, score + extra);
        c.detail = detail;
        c.used = score > 0;
        all.push(c)
    }
    all
}

/// A command or theme as the palette offers it.
fn offered(e: &menu::Entry, comparing: bool) -> Candidate {
    if theme::index(e.cmd).is_some() {
        let mut c = Candidate::new(e.cmd.into(), Target::Theme(e.cmd), "", 40);
        c.names = vec![format!("Theme {}", e.cmd), e.title()];
        return c;
    }
    let score = match e.cmd {
        // What cannot be undone is not what someone gets by a short word.
        "Empty Trash…" | "Delete Immediately…" | "Quit Found" => -20,
        "Settings…" => 55,
        _ if e.menu == "Found" => 40,
        _ => 55,
    };
    let symbol = command_symbol(e).unwrap_or("command");
    let mut c = Candidate::new(e.title(), Target::Command(e.cmd), symbol, score);
    // Once the panes are compared, “diff” should select the differences.
    // The toggle is still there by its own name.
    let aliases = match e.cmd {
        "Compare Panes" if comparing => None,
        "Select Differences" if comparing => Some("Compare Panes"),
        cmd => Some(cmd),
    };
    if let Some((_, names, spanish)) = NAMES.iter().find(|n| Some(n.0) == aliases) {
        c.names = names.iter().map(|n| n.to_string()).collect();
        if c.title != e.title_in_english() {
            c.names.extend(spanish.iter().map(|n| n.to_string()))
        }
    }
    if c.title != e.title_in_english() {
        c.names.push(e.cmd.trim_end_matches('…').into())
    }
    c
}
/// Where the commands of the Go menu with the name of a folder go.
fn places_of(cmd: &str) -> Option<PathBuf> {
    match cmd {
        "Home" => Some(home()),
        "Applications" => Some("/Applications".into()),
        "Desktop" | "Documents" | "Downloads" => Some(home().join(cmd)),
        _ => None,
    }
}

impl Browser {
    pub fn close_palette(&mut self) {
        self.palette = Default::default()
    }
    fn palette_commands(&self) -> impl Iterator<Item = Candidate> {
        let useful = if self.pane().selected.is_empty() {
            FOR_FOLDERS
        } else {
            FOR_FILES
        };
        let own = |cmd: &str| !matches!(cmd, "Command Palette…" | "Open Selection");
        let entries = menu::entries().filter(move |e| own(e.cmd) && self.enabled(e.cmd));
        entries.map(move |e| {
            let mut c = offered(e, self.compare.on);
            let lately = self.settings.lately.iter().position(|c| c == e.cmd);
            let useful = useful.iter().position(|c| *c == e.cmd);
            match (lately, useful) {
                (Some(i), _) => c.score = 100 - i as i32,
                (_, Some(i)) => c.score = 80 - i as i32,
                _ => {}
            }
            c
        })
    }
    pub fn rank_palette(&mut self, text: String, cx: &mut Cx) {
        if self.palette.query.as_ref() == Some(&text) {
            return;
        }
        let pane = self.pane();
        let ticket = pane.ticket;
        let root = pane.path().to_owned();
        let layout = &self.settings.layout;
        let mut ranked = layout.ranked_places();
        let disks = self.custom.disks();
        for disk in disks {
            if !ranked.iter().any(|(p, _)| *p == disk.path) {
                ranked.push((disk.path.clone(), 0))
            }
        }
        ranked.retain(|(p, _)| *p != root && !self.custom.is_missing(p));
        if text.trim().is_empty() {
            // Then what matters is where one was, not what is in the sidebar.
            ranked.sort_by_key(|(_, score)| Reverse(*score));
        }
        let seen_places: HashSet<PathBuf> = ranked.iter().map(|(p, _)| p.clone()).collect();
        let mut known = places(ranked, |p| layout.is_favorite(p), disks);
        if text.trim().is_empty() && known.iter().any(|c| c.used) {
            for (i, c) in known.iter_mut().enumerate() {
                c.score = 1000 - i as i32
            }
        }
        known.extend(
            self.projects
                .index
                .destinations()
                .filter(|(_, path)| *path != root && !seen_places.contains(path))
                .map(|(title, path)| Candidate {
                    title,
                    detail: paths::short(&path),
                    symbol: projects::BRANCH,
                    target: Target::Folder(path),
                    score: 125,
                    used: false,
                    names: vec![],
                }),
        );
        // Home, Desktop and others are places already.
        let there = |c: &Candidate| match &c.target {
            Target::Command(cmd) => places_of(cmd).is_some_and(|path| {
                path == root || known.iter().any(|k| k.target.path() == Some(&path))
            }),
            _ => false,
        };
        let commands: Vec<_> = self.palette_commands().filter(|c| !there(c)).collect();
        known.extend(commands);
        let rows = pane.rows.clone();
        self.palette.preview_theme = None;
        self.palette.query = Some(text.clone());
        self.palette.activate = None;
        let work = cx.background_executor().spawn(async move {
            let source = Source {
                known,
                opened: opened_files(),
                rows,
                root,
            };
            rank(&text, &source)
        });
        // Replaces the ranking of an older query, which then never arrives.
        self.palette.ranking = Some(cx.spawn(async move |this, cx| {
            let rows = work.await;
            this.update(cx, |app, cx| {
                let f = &mut app.palette;
                f.revision += 1;
                f.cursor = usize::from(matches!(rows.first(), Some(Row::Head(_))));
                f.rows = rows;
                f.ticket = ticket;
                f.ranking = None;
                f.scroll.scroll_to_item(0, ScrollStrategy::Top);
                if let Some(other) = f.activate.take() {
                    app.soon(cx, move |app, w, cx| app.activate_match(other, w, cx))
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
    /// Commands need the window, which a task does not have.
    pub fn soon(&self, cx: &mut Cx, act: impl FnOnce(&mut Self, &mut Window, &mut Cx) + 'static) {
        let window = cx
            .windows()
            .into_iter()
            .find(|w| w.window_id() == self.window_id);
        let this = cx.weak_entity();
        if let Some(window) = window {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| this.update(cx, |app, cx| act(app, w, cx)));
            })
        }
    }
    pub fn palette_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        let m = k.modifiers;
        // As in a terminal, for hands that stay on the letters.
        let terminal = m.control && !m.platform && !m.alt && !m.shift;
        match k.key.as_str() {
            "escape" => self.dismiss(w, cx),
            "enter" if !m.alt && !m.control && !m.shift => self.activate_match(m.platform, w, cx),
            key @ ("up" | "down" | "p" | "n")
                if !self.palette.rows.is_empty()
                    && if key.len() > 1 {
                        !m.modified()
                    } else {
                        terminal
                    } =>
            {
                self.palette.step(matches!(key, "down" | "n"));
                cx.notify();
            }
            _ => {}
        }
    }
    /// What Return does, or with ⌘ the `other` thing.
    fn activate_match(&mut self, other: bool, w: &mut Window, cx: &mut Cx) {
        if self.panel != "Command Palette" {
            return;
        }
        if self.palette.ranking.is_some() {
            self.palette.activate = Some(other);
            return;
        }
        // The folder changed behind the palette, and with it perhaps what is
        // selected. The list has to say so before anything runs.
        if self.palette.ticket != self.pane().ticket {
            let text = self.palette.query.take().unwrap_or_default();
            return self.rank_palette(text, cx);
        }
        let Some(m) = self.palette.chosen() else {
            return;
        };
        if other && let Target::Theme(name) = m.candidate.target {
            self.palette.toggle_preview(name);
            cx.notify();
            return;
        }
        let target = m.candidate.target.clone();
        self.dismiss(w, cx);
        match target {
            Target::Command(cmd) if self.enabled(cmd) => {
                let lately = &mut self.settings.lately;
                lately.retain(|c| c != cmd);
                lately.insert(0, cmd.into());
                lately.truncate(LATELY);
                self.save(cx);
                self.run(cmd, w, cx)
            }
            Target::Command(_) => {}
            Target::Theme(name) => self.run(name, w, cx),
            Target::Search(text) => {
                self.run("Find", w, cx);
                self.input.update(cx, |input, cx| input.set(text, 0, w, cx))
            }
            Target::Folder(path) if other => self.new_tab(path, cx),
            Target::Folder(path) => self.go(path, cx),
            Target::File(path) if other => {
                let p = self.current();
                if path.parent() == Some(p.path())
                    && let Some(j) = p.rows.iter().position(|r| r.path == path)
                {
                    p.select(j, Modifiers::default());
                    p.reveal = true;
                    return self.follow(cx);
                }
                self.show_file(path, false, false, cx)
            }
            Target::File(path) if archive::is_inside(&path) => {
                let open = |_: &mut Self, files, _: &mut Cx| platform::open(files);
                self.take_out(vec![path], u64::MAX, cx, open)
            }
            Target::File(path) => cx
                .background_executor()
                .spawn(async move {
                    let files = vec![path];
                    settings::record_access(&files);
                    platform::open(files)
                })
                .detach(),
        }
    }
    pub fn palette(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let f = &self.palette;
        let room = w.viewport_size();
        let count = f.rows.len();
        // Before the first rows are there, as high as they will be.
        let rows = if f.revision == 0 { MOST_ROWS } else { count };
        let results = uniform_list(
            "palette-results",
            count,
            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                range.map(|i| app.palette_row(i, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&f.scroll)
        .size_full();
        let results = self.scrolled("palette-scroll", results, &f.scroll, cx);
        let nothing = count == 0 && f.ranking.is_none();
        let typed = self.input.read(cx).content.clone();
        let key = |key, does: &str| search::key_hint(key, tr(does));
        let target = f.chosen().map(|m| &m.candidate.target);
        let theme_selected = matches!(target, Some(Target::Theme(_)));
        let keys = match target {
            Some(Target::Folder(_)) => vec![key("↩", "Open"), key("⌘↩", "Open in New Tab")],
            Some(Target::File(_)) => vec![key("↩", "Open"), key("⌘↩", "Show in Its Folder")],
            Some(Target::Command(_)) => vec![key("↩", "Run")],
            Some(Target::Theme(_)) => vec![],
            Some(Target::Search(_)) => vec![key("↩", "Search")],
            None => vec![],
        };
        col()
            .w(px(580f32.min(f32::from(room.width) - 24.)))
            .h(px(palette_height(f32::from(room.height), rows)))
            .rounded(theme::round(16.))
            .bg(t.panel)
            .text_color(t.ink)
            .border_1()
            .border_color(t.line)
            .shadow_xl()
            .occlude()
            .overflow_hidden()
            .on_mouse_down_out(cx.listener(|app, _, w, cx| app.dismiss(w, cx)))
            .child(
                row()
                    .h(px(INPUT_HEIGHT))
                    .flex_shrink_0()
                    .pl(px(18.))
                    .pr(px(16.))
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(t.line)
                    .text_size(px(18.))
                    .font_family(t.theme.family)
                    .font_weight(FontWeight::LIGHT)
                    .child(symbol("magnifyingglass", 15., t.soft))
                    .child(div().flex_1().min_w_0().child(self.input.clone()))
                    .child(
                        row()
                            .id("close-palette")
                            .role(Role::Button)
                            .aria_label(tr("Close Command Palette"))
                            .tooltip(tip(tr("Close Command Palette")))
                            .flex_shrink_0()
                            .h(px(24.))
                            .px(px(8.))
                            .rounded(theme::round(6.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(12.))
                            .text_color(t.soft)
                            .child("esc")
                            .on_click(cx.listener(|app, _, w, cx| app.dismiss(w, cx)))
                            .highlight(t.button, t.pressed, false),
                    ),
            )
            .child(
                div()
                    .id("palette-list")
                    .role(Role::ListBox)
                    .aria_label(tr("Command Palette"))
                    .flex_1()
                    .min_h_0()
                    .pl(px(8.))
                    .py(px(PAD))
                    .when_else(
                        nothing,
                        |d| {
                            d.flex()
                                .items_center()
                                .justify_center()
                                .text_color(t.soft)
                                .child(locale::trf("No results for “%@”", &[&typed]))
                        },
                        |d| d.child(results),
                    ),
            )
            .child(
                row()
                    .h(px(FOOTER_HEIGHT))
                    .flex_shrink_0()
                    .px(px(18.))
                    .gap(px(16.))
                    .border_t_1()
                    .border_color(t.line)
                    .text_size(px(11.))
                    .overflow_hidden()
                    .when(target.is_some() && room.width >= px(440.), |d| {
                        d.child(key("↑↓", "Choose"))
                    })
                    .children(keys)
                    .when(theme_selected, |d| {
                        d.child(div().flex_1())
                            .child(self.theme_actions(room.width, cx))
                    }),
            )
    }
    fn theme_actions(&self, width: Pixels, cx: &mut Cx) -> Div {
        let t = look();
        let f = &self.palette;
        let revision = f.revision;
        let cursor = f.cursor;
        let compact = width < px(360.);
        let preview = if f.preview_theme.is_some() {
            tr("Stop Preview")
        } else {
            tr("Preview")
        };
        let apply = if compact {
            tr("Apply")
        } else {
            tr("Use This Theme")
        };
        let action = |label: String, shortcut: &'static str, preview: bool| {
            let (id, ink, fill, hover) = if preview {
                ("preview-theme", t.ink, t.button, t.pressed)
            } else {
                ("use-theme", t.on_accent, t.accent_fill, t.accent_hover)
            };
            row()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .tooltip(tip(format!("{label} {shortcut}")))
                .h(px(22.))
                .px(px(8.))
                .gap(px(6.))
                .rounded(theme::round(6.))
                .text_color(ink)
                .child(label)
                .when(!compact, |d| d.child(shortcut))
                .on_click(cx.listener(move |app, _, w, cx| {
                    let f = &app.palette;
                    if f.ranking.is_none() && f.revision == revision && f.cursor == cursor {
                        app.activate_match(preview, w, cx);
                    }
                }))
                .highlight(fill, hover, false)
        };
        row()
            .gap(px(8.))
            .child(action(preview, "⌘↩", true))
            .child(action(apply, "↩", false))
    }
    fn palette_row(&mut self, i: usize, cx: &mut Cx) -> AnyElement {
        let t = look();
        let hit = match &self.palette.rows[i] {
            Row::Head(name) => {
                return row()
                    .h(px(ROW))
                    .pl(px(8.))
                    .pt(px(6.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.soft)
                    .child(tr(name))
                    .into_any_element();
            }
            Row::Item(hit) => hit.clone(),
        };
        let on = i == self.palette.cursor;
        let revision = self.palette.revision;
        let is_item = |r: &&Row| matches!(r, Row::Item(_));
        let place = self.palette.rows[..=i].iter().filter(is_item).count();
        let count = self.palette.rows.iter().filter(is_item).count();
        let item = hit.candidate;
        let style = t.found(on);
        let marks = marked(&item.title, &hit.positions);
        let title = StyledText::new(item.title.clone())
            .with_highlights(marks.into_iter().map(|range| (range, style)));
        let (ink, soft) = if on {
            (t.chosen, t.chosen_soft)
        } else {
            (t.ink, t.soft)
        };
        let (shortcut, checked) = match item.target {
            Target::Command(cmd) => (
                menu::shortcut(cmd, &self.settings.shortcuts),
                self.is_on(cmd),
            ),
            Target::Theme(cmd) => (String::new(), self.is_on(cmd)),
            _ => Default::default(),
        };
        let icon = match &item.target {
            Target::File(path) => self.picture_at(path, 18., cx),
            Target::Theme(name) => swatch(name, self.settings.touches),
            Target::Folder(_) => {
                symbol_in(18., item.symbol, 13., if on { t.chosen } else { t.accent })
            }
            _ => symbol_in(18., item.symbol, 13., soft),
        };
        div()
            .id(("match", revision * 1000 + i as u64))
            .role(Role::ListBoxOption)
            .aria_label(item.title)
            .aria_selected(on)
            .aria_position_in_set(place)
            .aria_size_of_set(count)
            .when(on, |d| d.aria_active_descendant())
            .w_full()
            .h(px(ROW))
            .pr(px(12.))
            .child(
                row()
                    .size_full()
                    .px(px(8.))
                    .gap(px(9.))
                    .rounded(theme::round(8.))
                    .text_color(ink)
                    .when(on, |d| d.bg(t.selection))
                    .when(!on, |d| d.hover(move |s| s.bg(t.hover)))
                    .child(icon)
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(relative(0.65))
                            .truncate()
                            .text_size(px(13.))
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_start()
                            .text_size(px(11.))
                            .text_color(soft)
                            .child(item.detail),
                    )
                    .when(checked, |d| d.child(symbol("checkmark", 10., soft)))
                    .when(!shortcut.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .text_color(soft)
                                .child(shortcut),
                        )
                    }),
            )
            .on_click(cx.listener(move |app, e: &ClickEvent, w, cx| {
                // Never run a different command if the query changed mid-click.
                if app.palette.ranking.is_some() || app.palette.revision != revision {
                    return;
                }
                app.palette.select(i);
                if !matches!(item.target, Target::Theme(_)) {
                    app.activate_match(e.modifiers().platform, w, cx);
                }
                cx.notify()
            }))
            .into_any_element()
    }
}
/// What was opened in Found, the more often and the later the better.
fn opened_files() -> Vec<(PathBuf, i32)> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let mut all = found_core::access::snapshot();
    all.sort_unstable_by_key(|(_, s)| Reverse(s.last_ms));
    all.truncate(500);
    all.into_iter()
        .map(|(path, s)| {
            let age = now.saturating_sub(s.last_ms) / 1000;
            (path, 60 + fuzzy::frecency_score(s.count, age))
        })
        .collect()
}
/// The background of a theme with its accent on it.
fn swatch(name: &str, touches: theme::Touches) -> Div {
    let t = look();
    let id = theme::index(name).unwrap_or_default();
    let own = theme::get(id, t.dark, touches);
    row().w(px(18.)).flex_shrink_0().justify_center().child(
        row()
            .size(px(15.))
            .justify_center()
            .rounded_full()
            .bg(own.list)
            .border_1()
            .border_color(t.line)
            .child(div().size(px(7.)).rounded_full().bg(own.accent)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn as_high_as_the_rows_that_fit() {
        let frame = INPUT_HEIGHT + 2. * PAD + FOOTER_HEIGHT + 2.;
        for height in [380., 480., 540., 660., 900.] {
            for rows in [0, 1, 4, 80] {
                let panel = palette_height(height, rows);
                let list = panel - frame;
                assert!(panel <= height - 96.);
                assert_eq!(list % ROW, 0.);
                assert!(list >= ROW && list <= MOST_ROWS as f32 * ROW);
            }
        }
        assert_eq!(palette_height(900., 4), frame + 4. * ROW);
    }
    #[::core::prelude::v1::test]
    fn every_command_has_a_symbol() {
        for e in menu::entries().filter(|e| theme::index(e.cmd).is_none()) {
            if e.cmd == "Open Selection" {
                continue;
            }
            let symbol = command_symbol(e);
            assert!(symbol.is_some_and(platform::has_symbol), "{}", e.cmd);
        }
        for (cmd, ..) in NAMES {
            assert!(menu::commands().any(|c| c == *cmd), "{cmd}");
        }
        for cmd in FOR_FILES.iter().chain(FOR_FOLDERS) {
            assert!(menu::commands().any(|c| c == *cmd), "{cmd}");
        }
    }
    fn folder(path: &str, score: i32) -> Candidate {
        let path = PathBuf::from(path);
        Candidate::new(name(&path), Target::Folder(path), "", score)
    }
    fn all_commands() -> Vec<Candidate> {
        let commands = menu::entries().filter(|e| e.cmd != "Open Selection");
        commands.map(|e| offered(e, false)).collect()
    }
    fn titles(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                Row::Head(name) => format!("# {name}"),
                Row::Item(m) => m.candidate.title.clone(),
            })
            .collect()
    }
    fn source(known: Vec<Candidate>) -> Source {
        Source {
            known,
            opened: vec![],
            rows: Default::default(),
            root: "/work".into(),
        }
    }
    #[::core::prelude::v1::test]
    fn what_people_type_finds_what_they_mean() {
        let mut known = vec![
            folder("/home/Projects", 180),
            folder("/home/Downloads", 240),
            folder("/home/Documents", 180),
            folder("/home/Projects/orbit", 160),
        ];
        known.extend(all_commands());
        let source = source(known);
        for (typed, wanted) in [
            ("proj", "Projects"),
            ("dow", "Downloads"),
            ("orb", "orbit"),
            ("new f", "New Folder"),
            ("nf", "New Folder"),
            ("nt", "New Tab"),
            ("term", "Open in Terminal"),
            ("trash", "Move to Trash"),
            ("delete", "Move to Trash"),
            ("pref", "Settings…"),
            ("split", "Two Panes"),
            ("hidden", "Show Hidden Files"),
            ("dotf", "Show Hidden Files"),
            ("list", "as List"),
            ("zip", "Compress"),
            ("path", "Copy Path"),
            ("dup", "Duplicate"),
            ("sort size", "Sort By › Size"),
            ("undo", "Undo"),
            ("mkdir", "New Folder"),
            ("cyan", "Cyanotype"),
            ("theme cyan", "Cyanotype"),
        ] {
            let rows = rank(typed, &source);
            let titles = titles(&rows);
            let first = titles.iter().find(|t| !t.starts_with("# "));
            if std::env::var_os("SHOW_RANKS").is_some() {
                println!("{typed:12} {titles:?}")
            }
            assert_eq!(
                first.map(String::as_str),
                Some(wanted),
                "{typed}: {titles:?}"
            );
        }
    }
    #[::core::prelude::v1::test]
    fn scattered_letters_are_not_meant() {
        assert!(!is_meant("orb", "Sort By", &[1, 2, 5]));
        assert!(is_meant("nt", "New Tab", &[0, 4]));
        assert!(is_meant("main", "domain.rs", &[2, 3, 4, 5]));
        assert!(is_meant("vc", "myViewController", &[2, 6]));
    }
    #[::core::prelude::v1::test]
    fn sorts_have_headings_and_a_search_is_always_offered() {
        let mut known = vec![folder("/home/Newton", 180)];
        known.extend(all_commands());
        let source = source(known);
        let rows = titles(&rank("new", &source));
        assert!(rows.contains(&"# Folders".into()) && rows.contains(&"# Commands".into()));
        assert_eq!(rows.last().unwrap(), "Search for “new”");
        let none = titles(&rank("qqqq", &source));
        assert_eq!(none, ["Search for “qqqq”"]);
        // Only themes: nothing to tell apart with a heading.
        let themes = rank("theme", &source);
        assert!(themes.iter().all(|r| match r {
            Row::Head(_) => false,
            Row::Item(m) => matches!(m.candidate.target, Target::Theme(_) | Target::Search(_)),
        }));
        assert_eq!(themes.len(), theme::listed().count() + 1);
    }
    #[::core::prelude::v1::test]
    fn before_typing_come_the_places_one_was_at() {
        let mut known: Vec<_> = (0..8).map(|i| folder(&format!("/f{i}"), 200 - i)).collect();
        known[6].used = true;
        known.push(Candidate::new(
            "Copy".into(),
            Target::Command("Copy"),
            "",
            100,
        ));
        let rows = titles(&rank("", &source(known.clone())));
        assert_eq!(rows, ["# Folders", "f6", "# Commands", "Copy"]);
        known[6].used = false;
        let rows = titles(&rank("", &source(known)));
        assert_eq!(rows.len(), 1 + 5 + 2);
    }
    #[::core::prelude::v1::test]
    fn files_that_are_gone_are_not_offered() {
        let here = std::env::temp_dir().join(format!("found-opened-{}", std::process::id()));
        std::fs::create_dir_all(&here).unwrap();
        std::fs::write(here.join("report.txt"), "").unwrap();
        let mut source = source(vec![folder("/home/Reports", 180)]);
        source.opened = vec![(here.join("report.txt"), 90), (here.join("reporter"), 90)];
        let rows = titles(&rank("report", &source));
        assert!(rows.contains(&"report.txt".into()));
        assert!(!rows.contains(&"reporter".into()));
        source.opened.remove(0);
        assert!(!titles(&rank("report", &source)).contains(&"# Files".into()));
        std::fs::remove_dir_all(here).unwrap();
    }
    #[::core::prelude::v1::test]
    fn themes_only_preview_on_request_and_stop_when_selection_changes() {
        let item = |target| {
            Row::Item(Match {
                candidate: Candidate::new(String::new(), target, "", 0),
                positions: vec![],
                score: 0,
            })
        };
        let mut f = Palette {
            rows: vec![
                Row::Head("Themes"),
                item(Target::Theme("Drift")),
                Row::Head("Commands"),
                item(Target::Command("Copy")),
            ],
            cursor: 1,
            ..Default::default()
        };
        let drift = theme::index("Drift").unwrap();
        f.step(true);
        assert_eq!(f.cursor, 3);
        f.step(true);
        assert_eq!((f.cursor, f.preview_theme), (1, None));
        f.toggle_preview("Drift");
        assert_eq!(f.preview_theme, Some(drift));
        f.toggle_preview("Drift");
        assert_eq!(f.preview_theme, None);
        f.toggle_preview("Drift");
        f.step(false);
        assert_eq!((f.cursor, f.preview_theme), (3, None));
    }
    #[::core::prelude::v1::test]
    fn accents_do_not_matter() {
        let known = vec![folder("/Árbol", 55), folder("/Projects", 180)];
        let rows = rank("ar", &source(known));
        let Row::Item(m) = &rows[0] else { panic!() };
        assert_eq!(m.candidate.title, "Árbol");
        assert_eq!(m.positions, [0, 2]);
    }
    #[::core::prelude::v1::test]
    fn marks_cover_whole_letters() {
        // An e with its accent as a character of its own.
        let title = "Cafe\u{301} x";
        assert_eq!(marked(title, &[3]).first(), Some(&(3..6)));
        assert!(marked(title, &[]).is_empty());
    }
    #[::core::prelude::v1::test]
    fn a_favorite_stays_ahead_once_it_was_visited() {
        let ranked = [("/new", 0), ("/used", 30), ("/disk", 0), ("/other", 30)];
        let ranked = ranked.map(|(p, s)| (PathBuf::from(p), s)).to_vec();
        let disks = [platform::Disk {
            path: "/disk".into(),
            name: "Backup".into(),
            symbol: "externaldrive",
            ejectable: true,
        }];
        let all = places(
            ranked,
            |p| p == Path::new("/new") || p == Path::new("/used"),
            &disks,
        );
        let scores: Vec<_> = all.iter().map(|c| (c.title.as_str(), c.score)).collect();
        assert_eq!(
            scores,
            [("new", 180), ("used", 270), ("Backup", 140), ("other", 130)]
        );
    }
}
