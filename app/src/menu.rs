//! Every command, its place in the menu bar and its shortcut, in one table.
//! The palette, toolbar and keymap read the same table, so none of them can
//! offer a command or a key the menus do not have.
use super::*;

/// Carries the command by name. One type keeps a single handler per window.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = found, no_json, no_register)]
pub struct Run(pub &'static str);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = found, no_json, no_register)]
struct DockCommand(pub &'static str);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = found, no_json, no_register)]
struct DockOpen(pub PathBuf);

/// Last folder list sent to macOS for the Dock menu so unchanged updates skip
/// rebuilding it.
#[derive(Default)]
struct Dock(Option<Vec<PathBuf>>);
impl Global for Dock {}

enum Line {
    Item(&'static str, &'static str),
    Sub(&'static str, &'static [Line]),
    Themes,
    Services,
    Rule,
}
use Line::*;
const TAGS: &[Line] = &[
    Item("Red", ""),
    Item("Orange", ""),
    Item("Yellow", ""),
    Item("Green", ""),
    Item("Blue", ""),
    Item("Purple", ""),
    Item("Gray", ""),
    Rule,
    Item("Remove All Tags", ""),
];
const SORT: &[Line] = &[
    Item("Name", ""),
    Item("Kind", ""),
    Item("Date Modified", ""),
    Item("Date Created", ""),
    Item("Recently Opened", ""),
    Item("Most Opened", ""),
    Item("Size", ""),
    Rule,
    Item("Branch", ""),
    Item("Changes", ""),
    Item("Location", ""),
    Item(settings::PROJECT_ORDER, ""),
    Rule,
    Item("Folders First", ""),
];
const TABS: &[Line] = &[
    Item("Tab 1", "ctrl-cmd-1"),
    Item("Tab 2", "ctrl-cmd-2"),
    Item("Tab 3", "ctrl-cmd-3"),
    Item("Tab 4", "ctrl-cmd-4"),
    Item("Tab 5", "ctrl-cmd-5"),
    Item("Tab 6", "ctrl-cmd-6"),
    Item("Tab 7", "ctrl-cmd-7"),
    Item("Tab 8", "ctrl-cmd-8"),
    Item("Last Tab", "ctrl-cmd-9"),
];
const PANES: &[Line] = &[
    Item("Switch Pane", "alt-cmd-right"),
    Item("Swap Panes", "ctrl-cmd-x"),
    Rule,
    Item("Open in Other Pane", "alt-cmd-o"),
    Item("Same Folder in Other Pane", "ctrl-cmd-e"),
    Rule,
    Item("Compare Panes", "ctrl-cmd-c"),
    Item("Select Differences", ""),
];
const PATHS: &[Line] = &[
    Item("Copy Name", ""),
    Item("Copy Path from Home", ""),
    Item("Copy Path from Project", "alt-shift-cmd-c"),
    Item("Copy Path from Other Pane", ""),
];
const PROJECT: &[Line] = &[
    Item("Run", "cmd-r"),
    Item("Build", "cmd-b"),
    Item("Stop", ""),
    Rule,
    Item("Show Output", ""),
    Item("Set Up Run and Build…", ""),
];
const APPEARANCE: &[Line] = &[Item("System", ""), Item("Light", ""), Item("Dark", "")];
const BAR: &[(&str, &[Line])] = &[
    (
        "Found",
        &[
            Item("About Found", ""),
            Item("Check for Updates…", ""),
            Rule,
            Item("Settings…", "cmd-,"),
            Item("Routines…", ""),
            Rule,
            Item("Empty Trash…", "shift-cmd-backspace"),
            Rule,
            Services,
            Rule,
            Item("Hide Found", "cmd-h"),
            Item("Hide Others", "alt-cmd-h"),
            Item("Show All", ""),
            Rule,
            Item("Quit Found", "cmd-q"),
        ],
    ),
    (
        "File",
        &[
            Item("New Window", "cmd-n"),
            Item("New Tab", "cmd-t"),
            Item("New Folder", "shift-cmd-n"),
            Item("New File", "alt-cmd-n"),
            Rule,
            Item("Open", "cmd-o"),
            Item("Open in New Tab", "ctrl-cmd-o"),
            Item("Open in Default App", ""),
            Item("Close", "cmd-w"),
            Item("Reopen Closed Tab", "shift-cmd-t"),
            Rule,
            Item("Get Info", "cmd-i"),
            Item("Rename", ""),
            Item("Duplicate", "cmd-u"),
            Item("Compress", ""),
            Item("Extract Here", ""),
            Item("Extract To…", ""),
            Item("Quick Look", "cmd-y"),
            Sub("Tags", TAGS),
            Rule,
            Item("Add to Shelf", "shift-cmd-s"),
            Item("Copy Shelf Here", ""),
            Item("Move Shelf Here", ""),
            Item("Clear Shelf", ""),
            Rule,
            Item("Copy to Other Pane", "f5"),
            Item("Move to Other Pane", "f6"),
            Rule,
            Item("Add to Sidebar", "ctrl-cmd-t"),
            Item("Open in Terminal", "alt-cmd-t"),
            Sub("Project", PROJECT),
            Rule,
            Item("Move to Trash", "cmd-backspace"),
            Item("Delete Immediately…", "alt-cmd-backspace"),
            Rule,
            Item("Find", "cmd-f"),
        ],
    ),
    (
        "Edit",
        &[
            Item("Undo", "cmd-z"),
            Item("Redo", "shift-cmd-z"),
            Rule,
            Item("Cut", "cmd-x"),
            Item("Copy", "cmd-c"),
            Item("Paste", "cmd-v"),
            Item("Move Item Here", "alt-cmd-v"),
            Item("Copy Path", "alt-cmd-c"),
            Sub("Copy Path As", PATHS),
            Item("Select All", "cmd-a"),
        ],
    ),
    (
        "View",
        &[
            Item("as Icons", "cmd-1"),
            Item("as List", "cmd-2"),
            Item("as Columns", "cmd-3"),
            Rule,
            Sub("Sort By", SORT),
            Rule,
            Item("Larger Icons", "cmd-+"),
            Item("Smaller Icons", "cmd--"),
            Item("Actual Size", "cmd-0"),
            Rule,
            Sub("Appearance", APPEARANCE),
            Sub("Theme", &[Themes]),
            Rule,
            Item("Two Panes", "shift-cmd-2"),
            Sub("Panes", PANES),
            Item("Toggle Sidebar", "ctrl-cmd-s"),
            Item("Always Show Tab Bar", ""),
            Item("Show Path Bar", ""),
            Item("Edit Sidebar…", ""),
            Rule,
            Item("Show Hidden Files", "shift-cmd-."),
            Item("Show Folder Sizes", ""),
            Item("View Options for This Folder…", "cmd-j"),
            Rule,
            Item("Hide Toolbar", ""),
            Item("Customize Toolbar…", ""),
            Item("Reset Toolbar", ""),
        ],
    ),
    (
        "Go",
        &[
            Item("Back", "cmd-["),
            Item("Forward", "cmd-]"),
            Item("Enclosing Folder", "cmd-up"),
            Item("Open Selection", "cmd-down"),
            Rule,
            Item("Home", "shift-cmd-h"),
            Item("Desktop", "shift-cmd-d"),
            Item("Documents", "shift-cmd-o"),
            Item("Downloads", "alt-cmd-l"),
            Item("Applications", "shift-cmd-a"),
            Rule,
            Item("Go to Folder…", "shift-cmd-g"),
            Item("Neighboring Folders…", "alt-cmd-up"),
            Item("Go to Copied Path", ""),
            Item("Command Palette…", "alt-cmd-k"),
        ],
    ),
    (
        "Git",
        &[
            Item("Projects…", "shift-cmd-p"),
            Item("Refresh Projects", ""),
            Item("Find Projects…", ""),
            Item("Add Project…", ""),
            Item("Add Scan Folder…", ""),
            Item("New Project…", ""),
            Item("Clone Repository…", ""),
            Item("Initialize Repository…", ""),
            Rule,
            Item("Open Git Window", "alt-cmd-g"),
            Item("New Worktree…", ""),
            Item("Switch Branch…", ""),
            Item("Merge Branch…", ""),
            Item("Git Changes", ""),
            Item("Show Only Changes", ""),
            Item("Git History", ""),
            Item("Stage Selection", ""),
            Item("Unstage Selection", ""),
            Item("Commit Staged…", ""),
            Rule,
            Item("Fetch…", ""),
            Item("Pull…", ""),
            Item("Push…", ""),
            Item("Open Remote", ""),
            Item("Open in Editor", ""),
            Item("Copy Relative Path", ""),
            Rule,
            Item("Pull Requests", ""),
            Item("Issues", ""),
            Item("Fork…", ""),
            Item("Publish to GitHub…", ""),
            Rule,
            Item("Repository Cleanup…", ""),
            Item("Developer Settings…", ""),
        ],
    ),
    (
        "Window",
        &[
            Item("Minimize", "cmd-m"),
            Item("Zoom", ""),
            Rule,
            Item("Show Next Tab", "ctrl-tab"),
            Item("Show Previous Tab", "ctrl-shift-tab"),
            Sub("Go to Tab", TABS),
            Rule,
            Item("Duplicate Tab", ""),
            Item("Move Tab to New Window", ""),
            Item("Close Other Tabs", ""),
            Item("Merge All Windows", ""),
        ],
    ),
];
/// What still means something with settings in front.
const ALWAYS: &[&str] = &[
    "About Found",
    "Check for Updates…",
    "Settings…",
    "Routines…",
    "Hide Found",
    "Hide Others",
    "Show All",
    "Quit Found",
    "New Window",
    "Close",
    "Minimize",
    "Zoom",
    "Edit Sidebar…",
    "Customize Toolbar…",
    "Reset Toolbar",
    "Show Folder Sizes",
    "Always Show Tab Bar",
    "Show Path Bar",
    "System",
    "Light",
    "Dark",
];
/// What does with the introduction in front, which has nothing else to act on.
const GREETING: &[&str] = &[
    "Hide Found",
    "Hide Others",
    "Show All",
    "Quit Found",
    "Close",
    "Minimize",
];
/// What does with something of Found's own open over the files, besides what
/// always does: going on to something else.
const ELSEWHERE: &[&str] = &["New Tab", "Find", "Command Palette…", "Go to Folder…"];
/// Second shortcuts the menus do not mention, for keyboards and habits.
const ALSO: &[(&str, &str)] = &[
    ("cmd-=", "Larger Icons"),
    ("cmd-left", "Back"),
    ("cmd-right", "Forward"),
    ("cmd-}", "Show Next Tab"),
    ("cmd-{", "Show Previous Tab"),
    ("shift-cmd-]", "Show Next Tab"),
    ("shift-cmd-[", "Show Previous Tab"),
];

/// A command and where it is.
#[derive(Clone, Copy)]
pub struct Entry {
    pub cmd: &'static str,
    pub key: &'static str,
    pub menu: &'static str,
    pub sub: &'static str,
}
impl Entry {
    pub fn title_in_english(&self) -> String {
        if self.sub.is_empty() {
            self.cmd.into()
        } else {
            format!("{} › {}", self.sub, self.cmd)
        }
    }
    /// Out of its menu "Name" says little; "Sort By › Name" does.
    pub fn title(&self) -> String {
        if self.sub.is_empty() {
            tr(self.cmd)
        } else {
            format!("{} › {}", tr(self.sub), tr(self.cmd))
        }
    }
}
fn walk(lines: &'static [Line], place: Entry, out: &mut Vec<Entry>) {
    for line in lines {
        match line {
            Item(cmd, key) => out.push(Entry { cmd, key, ..place }),
            Sub(sub, lines) => walk(lines, Entry { sub, ..place }, out),
            Themes => out.extend(theme::listed().map(|(_, t)| Entry {
                cmd: t.name,
                ..place
            })),
            Rule | Services => {}
        }
    }
}
fn table() -> &'static [Entry] {
    static TABLE: std::sync::LazyLock<Vec<Entry>> = std::sync::LazyLock::new(|| {
        let mut all = vec![];
        for (menu, lines) in BAR {
            let place = Entry {
                cmd: "",
                key: "",
                menu,
                sub: "",
            };
            walk(lines, place, &mut all)
        }
        all
    });
    &TABLE
}
pub fn entries() -> impl Iterator<Item = &'static Entry> {
    table().iter()
}
#[cfg(test)]
pub fn commands() -> impl Iterator<Item = &'static str> {
    entries().map(|e| e.cmd)
}
/// Whether a command still means something with `panel` open. Nobody can see
/// what is chosen behind a sheet, so nothing may happen to it from there.
fn reaches(panel: &str, cmd: &str) -> bool {
    match panel {
        "" => true,
        // A question comes before everything but leaving.
        "Confirm" => leaves(cmd),
        // Small enough to see what it is about, and how that changes.
        "View Options" | beside::PANEL if !matches!(cmd, "Open Selection") => {
            let own = ["View", "Go", "Window"];
            leaves(cmd)
                || ELSEWHERE.contains(&cmd)
                || entries().any(|e| e.cmd == cmd && own.contains(&e.menu))
        }
        _ => ALWAYS.contains(&cmd) || ELSEWHERE.contains(&cmd) || theme::index(cmd).is_some(),
    }
}
/// What is about the app and not about any files.
pub fn leaves(cmd: &str) -> bool {
    cmd != "Close" && GREETING.contains(&cmd)
}
/// What takes the place of a field in the list, or of the list. Commands come
/// here without the dots.
pub fn goes_on(cmd: &str) -> bool {
    let mut all = ALWAYS.iter().chain(ELSEWHERE);
    !leaves(cmd) && all.any(|c| c.trim_end_matches('…') == cmd)
}
/// The shortcut currently active for `cmd`, taking user overrides into account.
pub fn active_key<'a>(cmd: &str, overrides: &'a HashMap<String, String>) -> &'a str {
    if let Some(key) = overrides.get(cmd) {
        return key.as_str();
    }
    entries().find(|e| e.cmd == cmd).map_or("", |e| e.key)
}
/// The command that currently uses `key`, other than `cmd`.
pub fn conflict(
    cmd: &str,
    key: &str,
    overrides: &HashMap<String, String>,
) -> Option<&'static Entry> {
    if key.is_empty() {
        return None;
    }
    entries().find(|e| e.cmd != cmd && active_key(e.cmd, overrides) == key)
}
/// Whether `cmd` is triggered by the exact canonical keystroke `key`
/// (including active secondary shortcuts in `ALSO`).
pub fn matches_key(cmd: &str, key: &str, overrides: &HashMap<String, String>) -> bool {
    if key.is_empty() {
        return false;
    }
    if active_key(cmd, overrides) == key {
        return true;
    }
    !overrides.contains_key(cmd)
        && ALSO.iter().any(|(k, c)| *c == cmd && *k == key)
        && !entries().any(|e| active_key(e.cmd, overrides) == key)
}
/// Whether any active shortcut for `cmd` uses the given base key (e.g. `"n"`
/// matches `"cmd-n"`, `"shift-cmd-n"`, etc.).
pub fn matches_base_key(cmd: &str, base_key: &str, overrides: &HashMap<String, String>) -> bool {
    if base_key.is_empty() {
        return false;
    }
    let has_base = |raw: &str| {
        !raw.is_empty()
            && Keystroke::parse_with_os(raw, OperatingSystem::Mac)
                .is_ok_and(|ks| ks.key == base_key)
    };
    if has_base(active_key(cmd, overrides)) {
        return true;
    }
    !overrides.contains_key(cmd)
        && ALSO.iter().any(|(k, c)| {
            *c == cmd && has_base(k) && !entries().any(|e| active_key(e.cmd, overrides) == *k)
        })
}
/// Normalized base key name for a pressed keystroke (for unmodified key search).
pub fn base_key(k: &Keystroke) -> Option<String> {
    if k.is_modifier_key() || k.key.is_empty() || k.key.chars().any(char::is_whitespace) {
        return None;
    }
    let mut key = k.key.clone();
    if key.is_ascii() {
        key.make_ascii_lowercase();
    }
    Some(key)
}
fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=35).contains(&n))
}
/// Canonical GPUI keystroke string if `k` is a valid shortcut for a command.
pub fn recordable_key(k: &Keystroke) -> Option<String> {
    if k.is_modifier_key()
        || k.key.is_empty()
        || k.key.chars().any(char::is_whitespace)
        || k.modifiers.function
    {
        return None;
    }
    let mut m = k.modifiers;
    let mut key = k.key.clone();
    if key.len() == 1 && key.as_bytes()[0].is_ascii_uppercase() {
        m.shift = true;
        key.make_ascii_lowercase();
    } else if key.is_ascii() {
        key.make_ascii_lowercase();
    }
    let has_primary = m.platform || m.control || m.alt;
    if !has_primary && !is_function_key(&key) {
        return None;
    }
    let mut out = String::new();
    if m.control {
        out.push_str("ctrl-");
    }
    if m.alt {
        out.push_str("alt-");
    }
    if m.shift {
        out.push_str("shift-");
    }
    if m.platform {
        out.push_str("cmd-");
    }
    out.push_str(&key);
    Keystroke::parse_with_os(&out, OperatingSystem::Mac).ok()?;
    Some(out)
}
/// Parse and canonicalize a stored shortcut string (`""` means unbound).
fn normalize_key(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Some(String::new());
    }
    if raw.chars().any(char::is_whitespace) {
        return None;
    }
    let parsed = Keystroke::parse_with_os(raw, OperatingSystem::Mac).ok()?;
    recordable_key(&parsed)
}
/// Drop invalid or redundant overrides and ensure active shortcuts stay unique.
pub fn normalize_shortcuts(overrides: &mut HashMap<String, String>) {
    let mut cleaned = HashMap::new();
    let mut claimed: HashMap<String, &'static str> = HashMap::new();
    for entry in entries() {
        let Some(raw) = overrides.get(entry.cmd) else {
            continue;
        };
        let Some(key) = normalize_key(raw) else {
            continue;
        };
        if key == entry.key {
            continue;
        }
        if !key.is_empty() && claimed.contains_key(&key) {
            continue;
        }
        if !key.is_empty() {
            claimed.insert(key.clone(), entry.cmd);
        }
        cleaned.insert(entry.cmd.to_owned(), key);
    }
    // If a custom override takes over another command's untouched default, unbind that default.
    for entry in entries() {
        if !cleaned.contains_key(entry.cmd)
            && !entry.key.is_empty()
            && claimed.contains_key(entry.key)
        {
            cleaned.insert(entry.cmd.to_owned(), String::new());
        }
    }
    *overrides = cleaned;
}
/// The shortcut as macOS writes it, "⇧⌘N", or nothing.
pub fn shortcut(cmd: &str, overrides: &HashMap<String, String>) -> String {
    glyphs(active_key(cmd, overrides))
}
pub fn glyphs(key: &str) -> String {
    let mut rest = key;
    let mut marks = [false; 4];
    'parts: loop {
        for (i, part) in ["ctrl-", "alt-", "shift-", "cmd-"].iter().enumerate() {
            if let Some(tail) = rest.strip_prefix(part) {
                marks[i] = true;
                rest = tail;
                continue 'parts;
            }
        }
        break;
    }
    let mut out: String = "⌃⌥⇧⌘"
        .chars()
        .zip(marks)
        .filter_map(|(c, on)| on.then_some(c))
        .collect();
    out.push_str(&match rest {
        "backspace" => "⌫".into(),
        "delete" => "⌦".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "tab" => "⇥".into(),
        "enter" => "↩".into(),
        "escape" => "⎋".into(),
        "space" => "Space".into(),
        "pageup" => "⇞".into(),
        "pagedown" => "⇟".into(),
        "home" => "↖".into(),
        "end" => "↘".into(),
        "insert" => "Ins".into(),
        key => key.to_uppercase(),
    });
    out
}

