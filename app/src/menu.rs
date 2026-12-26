//! Every command, its place in the menu bar and its shortcut, in one table.
//! The palette, toolbar and keymap read the same table, so none of them can
//! offer a command or a key the menus do not have.
use super::*;

/// Carries the command by name. One type keeps a single handler per window.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = found, no_json, no_register)]
pub struct Run(pub &'static str);
/// macOS asks which items to dim by action type alone. This one has no
/// handler, so an item that carries it is dimmed but still shows its key.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = found, no_json, no_register)]
struct Unavailable(&'static str);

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
    Item("Size", ""),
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
const BAR: &[(&str, &[Line])] = &[
    (
        "Found",
        &[
            Item("About Found", ""),
            Rule,
            Item("Settings…", "cmd-,"),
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
            Item("Close", "cmd-w"),
            Item("Reopen Closed Tab", "shift-cmd-t"),
            Rule,
            Item("Get Info", "cmd-i"),
            Item("Rename", ""),
            Item("Duplicate", "cmd-d"),
            Item("Compress", ""),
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
            Rule,
            Sub("Theme", &[Themes]),
            Rule,
            Item("Two Panes", "shift-cmd-2"),
            Item("Toggle Sidebar", "ctrl-cmd-s"),
            Item("Always Show Tab Bar", ""),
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
            Item("Go to Copied Path", ""),
            Item("Command Palette…", "cmd-k"),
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
    "Settings…",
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
];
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
    key: &'static str,
    pub menu: &'static str,
    sub: &'static str,
}
impl Entry {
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
            Themes => out.extend(theme::all().map(|t| Entry {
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
pub fn commands() -> impl Iterator<Item = &'static str> {
    entries().map(|e| e.cmd)
}
/// The shortcut as macOS writes it, "⇧⌘N", or nothing.
pub fn shortcut(cmd: &str) -> String {
    glyphs(entries().find(|e| e.cmd == cmd).map_or("", |e| e.key))
}
fn glyphs(key: &str) -> String {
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
        "up" => "↑".into(),
        "down" => "↓".into(),
        "tab" => "⇥".into(),
        key => key.to_uppercase(),
    });
    out
}

/// What the menus show about the window in front. They are built again only
/// when this changes, so moving through a folder normally builds nothing.
#[derive(Clone, Default, PartialEq)]
pub struct Shown {
    off: Vec<&'static str>,
    on: Vec<&'static str>,
    toolbar_hidden: bool,
}
impl Global for Shown {}

fn build(lines: &'static [Line], state: &Shown) -> Vec<MenuItem> {
    let action = |cmd: &'static str| {
        let title = tr(match cmd {
            "Hide Toolbar" if state.toolbar_hidden => "Show Toolbar",
            cmd => cmd,
        });
        let item = if state.off.contains(&cmd) {
            MenuItem::action(title, Unavailable(cmd))
        } else {
            MenuItem::action(title, Run(cmd))
        };
        item.checked(state.on.contains(&cmd))
    };
    let mut items = vec![];
    for line in lines {
        match line {
            Item(cmd, _) => items.push(action(cmd)),
            Sub(name, lines) => {
                items.push(MenuItem::submenu(
                    Menu::new(tr(name)).items(build(lines, state)),
                ));
            }
            Themes => items.extend(theme::all().map(|t| action(t.name))),
            Services => items.push(MenuItem::os_submenu(
                tr("Services"),
                SystemMenuType::Services,
            )),
            Rule => items.push(MenuItem::separator()),
        }
    }
    items
}
fn show(state: &Shown, cx: &mut App) {
    cx.set_menus(
        BAR.iter()
            .map(|(name, lines)| Menu::new(tr(name)).items(build(lines, state))),
    );
}
pub fn install(cx: &mut App) {
    let shortcuts = || entries().filter(|e| !e.key.is_empty());
    cx.bind_keys(
        shortcuts()
            .map(|e| KeyBinding::new(e.key, Run(e.cmd), None))
            .chain(shortcuts().map(|e| KeyBinding::new(e.key, Unavailable(e.cmd), Some("Menu"))))
            .chain(
                ALSO.iter()
                    .map(|(key, cmd)| KeyBinding::new(key, Run(cmd), None)),
            ),
    );
    // Without a window only these still mean something.
    cx.on_action(|run: &Run, cx| match run.0 {
        "Quit Found" => quit(cx),
        "New Window" | "New Tab" => {
            let folder = cx.global::<Settings>().first_folder();
            launch(Tabs::new(folder), cx)
        }
        "Settings…" => Browser::open_settings("General", cx),
        "Hide Found" => cx.hide(),
        "Hide Others" => cx.hide_other_apps(),
        "Show All" => cx.unhide_other_apps(),
        _ => {}
    });
    let state = Shown::default();
    show(&state, cx);
    cx.set_global(state);
}
pub fn quit(cx: &mut App) {
    cx.global_mut::<session::Windows>().quitting = true;
    cx.quit()
}

impl Browser {
    /// Whether a command would do anything now. Menus, toolbar, palette and
    /// shortcuts all ask here.
    pub fn enabled(&self, cmd: &str) -> bool {
        if self.page.is_some() {
            // Settings have no files; what is about those goes elsewhere.
            return ALWAYS.contains(&cmd) || theme::index(cmd).is_some();
        }
        let p = self.pane();
        let n = p.selected.len();
        let searching = !p.query.is_empty();
        let icons = p.opts.mode == 0 && !searching;
        let folder = || {
            p.rows
                .iter()
                .any(|e| e.is_folder() && p.selected.contains(&e.path))
        };
        match cmd {
            "Back" => p.history.can(false),
            "Forward" => p.history.can(true),
            "Enclosing Folder" => p.path().parent().is_some(),
            "Larger Icons" => icons && p.opts.size < 200.,
            "Smaller Icons" => icons && p.opts.size > 40.,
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
            "Copy Shelf Here" | "Move Shelf Here" => !searching && self.shelf > 0,
            "Clear Shelf" => self.shelf > 0,
            "Duplicate" => n > 0 && !searching,
            "Open in New Tab" | "Add to Sidebar" => n > 0 && folder(),
            "Copy to Other Pane" | "Move to Other Pane" | "Send to Other Pane" => {
                n > 0 && self.panes.len() == 2
            }
            "Open"
            | "Open Selection"
            | "Rename"
            | "Compress"
            | "Quick Look"
            | "Add to Shelf"
            | "Move to Trash"
            | "Delete Immediately…"
            | "Cut"
            | "Copy"
            | "Share"
            | "Tags"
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
        let o = self.pane().opts;
        match cmd {
            "Two Panes" => self.panes.len() == 2,
            "Get Info" => self.inspector,
            "Show Hidden Files" => o.hidden,
            "Show Folder Sizes" => self.settings.sizes,
            "Folders First" => o.first,
            "Always Show Tab Bar" => !self.settings.hide_tabs,
            _ => {
                settings::MODES.get(o.mode) == Some(&cmd)
                    || settings::FIELDS.get(o.sort.0) == Some(&cmd)
                    || theme::index(cmd) == Some(self.settings.theme)
                    || self.tagged(cmd)
            }
        }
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
                    .is_some_and(|(_, colors)| colors.contains(&id))
            })
    }
    /// Called while drawing. `w` must be the window in front.
    pub fn sync_menus(&mut self, w: &Window, cx: &mut Cx) {
        if !w.is_window_active() {
            return;
        }
        let state = Shown {
            off: commands().filter(|c| !self.allows(c, w, cx)).collect(),
            on: commands().filter(|c| self.is_on(c)).collect(),
            toolbar_hidden: self.settings.layout.toolbar_hidden(),
        };
        if *cx.global::<Shown>() != state {
            show(&state, cx);
            *cx.global_mut::<Shown>() = state;
        }
    }
    pub fn dispatch(&mut self, run: &Run, w: &mut Window, cx: &mut Cx) {
        let cmd = run.0;
        if !self.allows(cmd, w, cx) {
            return;
        }
        if self.typing_in(w, cx).is_some()
            && let Some(edit) = editing(cmd)
        {
            return w.dispatch_action(edit, cx);
        }
        self.run(cmd, w, cx)
    }
    fn typing_in(&self, w: &Window, cx: &App) -> Option<&Entity<input::TextInput>> {
        [&self.input, &self.other]
            .into_iter()
            .find(|f| f.focus_handle(cx).is_focused(w))
    }
    /// While text is being edited, the Edit menu belongs to the text and the
    /// commands that change files stay out of the way.
    fn allows(&self, cmd: &str, w: &Window, cx: &App) -> bool {
        let Some(field) = self.typing_in(w, cx) else {
            return self.enabled(cmd);
        };
        if editing(cmd).is_some() {
            return field.read(cx).can(cmd);
        }
        match cmd {
            "Quit Found" | "Hide Found" | "Hide Others" | "Show All" | "Minimize" | "Zoom"
            | "New Window" | "New Tab" | "Close" | "Find" | "Command Palette…"
            | "Go to Folder…" => self.enabled(cmd),
            // From the search field the results are still at hand.
            "Enclosing Folder" | "Open Selection" => self.panel == "Find" && self.enabled(cmd),
            _ => false,
        }
    }
}

/// What a command of the Edit menu does to text.
fn editing(cmd: &str) -> Option<Box<dyn gpui::Action>> {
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
        }
        for (key, cmd) in ALSO {
            assert!(!seen.contains_key(key), "{key} is used twice");
            assert!(commands().any(|c| c == *cmd), "{cmd}");
        }
        assert_eq!(glyphs("shift-cmd-n"), "⇧⌘N");
        assert_eq!(glyphs("cmd--"), "⌘-");
        assert_eq!(glyphs("ctrl-shift-tab"), "⌃⇧⇥");
        assert_eq!(glyphs(""), "");
    }
}
