use super::*;
use serde::{Deserialize, Serialize};
use view::*;
pub const MODES: [&str; 3] = ["as Icons", "as List", "as Columns"];
pub const FIELDS: [&str; 5] = ["Name", "Date Modified", "Date Created", "Size", "Kind"];
pub const TOGGLES: [&str; 4] = ["Show Modified", "Show Created", "Show Size", "Show Kind"];
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Options {
    pub mode: usize,
    pub sort: (usize, bool),
    pub first: bool,
    pub hidden: bool,
    pub size: f32,
    pub fields: [bool; 4],
}
impl Default for Options {
    fn default() -> Self {
        Self {
            mode: 1,
            sort: (0, true),
            first: true,
            hidden: false,
            size: 72.,
            fields: [true, false, true, true],
        }
    }
}
impl Options {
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
struct Patch {
    mode: Option<usize>,
    sort: Option<(usize, bool)>,
    first: Option<bool>,
    hidden: Option<bool>,
    size: Option<f32>,
    fields: Option<[bool; 4]>,
    inside: bool,
    reset: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub base: Options,
    folders: HashMap<PathBuf, Patch>,
    pub everywhere: bool,
    pub density: i8,
    pub dates: usize,
    pub hide_extensions: bool,
    pub sizes: bool,
    pub still: bool,
}
impl Global for Settings {}
impl Settings {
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
                o.fields = p.fields.unwrap_or(o.fields);
            }
        }
        o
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
        p.fields = (o.fields != b.fields).then_some(o.fields);
        p.hidden = (o.hidden != b.hidden).then_some(o.hidden);
        if *p == Patch::default() {
            self.folders.remove(&path);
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
            let next = self.settings.get(p.path());
            if before.mode != next.mode {
                p.scroll = Default::default();
                p.expanded.clear();
            }
            if before.mode != next.mode
                || before.sort != next.sort
                || before.first != next.first
                || before.hidden != next.hidden
                || p.sizes != self.settings.sizes
            {
                self.load(i, cx)
            } else {
                p.opts = next;
            }
        }
        cx.notify();
    }
    pub fn option(&mut self, cmd: &str, delta: f32, cx: &mut Cx) {
        let path = self.pane().path().to_owned();
        if matches!(
            cmd,
            "Forget All" | "Forget Exceptions" | "Use as Default" | "Use Global" | "Inherit"
        ) {
            self.remember(
                operations::Work::Preferences(Box::new(self.settings.clone())),
                0,
            )
        }
        let s = &mut self.settings;
        let global = self.panel == "Views"
            || (self.panel != "View Options"
                && (if cmd == "Show Hidden Files" {
                    !path
                        .ancestors()
                        .any(|a| s.folders.get(a).is_some_and(|p| p.hidden.is_some()))
                } else {
                    s.everywhere
                        && !path
                            .ancestors()
                            .any(|a| s.folders.get(a).is_some_and(|p| p.inside || a == path))
                }));
        let mut o = if global { s.base } else { s.get(&path) };
        match cmd {
            "Apply Inside" => {
                let p = s.folders.entry(path).or_default();
                p.inside = !p.inside
            }
            "Use as Default" => {
                s.base = s.get(&path);
                s.folders.remove(&path);
            }
            "Use Global" => {
                s.folders.insert(
                    path,
                    Patch {
                        reset: true,
                        ..Default::default()
                    },
                );
            }
            "Inherit" => {
                s.folders.remove(&path);
            }
            "Forget Exceptions" => s.folders.retain(|a, _| a == &path || !a.starts_with(&path)),
            "Forget All" => s.folders.clear(),
            "Change Everywhere" => s.everywhere = !s.everywhere,
            "Show Folder Sizes" => s.sizes = !s.sizes,
            "Show Extensions" => s.hide_extensions = !s.hide_extensions,
            "Animate Changes" => s.still = !s.still,
            "Row Height" => s.density = if s.density == 1 { -1 } else { s.density + 1 },
            "Date Style" => s.dates = (s.dates + 1) % 4,
            _ => {
                if let Some(n) = MODES.iter().position(|s| *s == cmd) {
                    o.mode = n
                } else if let Some(n) = FIELDS.iter().position(|s| *s == cmd) {
                    o.sort = (
                        n,
                        if o.sort.0 == n {
                            !o.sort.1
                        } else {
                            n == 0 || n == 4
                        },
                    )
                } else if let Some(n) = TOGGLES.iter().position(|s| *s == cmd) {
                    o.fields[n] = !o.fields[n]
                } else {
                    match cmd {
                        "Folders First" => o.first = !o.first,
                        "Show Hidden Files" => o.hidden = !o.hidden,
                        "Larger Icons" | "Smaller Icons" | "Zoom Icons" => {
                            o.size = (o.size + delta).clamp(40., 200.)
                        }
                        _ => return,
                    }
                }
                if global { s.base = o } else { s.set(path, o) }
            }
        }
        self.save(cx);
    }
    pub fn settings_panel(&self, cx: &mut Cx) -> Div {
        let local = self.panel == "View Options";
        let s = &self.settings;
        let p = self.pane();
        let o = if local { p.opts } else { s.base };
        let mut sheet = sheet(
            if local {
                format!("View Options  ·  {}", name(p.path()))
            } else {
                "Settings".into()
            },
            cx,
        );
        if !local {
            sheet = sheet.child(row().gap_2().children(
                ["General", "Views", "Files"].map(|page| choice(page, self.panel == page, cx)),
            ))
        }
        let mut form = col().gap_3();
        match self.panel {
            "General" => {
                form = form
                    .child(choice("Animate Changes", !s.still, cx))
                    .child(choice("Change Everywhere", s.everywhere, cx))
                    .child(format!(
                        "{} folders have their own settings",
                        s.folders.len()
                    ))
                    .child(button("Forget All", "Forget All", cx))
            }
            "Files" => {
                form = form
                    .child(button(
                        format!(
                            "Row Height   {}",
                            ["Compact", "Standard", "Comfortable"][(s.density + 1) as usize]
                        ),
                        "Row Height",
                        cx,
                    ))
                    .child(button(
                        format!("Date Style   {}", platform::date(1798287000000, s.dates)),
                        "Date Style",
                        cx,
                    ))
                    .child(choice("Show Extensions", !s.hide_extensions, cx))
                    .child(choice("Show Folder Sizes", s.sizes, cx))
                    .child("Measuring sizes reads everything inside each folder.")
            }
            _ => {
                form = form
                    .child(
                        row()
                            .gap_1()
                            .children(MODES.map(|m| choice(m, m == MODES[o.mode], cx))),
                    )
                    .child(
                        row()
                            .gap_1()
                            .flex_wrap()
                            .children(FIELDS.map(|m| choice(m, m == FIELDS[o.sort.0], cx))),
                    )
                    .child(
                        row()
                            .gap_2()
                            .child(choice("Folders First", o.first, cx))
                            .child(choice("Show Hidden Files", o.hidden, cx)),
                    )
                    .child(
                        row()
                            .gap_2()
                            .child("Icon size")
                            .child(button("−", "Smaller Icons", cx))
                            .child(format!("{:.0}", o.size))
                            .child(button("+", "Larger Icons", cx)),
                    )
                    .child(
                        row().gap_1().flex_wrap().children(
                            TOGGLES
                                .into_iter()
                                .zip(o.fields)
                                .map(|(c, on)| choice(c, on, cx)),
                        ),
                    );
                if local {
                    form = form
                        .child(
                            row()
                                .gap_2()
                                .child(choice(
                                    "Apply Inside",
                                    s.folders.get(p.path()).is_some_and(|x| x.inside),
                                    cx,
                                ))
                                .child(button("Use as Default", "Use as Default", cx)),
                        )
                        .child(
                            row().gap_2().children(
                                ["Inherit", "Use Global", "Forget Exceptions"]
                                    .map(|c| button(c, c, cx)),
                            ),
                        )
                }
            }
        }
        sheet.child(form)
    }
}
pub fn choice(c: &'static str, on: bool, cx: &mut Cx) -> Stateful<Div> {
    button(if on { format!("✓ {c}") } else { c.into() }, c, cx).when(on, |s| s.bg(rgb(0x1563b4)))
}
pub fn sheet(title: String, cx: &mut Cx) -> Div {
    col()
        .w(px(570.))
        .max_w(relative(0.95))
        .p_5()
        .gap_4()
        .bg(rgb(BAR))
        .border_1()
        .border_color(rgb(EDGE))
        .shadow_lg()
        .rounded_xl()
        .occlude()
        .child(
            row()
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(16.))
                        .child(title),
                )
                .child(button("×", "Dismiss", cx)),
        )
}
#[cfg(test)]
mod tests {
    use super::*;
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
impl Settings {
    pub fn moved(&mut self, from: &Path, to: &Path) {
        let keys = self
            .folders
            .keys()
            .filter(|p| p.starts_with(from))
            .cloned()
            .collect::<Vec<_>>();
        for key in keys {
            let new = to.join(key.strip_prefix(from).unwrap());
            if let Some(p) = self.folders.remove(&key) {
                self.folders.entry(new).or_insert(p);
            }
        }
    }
}