/// What a menu item shows about the window in front.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    enabled: bool,
    on: bool,
}
/// As the menus are now, in the order of the table.
struct Bar {
    items: Vec<Shown>,
    toolbar_hidden: bool,
    shortcuts: HashMap<String, String>,
}
impl Global for Bar {}

fn bind_shortcuts(cx: &mut App, overrides: &HashMap<String, String>) {
    let mut used = HashSet::new();
    let mut bindings = Vec::new();
    for entry in entries() {
        let key = active_key(entry.cmd, overrides);
        if key.is_empty() {
            continue;
        }
        if let Ok(binding) = KeyBinding::load(key, Box::new(Run(entry.cmd)), None, false, None, cx)
        {
            used.insert(key);
            bindings.push(binding);
        }
    }
    for (key, cmd) in ALSO {
        if !overrides.contains_key(*cmd) && !used.contains(*key) {
            bindings.push(KeyBinding::new(key, Run(cmd), None));
        }
    }
    cx.bind_keys(bindings);
}
pub fn sync_shortcuts(cx: &mut App) {
    let Some(next) = cx.try_global::<Settings>().map(|s| s.shortcuts.clone()) else {
        return;
    };
    let Some(prev) = cx.try_global::<Bar>().map(|b| b.shortcuts.clone()) else {
        return;
    };
    if prev == next {
        return;
    }
    cx.clear_key_bindings();
    input::bind(cx);
    bind_shortcuts(cx, &next);
    for (i, entry) in entries().enumerate() {
        let was = active_key(entry.cmd, &prev);
        let now = active_key(entry.cmd, &next);
        if was != now {
            platform::menubar::rebind(i, now);
        }
    }
    cx.global_mut::<Bar>().shortcuts = next;
}

fn build(lines: &'static [Line]) -> Vec<MenuItem> {
    let action = |cmd: &'static str| MenuItem::action(tr(cmd), Run(cmd));
    let mut items = vec![];
    for line in lines {
        match line {
            Item(cmd, _) => items.push(action(cmd)),
            Sub(name, lines) => {
                items.push(MenuItem::submenu(Menu::new(tr(name)).items(build(lines))))
            }
            Themes => {
                for (i, (_, themes)) in theme::groups().enumerate() {
                    if i > 0 {
                        items.push(MenuItem::separator())
                    }
                    items.extend(themes.into_iter().map(|(_, t)| action(t.name)))
                }
            }
            Services => items.push(MenuItem::os_submenu(
                tr("Services"),
                SystemMenuType::Services,
            )),
            Rule => items.push(MenuItem::separator()),
        }
    }
    items
}
pub fn install(cx: &mut App) {
    let shortcuts = cx.global::<Settings>().shortcuts.clone();
    bind_shortcuts(cx, &shortcuts);
    // Without a window only these still mean something.
    cx.on_action(|run: &Run, cx| match run.0 {
        "Quit Found" => quit(cx),
        "New Window" | "New Tab" => {
            let folder = cx.global::<Settings>().first_folder();
            launch(Tabs::new(folder), cx)
        }
        "Settings…" => Browser::open_settings("General", cx),
        "Routines…" => Browser::open_settings("Routines", cx),
        "About Found" => Browser::open_settings(settings::about::PAGE, cx),
        "Check for Updates…" => {
            let folder = cx.global::<Settings>().first_folder();
            launch_and(Tabs::new(folder), Some(run.0), cx)
        }
        "Hide Found" => cx.hide(),
        "Hide Others" => cx.hide_other_apps(),
        "Show All" => cx.unhide_other_apps(),
        _ => {}
    });
    cx.on_action(|cmd: &DockCommand, cx| {
        cx.activate(true);
        if cmd.0 == "New Window" {
            let folder = cx.global::<Settings>().first_folder();
            return launch(Tabs::new(folder), cx);
        }
        let target = cmd.0;
        let windows = cx.window_stack().unwrap_or_else(|| cx.windows());
        for w in windows.into_iter().filter_map(|w| w.downcast::<Browser>()) {
            let handled = w.update(cx, |app, w, cx| {
                if app.page.is_none() {
                    w.activate_window();
                    app.run(target, w, cx);
                    true
                } else {
                    false
                }
            });
            if handled.is_ok_and(|done| done) {
                return;
            }
        }
        let folder = cx.global::<Settings>().first_folder();
        launch_and(Tabs::new(folder), Some(target), cx);
    });
    cx.on_action(|open: &DockOpen, cx| {
        cx.activate(true);
        let path = open.0.clone();
        let windows = cx.window_stack().unwrap_or_else(|| cx.windows());
        for w in windows.into_iter().filter_map(|w| w.downcast::<Browser>()) {
            let focused = w.update(cx, |app, w, _| {
                if app.page.is_none() && app.pane().path() == path.as_path() {
                    w.activate_window();
                    true
                } else {
                    false
                }
            });
            if focused.is_ok_and(|done| done) {
                return;
            }
        }
        launch(Tabs::new(path), cx);
    });
    let bar = BAR.iter();
    cx.set_menus(bar.map(|(name, lines)| Menu::new(tr(name)).items(build(lines))));
    let made = platform::menubar::adopt();
    for (group, themes) in theme::groups() {
        let first = entries().position(|e| e.cmd == themes[0].1.name);
        if let Some(first) = first {
            platform::menubar::head(first, &tr(group.title()))
        }
    }
    // Drawn offscreen there is no menu bar.
    let expected = if cfg!(feature = "snapshots") {
        0
    } else {
        table().len()
    };
    debug_assert_eq!(made, expected, "each item belongs to one command");
    if made > 0 {
        // GPUI's menu builder passes literal "tab"/"enter" instead of "\t"/"\r";
        // rebind any entry using those keys so NSMenuItem equivalents work on launch.
        for (i, entry) in table().iter().enumerate() {
            let key = active_key(entry.cmd, &shortcuts);
            if key.ends_with("tab") || key.ends_with("enter") {
                platform::menubar::rebind(i, key);
            }
        }
    }
    let new = Shown {
        enabled: true,
        on: false,
    };
    cx.set_global(Bar {
        items: vec![new; table().len()],
        toolbar_hidden: false,
        shortcuts,
    });
    cx.set_global(Dock::default());
    sync_dock(cx);
}

/// Update the menu bar when no windows remain open so only app-level commands stay enabled.
pub fn sync_windowless(cx: &mut App) {
    const WINDOWLESS: &[&str] = &[
        "About Found",
        "Quit Found",
        "New Window",
        "New Tab",
        "Settings…",
        "Check for Updates…",
        "Welcome to Found",
        "Hide Found",
        "Hide Others",
        "Show All",
    ];
    if !cx.has_global::<Bar>() {
        return;
    }
    let bar = cx.global_mut::<Bar>();
    for (i, Entry { cmd, .. }) in table().iter().enumerate() {
        let now = Shown {
            enabled: WINDOWLESS.contains(cmd),
            on: false,
        };
        let old = bar.items[i];
        if now != old {
            if now.enabled != old.enabled {
                platform::menubar::enable(i, now.enabled);
            }
            if now.on != old.on {
                platform::menubar::check(i, now.on);
            }
            bar.items[i] = now;
        }
    }
}

fn dock_labels(folders: &[PathBuf]) -> Vec<String> {
    let folders: Vec<_> = folders.iter().map(|p| p.as_path()).collect();
    let told = paths::told_apart(&folders).into_iter();
    told.map(|(name, inside)| paths::titled(name, inside))
        .collect()
}

pub fn sync_dock(cx: &mut App) {
    let Some(settings) = cx.try_global::<Settings>() else {
        return;
    };
    let folders = settings.layout.dock_folders();
    if cx
        .try_global::<Dock>()
        .is_some_and(|d| d.0.as_deref() == Some(folders.as_slice()))
    {
        return;
    }
    let labels = dock_labels(&folders);
    let mut items = vec![
        MenuItem::action(tr("New Found Window"), DockCommand("New Window")),
        MenuItem::action(tr("Find…"), DockCommand("Find")),
        MenuItem::separator(),
        MenuItem::action(tr("Go to Folder…"), DockCommand("Go to Folder…")),
        MenuItem::action(tr("Command Palette…"), DockCommand("Command Palette…")),
    ];
    if !folders.is_empty() {
        items.push(MenuItem::separator());
        for (path, label) in folders.iter().cloned().zip(labels) {
            items.push(MenuItem::action(label, DockOpen(path)));
        }
    }
    cx.set_dock_menu(items);
    cx.set_global(Dock(Some(folders)));
}
pub fn quit(cx: &mut App) {
    cx.global_mut::<session::Windows>().quitting = true;
    cx.quit()
}

impl Browser {
    /// Whether a command would do anything now. Menus, toolbar, palette and
    /// shortcuts all ask here.
    pub fn enabled(&self, cmd: &str) -> bool {
        let (in_repo, has_remote) = match cmd {
            "Open Remote" => self.git_state(),
            "Stage Selection"
            | "Unstage Selection"
            | "Initialize Repository…"
            | "Open Git Window"
            | "New Worktree…"
            | "Switch Branch…"
            | "Merge Branch…"
            | "Git Changes"
            | projects::changed::ONLY
            | "Git History"
            | "Copy Relative Path"
            | "Commit Staged…"
            | "Fetch…"
            | "Pull…"
            | "Push…" => (self.in_repo(), false),
            _ => (false, false),
        };
        self.enabled_with(cmd, in_repo, has_remote)
    }
    fn enabled_with(&self, cmd: &str, in_repo: bool, has_remote: bool) -> bool {
        if self.page == Some(intro::PAGE) {
            return GREETING.contains(&cmd);
        }
        if self.is_about_git()
            && (projects::offers(cmd, in_repo, has_remote)
                || self.github_enabled(cmd) == Some(true))
        {
            return true;
        }
        if self.page.is_some() {
            if self.page == Some(menubar_panel::PAGE) {
                return self.bar_can(cmd);
            }
            // Settings have no files; what is about those goes elsewhere.
            return ALWAYS.contains(&cmd) || theme::index(cmd).is_some();
        }
        let p = self.pane();
        let n = p.selected.len();
        let searching = p.searching();
        let icons = p.opts.mode == 0 && !searching;
        if self.is_sealed(cmd) {
            return false;
        }
        if let Some(can) = self.github_enabled(cmd) {
            return can;
        }
        match cmd {
            "Stage Selection" | "Unstage Selection" => n > 0 && in_repo && !p.find.projects,
            "Initialize Repository…" => !in_repo && !p.find.projects,
            "Open in Editor" | "Run" | "Build" | "Set Up Run and Build…" if p.find.projects => {
                n == 1
            }
            "Open Remote" => has_remote,
            "Folders First" => !p.find.projects,
            "Branch" | "Changes" | "Location" | settings::PROJECT_ORDER => p.find.projects,
            projects::changed::ONLY => in_repo && !searching,
            "Open Git Window" | "New Worktree…" | "Switch Branch…" | "Merge Branch…" | "Git Changes" | "Git History"
            | "Copy Relative Path" | "Commit Staged…" | "Fetch…" | "Pull…" | "Push…" => in_repo,
            "Back" => p.find.projects || p.history.can(false),
            "Forward" => p.history.can(true),
            "Enclosing Folder" => p.path().parent().is_some(),
            beside::PANEL => bar::way(&self.target(self.active)).len() > 1,
            "Larger Icons" => {
                if icons {
                    p.opts.size < 200.
                } else {
                    self.settings.zoom < settings::ZOOM_MAX - 0.01
                }
            }
            "Smaller Icons" => {
                if icons {
                    p.opts.size > 40.
                } else {
                    self.settings.zoom > settings::ZOOM_MIN + 0.01
                }
            }
            "Actual Size" => {
                if icons {
                    (p.opts.size - 72.).abs() > 0.5
                } else {
                    (self.settings.zoom - 1.0).abs() > 0.01
                }
            }
            "New Folder" | "New File" => !searching,
            "Paste" | "Move Item Here" => !searching && self.clip.files > 0,
            "Go to Copied Path" => self.clip.text,
            "Undo" => self.undoable.0,
            "Redo" => self.undoable.1,
            "Reopen Closed Tab" => self.tabs.can_reopen(),
            "Show Next Tab"
            | "Show Previous Tab"
            | "Last Tab"
            | "Close Other Tabs"
            | "Move Tab to New Window" => self.tabs.open.len() > 1,
            "Place Shelf Here" | "Copy Shelf Here" | "Move Shelf Here" => {
                !searching && self.shelf > 0
            }
            "Clear Shelf" => self.shelf > 0,
            "Switch Pane" | "Swap Panes" | "Compare Panes" | "Copy Path from Other Pane" => {
                self.panes.len() == 2
            }
            "Select Differences" => self.has_differences(),
            "Open in Other Pane" => n == 1 && p.leads_on(),
            "Open in Default App" => n > 0 || archive::covers(p.path()),
            "Extract Here" | "Extract To…" => self.can_extract(),
            "Duplicate" => n > 0 && !searching,
            "Stop" => self.has_runs(true),
            run::OUTPUT => self.has_runs(false),
            // The archive needs one folder to be in.
            "Compress" => n > 0 && p.is_together(),
            // What it shows may be gone by now, and it still has to close.
            "Quick Look" => n > 0 || !self.previewed.is_empty(),
            "Open in New Tab" => n > 0 && p.leads_on(),
            "Add to Sidebar" => n > 0 && p.has_folder(),
            "Copy to Other Pane" | "Move to Other Pane" | "Send to Other Pane" => {
                n > 0 && self.panes.len() == 2
            }
            "Open"
            | "Open Selection"
            | "Rename"
            | "Add to Shelf"
            | "Move to Trash"
            | "Delete Immediately…"
            | "Cut"
            | "Copy"
            | "Show in Its Folder" => n > 0,
            _ if platform::tags::NAMES.contains(&cmd) => n > 0,
            _ => cmd
                .strip_prefix("Tab ")
                .and_then(|n| n.parse::<usize>().ok())
                .is_none_or(|n| n <= self.tabs.open.len()),
        }
    }
    /// Switches that are on, for checkmarks and lit toolbar buttons.
    pub fn is_on(&self, cmd: &str) -> bool {
        self.is_on_with(cmd, None)
    }
    fn is_on_with(&self, cmd: &str, tagged_mask: Option<u8>) -> bool {
        let o = self.pane().opts;
        let sorted = if self.lists_projects() {
            self.settings.project_list.sort
        } else {
            Some(o.sort)
        };
        match cmd {
            "Two Panes" => self.panes.len() == 2,
            "Compare Panes" => self.compare.on,
            projects::changed::ONLY => self.pane().only_changes(),
            "Get Info" => self.inspector,
            "Show Hidden Files" => {
                o.hidden || self.settings.always_hidden == settings::AlwaysHidden::All
            }
            "Show Folder Sizes" => self.settings.sizes,
            "Folders First" => o.first && !self.lists_projects(),
            settings::PROJECT_ORDER => {
                self.lists_projects() && self.settings.project_list.sort.is_none()
            }
            "Always Show Tab Bar" => self.settings.always_show_tabs(),
            "Show Path Bar" => !self.settings.touches.no_bar,
            _ => {
                settings::MODES.get(o.mode) == Some(&cmd)
                    || sorted.is_some_and(|(by, _)| settings::title(by) == cmd)
                    || theme::index(cmd) == Some(self.settings.worn())
                    || theme::Appearance::named(cmd) == Some(self.settings.appearance)
                    || match tagged_mask {
                        Some(mask) => tag_bit(cmd).is_some_and(|bit| mask & bit != 0),
                        None => self.tagged(cmd),
                    }
            }
        }
    }
    /// Bitmask of tag IDs (1..=7) shared by every selected item.
    fn tagged_mask(&self) -> u8 {
        let p = self.pane();
        if p.selected.is_empty() || p.selected.len() > 500 {
            return 0;
        }
        let mut common = 0xFEu8;
        for path in p.selected.iter() {
            let Some((_, dots)) = self.tags.get(path) else {
                return 0;
            };
            let mut item_mask = 0u8;
            for &c in dots.slice() {
                if (1..8).contains(&c) {
                    item_mask |= 1u8 << c;
                }
            }
            common &= item_mask;
            if common == 0 {
                return 0;
            }
        }
        common
    }
    /// Every selected item has this tag. Only what was already read counts.
    fn tagged(&self, cmd: &str) -> bool {
        let Some(id) = platform::tags::NAMES
            .iter()
            .position(|n| *n == cmd)
            .filter(|id| *id > 0)
        else {
            return false;
        };
        let p = self.pane();
        // A menu for thousands of items must not cost a walk through them all.
        !p.selected.is_empty()
            && p.selected.len() <= 500
            && p.selected.iter().all(|path| {
                self.tags
                    .get(path)
                    .is_some_and(|(_, colors)| colors.contains(id))
            })
    }
    /// Called while drawing. `w` must be the window in front.
    pub fn sync_menus(&self, w: &Window, cx: &mut Cx) {
        if !w.is_window_active() {
            return;
        }
        // Hoist per-frame invariants so syncing ~120 menu items stays O(N) with zero rescans.
        let hidden = self.settings.layout.toolbar_hidden();
        let typing = self.typing_in(w, cx);
        let editing_layout = match self.panel {
            "Customize Toolbar" => Some(self.panel),
            _ if self.panel == "Edit Sidebar" || self.page == Some("Sidebar") => {
                Some("Edit Sidebar")
            }
            _ => None,
        };
        let (in_repo, has_remote) = if self.page.is_none() || self.is_about_git() {
            self.git_state()
        } else {
            (false, false)
        };
        let tagged_mask = self.tagged_mask();
        let mut updates: smallvec::SmallVec<[(usize, Shown, Shown); 16]> = smallvec::SmallVec::new();
        let mut rename_toolbar: Option<usize> = None;
        {
            let bar = cx.global::<Bar>();
            for (i, Entry { cmd, .. }) in entries().enumerate() {
                let enabled =
                    self.allows_with(cmd, typing, editing_layout, in_repo, has_remote, cx);
                let on = self.is_on_with(cmd, Some(tagged_mask));
                let now = Shown { enabled, on };
                let old = bar.items[i];
                if *cmd == "Hide Toolbar" && bar.toolbar_hidden != hidden {
                    rename_toolbar = Some(i);
                }
                if now != old {
                    updates.push((i, old, now));
                }
            }
        }
        if let Some(i) = rename_toolbar {
            let title = if hidden { "Show Toolbar" } else { "Hide Toolbar" };
            platform::menubar::rename(i, &tr(title));
            cx.global_mut::<Bar>().toolbar_hidden = hidden;
        }
        if !updates.is_empty() {
            let bar = cx.global_mut::<Bar>();
            for (i, old, now) in updates {
                if now.enabled != old.enabled {
                    platform::menubar::enable(i, now.enabled)
                }
                if now.on != old.on {
                    platform::menubar::check(i, now.on)
                }
                bar.items[i] = now;
            }
        }
    }
    pub fn dispatch(&mut self, run: &Run, w: &mut Window, cx: &mut Cx) {
        let cmd = run.0;
        if matches!(cmd, "Show Next Tab" | "Show Previous Tab")
            && self.turn_page(cmd == "Show Previous Tab", w, cx)
        {
            return;
        }
        if !self.allows(cmd, w, cx) {
            if self.page.is_none() && self.panel.is_empty() {
                self.refuse(cmd, cx);
            }
            return;
        }
        if self.typing_in(w, cx).is_some()
            && let Some(edit) = editing(cmd)
        {
            return w.dispatch_action(edit, cx);
        }
        if self.editing_text(w, cx).is_some() && inspector::dispatch_editor_edit(cmd, w, cx) {
            return;
        }
        self.run(cmd, w, cx)
    }
    fn typing_in(&self, w: &Window, cx: &App) -> Option<&Entity<input::TextInput>> {
        [&self.input, &self.other]
            .into_iter()
            .chain(self.projects.github.fields())
            .find(|f| f.focus_handle(cx).is_focused(w))
    }
    /// While text is being edited, the Edit menu belongs to the text and the
    /// commands that change files stay out of the way.
    pub fn allows(&self, cmd: &str, w: &Window, cx: &App) -> bool {
        let typing = self.typing_in(w, cx);
        let editor = self.editing_text(w, cx);
        let editing_layout = match self.panel {
            "Customize Toolbar" => Some(self.panel),
            _ if self.panel == "Edit Sidebar" || self.page == Some("Sidebar") => {
                Some("Edit Sidebar")
            }
            _ => None,
        };
        let (in_repo, has_remote) = match cmd {
            "Open Remote" => self.git_state(),
            "Stage Selection"
            | "Unstage Selection"
            | "Initialize Repository…"
            | "Open Git Window"
            | "New Worktree…"
            | "Switch Branch…"
            | "Merge Branch…"
            | "Git Changes"
            | projects::changed::ONLY
            | "Git History"
            | "Copy Relative Path"
            | "Commit Staged…"
            | "Fetch…"
            | "Pull…"
            | "Push…" => (self.in_repo(), false),
            _ => (false, false),
        };
        if let Some(editor) = editor {
            if editing(cmd).is_some() {
                return editor.read(cx).can(cmd);
            }
            return match cmd {
                _ if leaves(cmd) || ELSEWHERE.contains(&cmd) => {
                    self.enabled_with(cmd, in_repo, has_remote)
                }
                "Zoom" | "New Window" | "Close" => self.enabled_with(cmd, in_repo, has_remote),
                _ => false,
            };
        }
        self.allows_with(cmd, typing, editing_layout, in_repo, has_remote, cx)
    }
    fn allows_with(
        &self,
        cmd: &str,
        typing: Option<&Entity<input::TextInput>>,
        editing_layout: Option<&'static str>,
        in_repo: bool,
        has_remote: bool,
        cx: &App,
    ) -> bool {
        let Some(field) = typing else {
            if let Some(name) = editing_layout.filter(|_| matches!(cmd, "Undo" | "Redo")) {
                return cx.global::<jobs::Jobs>().layout_edit(name, cmd == "Redo");
            }
            return reaches(self.panel, cmd) && self.enabled_with(cmd, in_repo, has_remote);
        };
        if editing(cmd).is_some() {
            return field.read(cx).can(cmd);
        }
        match cmd {
            _ if leaves(cmd) || ELSEWHERE.contains(&cmd) => {
                self.enabled_with(cmd, in_repo, has_remote)
            }
            "Zoom" | "New Window" | "Close" => self.enabled_with(cmd, in_repo, has_remote),
            "Back" | "Forward" if self.panel == "Find" && self.pane().find.projects => {
                self.enabled_with(cmd, in_repo, has_remote)
            }
            // The list of projects opens with the keyboard in its search.
            _ if self.panel == "Find"
                && self.pane().find.projects
                && (settings::titled(cmd).is_some() || cmd == settings::PROJECT_ORDER) =>
            {
                true
            }
            // The project is the one chosen in the list below.
            _ if self.panel == "Find"
                && self.pane().find.projects
                && self.github_enabled(cmd) == Some(true) =>
            {
                true
            }
            // From the search field the results are still at hand.
            "Enclosing Folder" | "Open Selection" => {
                self.panel == "Find" && self.enabled_with(cmd, in_repo, has_remote)
            }
            _ => false,
        }
    }
}

fn tag_bit(cmd: &str) -> Option<u8> {
    match cmd {
        "Gray" => Some(1 << 1),
        "Green" => Some(1 << 2),
        "Purple" => Some(1 << 3),
        "Blue" => Some(1 << 4),
        "Yellow" => Some(1 << 5),
        "Red" => Some(1 << 6),
        "Orange" => Some(1 << 7),
        _ => None,
    }
}

/// What a command of the Edit menu does to text.
fn editing(cmd: &str) -> Option<Box<dyn Action>> {
    Some(match cmd {
        "Undo" => Box::new(input::Undo),
        "Redo" => Box::new(input::Redo),
        "Cut" => Box::new(input::Cut),
        "Copy" => Box::new(input::Copy),
        "Paste" => Box::new(input::Paste),
        "Select All" => Box::new(input::SelectAll),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn shortcuts_are_unique_and_written_like_macos() {
        let mut seen = HashMap::new();
        for Entry { cmd, key, .. } in entries().filter(|e| !e.key.is_empty()) {
            assert_eq!(seen.insert(key, cmd), None, "{key} is used twice");
            assert!(Keystroke::parse(key).is_ok(), "{key}");
            assert_eq!(normalize_key(key).as_deref(), Some(*key), "{key}");
        }
        for (key, cmd) in ALSO {
            assert!(!seen.contains_key(key), "{key} is used twice");
            assert!(commands().any(|c| c == *cmd), "{cmd}");
        }
        assert_eq!(glyphs("shift-cmd-n"), "⇧⌘N");
        assert_eq!(glyphs("cmd--"), "⌘-");
        assert_eq!(glyphs("ctrl-shift-tab"), "⌃⇧⇥");
        assert_eq!(glyphs("alt-cmd-delete"), "⌥⌘⌦");
        assert_eq!(glyphs("cmd-enter"), "⌘↩");
        assert_eq!(glyphs(""), "");
    }
    #[::core::prelude::v1::test]
    fn nothing_happens_to_files_behind_a_panel() {
        let risky = [
            "Move to Trash",
            "Delete Immediately…",
            "Undo",
            "Paste",
            "Rename",
            "Open Selection",
            "Move to Other Pane",
            "New Folder",
        ];
        let panels = [
            settings::about::LICENSES,
            "Error",
            "Edit Sidebar",
            "Customize Toolbar",
            "View Options",
            beside::PANEL,
            "Confirm",
        ];
        for panel in panels {
            for cmd in risky {
                assert!(!reaches(panel, cmd), "{cmd} behind {panel}")
            }
            assert!(reaches(panel, "Quit Found"), "{panel}");
        }
        assert!(risky.iter().all(|cmd| reaches("", cmd)));
        // The popovers are about the view and the way, which go on.
        assert!(reaches("View Options", "as Icons") && reaches("View Options", "Larger Icons"));
        assert!(reaches(beside::PANEL, "Enclosing Folder"));
        assert!(reaches("Edit Sidebar", "New Tab") && !reaches("Confirm", "New Tab"));
        // Nor is a new name lost to what comes after it.
        assert!(
            ["Find", "New Tab", "Command Palette", "Close", "Settings"].map(goes_on) == [true; 5]
        );
        assert!(["Accept", "Dismiss", "Copy", "Hide Found"].map(goes_on) == [false; 4]);
    }
    #[::core::prelude::v1::test]
    fn custom_shortcuts_normalize_and_detect_conflicts() {
        assert_eq!(normalize_key("cmd-shift-N").as_deref(), Some("shift-cmd-n"));
        assert_eq!(normalize_key("f2").as_deref(), Some("f2"));
        assert_eq!(normalize_key("").as_deref(), Some(""));
        assert_eq!(normalize_key("a"), None);
        assert_eq!(normalize_key("shift-a"), None);
        assert_eq!(normalize_key("cmd-a cmd-b"), None);

        let mut map = HashMap::from([
            ("New Folder".into(), "cmd-n".into()),
            ("Rename".into(), "f2".into()),
            ("Unknown Command".into(), "cmd-u".into()),
            ("Copy".into(), "cmd-c".into()),
            ("Cut".into(), "invalid bare".into()),
        ]);
        normalize_shortcuts(&mut map);
        // Taking cmd-n for New Folder automatically unbinds New Window's default cmd-n.
        assert_eq!(active_key("New Folder", &map), "cmd-n");
        assert_eq!(active_key("New Window", &map), "");
        assert_eq!(active_key("Rename", &map), "f2");
        assert!(!map.contains_key("Unknown Command"));
        assert!(!map.contains_key("Copy"));
        assert!(!map.contains_key("Cut"));
        assert_eq!(
            conflict("New Window", "cmd-n", &map).map(|e| e.cmd),
            Some("New Folder")
        );
        assert!(conflict("New Folder", "cmd-n", &map).is_none());
        assert_eq!(shortcut("Rename", &map), "F2");
        assert_eq!(shortcut("New Window", &map), "");
        assert!(matches_key("New Folder", "cmd-n", &map));
        assert!(!matches_key("New Window", "cmd-n", &map));
        assert!(matches_key("Back", "cmd-left", &map));
        assert!(matches_base_key("New Folder", "n", &map));
        assert!(matches_base_key("New File", "n", &map));
        assert!(!matches_base_key("New Window", "n", &map));
        // Reassigning a secondary shortcut overrides ALSO lookup.
        map.insert("Enclosing Folder".into(), "cmd-left".into());
        assert!(matches_key("Enclosing Folder", "cmd-left", &map));
        assert!(!matches_key("Back", "cmd-left", &map));
    }
    #[::core::prelude::v1::test]
    fn dock_labels_disambiguate_duplicate_folder_names() {
        let folders = vec![
            PathBuf::from("/tmp/Desktop"),
            PathBuf::from("/tmp/alpha/skills"),
            PathBuf::from("/tmp/beta/skills"),
        ];
        assert_eq!(
            dock_labels(&folders),
            vec!["Desktop", "skills — alpha", "skills — beta"]
        );
    }
}
