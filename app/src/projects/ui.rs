use super::*;
use context::Choices;
use locale::trf;
use std::borrow::Cow;
use theme::look;
use view::*;

#[allow(clippy::ptr_arg)]
fn shared_code(code: &Cow<'static, str>) -> SharedString {
    match code {
        Cow::Borrowed(s) => SharedString::new_static(s),
        Cow::Owned(s) => SharedString::from(s.clone()),
    }
}

pub(super) fn tool(
    id: impl Into<SharedString>,
    icon: &str,
    label: String,
    action: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    tool_with_ink(id, icon, look().accent_text, label, action, cx)
}
fn tool_with_ink(
    id: impl Into<SharedString>,
    icon: &str,
    ink: Rgba,
    label: String,
    action: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    tool_around(id, symbol(icon, 12., ink), label, action, cx)
}
fn tool_around(
    id: impl Into<SharedString>,
    icon: Div,
    label: String,
    action: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    let hover = look().hover;
    row()
        .id(id.into())
        .role(Role::Button)
        .aria_label(label.clone())
        .justify_center()
        .size(px(23.))
        .flex_shrink_0()
        .rounded(theme::round(5.))
        .hover(move |s| s.bg(hover))
        .child(icon)
        .tooltip(tip(label))
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            action(app, w, cx)
        }))
}
pub(super) fn note(text: String) -> Div {
    div().text_size(px(12.)).text_color(look().soft).child(text)
}
pub(super) fn toggle(
    label: &'static str,
    on: bool,
    action: impl Fn(&mut Browser, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    let t = look();
    row()
        .id(label)
        .role(Role::CheckBox)
        .aria_label(tr(label))
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .gap(px(7.))
        .h(px(26.))
        .flex_shrink_0()
        .child(symbol(
            if on {
                "checkmark.square.fill"
            } else {
                "square"
            },
            14.,
            if on { t.accent } else { t.soft },
        ))
        .child(tr(label))
        .on_click(cx.listener(move |a, _, _, cx| {
            action(a, cx);
            cx.notify()
        }))
}
/// What Git says about a checkout, as something to look for. The first is also
/// how one looks for files that changed.
const STATES: [(&str, &str); 4] = [
    ("With Changes", "git:changed"),
    ("To Push", "git:push"),
    ("To Pull", "git:pull"),
    ("Clean", "git:clean"),
];
/// The menu and the list recognize the same filters, including typed ones.
fn project_state(word: &str) -> Option<&'static str> {
    let (key, value) = word.split_once(':')?;
    if !key.eq_ignore_ascii_case("git") {
        return None;
    }
    STATES.iter().find_map(|&(_, state)| word.eq_ignore_ascii_case(state).then_some(state))
        .or_else(|| value.eq_ignore_ascii_case(&tr("changed")).then_some("git:changed"))
}
fn matches_filter_words(p: &Preferences, r: &Repo, t: &Tree, sum: &Sum, words: &[&str]) -> bool {
    let mut text = Vec::new();
    for &word in words {
        match project_state(word) {
            Some("git:push") if sum.ahead == 0 => return false,
            Some("git:pull") if sum.behind == 0 => return false,
            Some("git:clean") if !sum.is_empty() => return false,
            Some("git:changed") if sum.files == 0 => return false,
            Some(_) => {}
            None => text.push(word),
        }
    }
    if text.is_empty() {
        return true;
    }
    let combined = format!(
        "{} {} {} {} {} {} {} {} {}",
        p.title(r),
        p.group(r),
        r.language,
        t.root.display(),
        t.branch,
        r.remote.as_deref().unwrap_or(""),
        t.summary(),
        if t.changes.is_empty() {
            tr("Clean")
        } else {
            tr("Changed")
        },
        r.root().display()
    )
    .to_lowercase();
    text.into_iter().all(|word| combined.contains(word))
}
pub(super) fn activity(last: Option<u64>) -> String {
    let Some(last) = last else {
        return String::new();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = now.saturating_sub(last) / 86400;
    match days {
        0 => tr("Today"),
        1 => tr("Yesterday"),
        _ => trf("%d days ago", &[&days]),
    }
}

/// The folder of a worktree is what it is called. Some tools name the folder
/// after the project, and the one around it is what tells them apart.
pub(super) fn worktree_name(repo: &Repo, root: &Path) -> String {
    let own = name(root);
    let main = repo.checkouts().next().is_some_and(|m| m.root == root);
    match root.parent().map(name) {
        Some(around) if !main && own == name(repo.root()) && !around.is_empty() => {
            around
        }
        _ => own,
    }
}
/// Large numbers in the room of small ones.
pub(super) fn brief(n: usize) -> String {
    match n {
        0..10_000 => n.to_string(),
        _ => format!("{}k", n / 1000),
    }
}
pub(super) fn counted(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        tr(one)
    } else {
        trf(many, &[&n])
    }
}
/// Between the parts of what changed.
const PARTS: f32 = 6.;
/// What Git has to say about a checkout, a line for each, in the order of the
/// signs in the list.
pub(super) fn told(tree: &Tree) -> Vec<String> {
    let mut all = vec![];
    if tree.ahead > 0 {
        all.push(counted(
            tree.ahead,
            "1 commit to push",
            "%d commits to push",
        ))
    }
    if tree.behind > 0 {
        all.push(counted(
            tree.behind,
            "1 commit to pull",
            "%d commits to pull",
        ))
    }
    if !tree.changes.is_empty() {
        all.push(counted(
            tree.changes.len(),
            "1 uncommitted change",
            "%d uncommitted changes",
        ));
        if tree.added + tree.removed > 0 {
            all.push(trf("+%@ −%@ lines", &[&tree.added, &tree.removed]))
        }
    }
    all
}
/// What a row of the list is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// A project in one place, which is all there is to say about it.
    Alone,
    /// A project in several, all of them together. It has no branch.
    Title,
    /// One of the places, the first one included.
    Place,
}
impl Part {
    pub fn kind(self) -> String {
        match self {
            Self::Alone | Self::Title => tr("Project"),
            Self::Place => tr("Worktree"),
        }
    }
}
pub struct ProjectRow {
    /// The folder that stands for the project.
    pub main: PathBuf,
    pub linked: bool,
    pub part: Part,
    pub icon: Option<PathBuf>,
    /// Besides the main one.
    pub worktrees: usize,
}
impl ProjectRow {
    /// Whether it is shown below its project, given the rows before it.
    pub fn nested(&self, before: &[Entry], index: &Index) -> bool {
        let is_main = |e: &&Entry| index.project_row(&e.path).is_none_or(|row| !row.linked);
        self.part == Part::Place
            && before
                .iter()
                .rev()
                .find(is_main)
                .is_some_and(|e| e.path == self.main)
    }
}
/// Whether this row is a place of the project in the one before it.
pub fn is_first_place(rows: &[Entry], j: usize) -> bool {
    j > 0 && rows[j].path == rows[j - 1].path
}
/// Of several checkouts together. Those that are in another one count once,
/// and as long as some are not known it is at least this much.
fn summarize(row: &mut Entry, places: &[&Tree]) {
    let inside = |t: &Tree| {
        let mut others = places.iter().filter(|o| o.root != t.root);
        others.any(|o| t.root.starts_with(&o.root))
    };
    let (mut size, mut estimated) = (None, false);
    for tree in places {
        let measured = tree.measurement.get();
        if let Some(m) = measured {
            row.modified = row.modified.max(m.modified);
        }
        if inside(tree) {
            continue;
        }
        match measured {
            Some(m) => {
                size = Some(size.unwrap_or(0) + m.bytes);
                estimated |= m.estimated;
            }
            None => estimated = true,
        }
    }
    row.size = size;
    row.size_estimated = estimated && size.is_some();
}
/// What is to be done in some checkouts together.
#[derive(Default)]
pub(super) struct Sum {
    pub files: usize,
    pub added: usize,
    pub removed: usize,
    pub ahead: usize,
    pub behind: usize,
}
/// One of the things that a row of Projects says about its changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mark {
    Push(usize),
    Pull(usize),
    Files(usize),
    Added(usize),
    Removed(usize),
}
impl Mark {
    fn parts(self) -> (&'static str, usize) {
        match self {
            Self::Push(n) => ("↑", n),
            Self::Pull(n) => ("↓", n),
            Self::Files(n) => (UNCOMMITTED, n),
            Self::Added(n) => ("+", n),
            Self::Removed(n) => ("−", n),
        }
    }
}
impl Sum {
    fn of<'a>(trees: impl Iterator<Item = &'a Tree>) -> Self {
        trees.fold(Self::default(), |sum, tree| Self {
            files: sum.files + tree.changes.len(),
            added: sum.added + tree.added,
            removed: sum.removed + tree.removed,
            ahead: sum.ahead + tree.ahead,
            behind: sum.behind + tree.behind,
        })
    }
    fn is_empty(&self) -> bool {
        self.files + self.ahead + self.behind == 0
    }
    fn for_row(repo: &Repo, tree: &Tree, together: bool) -> Self {
        if together {
            Self::of(repo.checkouts())
        } else {
            Self::of(std::iter::once(tree))
        }
    }
    pub fn marks(&self) -> impl Iterator<Item = Mark> {
        [
            Mark::Push(self.ahead),
            Mark::Pull(self.behind),
            Mark::Files(self.files),
            Mark::Added(self.added),
            Mark::Removed(self.removed),
        ]
        .into_iter()
        .filter(|mark| mark.parts().1 > 0)
    }
}

const FILE_GAP: f32 = 3.;
/// The widths needed to keep the first one, two, ... numbers next to all signs.
#[derive(Default)]
struct ChangeRow {
    signs: f32,
    thresholds: smallvec::SmallVec<[f32; 5]>,
}
impl ChangeRow {
    fn measure(sum: &Sum, mut wide: impl FnMut(&str) -> f32) -> Self {
        let mut row = Self::default();
        let mut numbers = 0.;
        for mark in sum.marks() {
            let (sign, n) = mark.parts();
            if !row.thresholds.is_empty() {
                row.signs += PARTS;
            }
            row.signs += wide(sign);
            if sign == UNCOMMITTED {
                numbers += FILE_GAP;
            }
            numbers += wide(&brief(n));
            row.thresholds.push(numbers);
        }
        row
    }
}

/// Measure once per listing, not on each frame of a column drag.
#[derive(Default)]
pub struct ChangeLayout {
    stamp: Option<(u64, u64, usize, f32)>,
    pub minimum: f32,
    rows: Vec<ChangeRow>,
}
impl ChangeLayout {
    pub fn numbers(&self, j: usize, room: f32) -> usize {
        self.rows.get(j).map_or(0, |row| {
            row.thresholds.partition_point(|&n| row.signs + n <= room)
        })
    }
}
impl Pane {
    pub fn measure_changes(&mut self, index: &Index, zoom: f32, w: &Window) {
        let t = look();
        let size = theme::detail_size(zoom);
        let stamp = (self.revision, index.version, t.id, size);
        if self.changes.stamp == Some(stamp) {
            return;
        }
        let face = Font { features: files::even_digits(), ..font(t.theme.details) };
        let mut widths = HashMap::new();
        let mut wide = |text: &str| {
            if let Some(&width) = widths.get(text) {
                return width;
            }
            let width = if text == UNCOMMITTED {
                platform::symbol(text, size - 1., t.soft).map_or(size, |p| p.width).ceil()
            } else {
                bar::measure_text(text, size, face.clone(), t.ink, w)
            };
            widths.insert(text.to_owned(), width);
            width
        };
        let mut minimum = wide("–");
        self.changes.rows.clear();
        for (j, entry) in self.rows.iter().enumerate() {
            let row = index.at(&entry.path).map_or_else(ChangeRow::default, |(repo, tree)| {
                // An expanded title and its first checkout share a path.
                let together = !is_first_place(&self.rows, j)
                    && repo.checkouts().next().is_some_and(|main| main.root == tree.root);
                ChangeRow::measure(&Sum::for_row(repo, tree, together), &mut wide)
            });
            minimum = minimum.max(row.signs);
            self.changes.rows.push(row);
        }
        self.changes.minimum = minimum;
        self.changes.stamp = Some(stamp);
    }
}
#[::core::prelude::v1::test]
fn changes_keep_every_sign_and_drop_numbers_from_the_right() {
    let sum = Sum { ahead: 1, behind: 2, files: 6, added: 49, removed: 2 };
    let wide = |s: &str| if s == UNCOMMITTED { 12. } else { 8. * s.chars().count() as f32 };
    let row = ChangeRow::measure(&sum, wide);
    let bare = 4. * 8. + 12. + 4. * PARTS;
    assert_eq!(row.signs, bare);
    let layout = ChangeLayout { rows: vec![row], ..Default::default() };
    assert_eq!(layout.numbers(0, bare), 0);
    // Two arrows, the file count with its gap, two digits for +49, one for −2.
    for (i, extra) in [8., 16., 27., 43., 51.].into_iter().enumerate() {
        assert_eq!(layout.numbers(0, bare + extra - 1.), i);
        assert_eq!(layout.numbers(0, bare + extra), i + 1);
    }
    let file = Sum { files: 1, ..Default::default() };
    assert_eq!(ChangeRow::measure(&file, wide).signs, 12.);
    let arrow = Sum { ahead: 1, ..Default::default() };
    assert_eq!(ChangeRow::measure(&arrow, wide).signs, 8.);
}

/// A line for each checkout with what there is to do in it.
fn state_of_all(repo: &Repo) -> Vec<String> {
    let line = |tree: &Tree| {
        let all = told(tree);
        let state = if all.is_empty() {
            tr("Clean")
        } else {
            all.join(", ")
        };
        format!("{}  •  {state}", worktree_name(repo, &tree.root))
    };
    repo.checkouts().map(line).collect()
}
/// The signs of Git, the same ones everywhere.
pub const PROJECTS: &str = "folder-code";
pub const WORKTREES: &str = "folder-git-2";
pub const BRANCH: &str = "git-branch";
/// Files with changes that are not committed.
pub const UNCOMMITTED: &str = "file-pen";

/// A number over the list, for all projects together.
pub(super) struct Count {
    /// A sign of Git, or an arrow for what is to push or to pull.
    pub sign: &'static str,
    pub n: usize,
    pub words: String,
}
/// Between a sign and its number, and between the counts.
const SIGN: f32 = 4.;
const APART: f32 = 14.;
/// How many counts, from the first on, keep their words so that all of them have
/// room next to each other. Each is as wide as it says with words and without.
pub(super) fn worded(widths: &[(f32, f32)], room: f32) -> usize {
    let wide = |n: usize| {
        let all = widths.iter().enumerate();
        all.map(|(k, (words, number))| APART + if k < n { words } else { number }).sum::<f32>() - APART
    };
    (1..=widths.len()).rev().find(|&n| wide(n) <= room).unwrap_or(0)
}

impl Index {
    /// Those that are nothing are left out.
    pub(super) fn counts(&self) -> Vec<Count> {
        let (mut worktrees, mut branches) = (0, 0);
        for repo in self.listed() {
            branches += repo.active_branches();
            worktrees += repo.checkouts().count().saturating_sub(1);
        }
        let sum = Sum::of(self.listed().flat_map(|repo| repo.checkouts()));
        let of = |sign, n, words| Count { sign, n, words };
        let n = self.listed_count;
        let mut all = vec![
            of(WORKTREES, worktrees, counted(worktrees, "1 worktree", "%d worktrees")),
            of(BRANCH, branches, counted(branches, "1 branch", "%d branches")),
            of(UNCOMMITTED, sum.files, trf("%d uncommitted", &[&sum.files])),
            of("↑", sum.ahead, trf("%d to push", &[&sum.ahead])),
            of("↓", sum.behind, trf("%d to pull", &[&sum.behind])),
        ];
        all.retain(|count| count.n > 0);
        // No projects are worth saying too.
        all.insert(0, of(PROJECTS, n, counted(n, "1 project", "%d projects")));
        all
    }
    // Read real directory entries off the UI thread so all file commands
    // operate on the checkout path, even when a project has a display alias.
    /// A row for each project, and below those that are open their worktrees.
    /// What is looked for can also be a worktree, which then stands alone.
    pub fn entries(
        &self,
        query: &str,
        open: &HashSet<PathBuf>,
        order: Option<(usize, bool)>,
        stop: &archive::Stop,
    ) -> Vec<Entry> {
        let query = query.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        let mut rows = Vec::new();
        let mut inside: HashMap<PathBuf, Vec<Entry>> = HashMap::new();
        for repo in self.listed() {
            let mut trees = repo.checkouts();
            let Some(main) = trees.next() else { continue };
            if stop.is_asked() {
                return rows;
            }
            let fits = |tree: &Tree, sum: Sum| {
                matches_filter_words(&self.prefs, repo, tree, &sum, &words)
            };
            let read = |tree: &Tree| {
                let mut row = Entry::read(tree.root.clone())?;
                summarize(&mut row, &[tree]);
                Some(row)
            };
            // The row of a project tells about all of its places.
            if fits(main, Sum::of(repo.checkouts())) {
                let Some(mut row) = read(main) else { continue };
                let places: Vec<_> = repo.checkouts().collect();
                if places.len() > 1 {
                    if open.contains(&main.root) {
                        let all = places.iter().filter_map(|t| read(t)).collect();
                        inside.insert(main.root.clone(), all);
                    }
                    summarize(&mut row, &places)
                }
                rows.push(row)
            } else {
                rows.extend(trees.filter(|t| fits(t, Sum::of([*t].into_iter()))).filter_map(read))
            }
        }
        if let Some(order) = order {
            order::sort(self, &mut rows, order);
        }
        let mut all = Vec::with_capacity(rows.len());
        for row in rows {
            let trees = inside.remove(&row.path);
            all.push(row);
            all.extend(trees.into_iter().flatten())
        }
        all
    }
    /// What the row of a checkout is about.
    pub fn project_row(&self, path: &Path) -> Option<ProjectRow> {
        let (repo, tree) = self.at(path)?;
        let main = repo.checkouts().next()?;
        let linked = tree.root != main.root;
        Some(ProjectRow {
            main: main.root.clone(),
            linked,
            part: match repo.checkouts().count() {
                _ if linked => Part::Place,
                1 => Part::Alone,
                _ => Part::Title,
            },
            icon: repo.icon.clone().filter(|_| !linked),
            worktrees: if linked {
                0
            } else {
                repo.checkouts().count() - 1
            },
        })
    }
    /// The same for one of the rows. Below the title of a project that is open
    /// is its first place, which is the same folder.
    pub fn row_of(&self, rows: &[Entry], j: usize) -> Option<ProjectRow> {
        let mut row = self.project_row(&rows.get(j)?.path)?;
        if is_first_place(rows, j) {
            row.part = Part::Place;
            row.icon = None;
            row.worktrees = 0
        }
        Some(row)
    }
    /// The places of these projects that were not measured yet.
    pub fn unmeasured(&self, rows: &[Entry]) -> Vec<PathBuf> {
        let mut all: Vec<_> = rows
            .iter()
            .filter_map(|e| Some((e, self.at(&e.path)?)))
            .flat_map(|(e, (repo, tree))| {
                let main = repo.checkouts().next().is_some_and(|m| m.root == tree.root);
                let own = move |t: &&Tree| main || t.root == e.path;
                repo.checkouts()
                    .filter(own)
                    .filter(|t| t.measurement.get().is_none())
                    .map(|t| t.root.clone())
            })
            .collect();
        all.sort();
        all.dedup();
        all
    }
    /// Collect sizes and dates off the UI thread, even for collapsed projects.
    pub fn measure(&self, dirs: &[PathBuf], local_only: bool, job: &found_core::job::State) {
        for path in dirs {
            if job.is_cancelled() {
                break;
            }
            if let Some((_, tree)) = self.at(path)
                && tree.measurement.get().is_none()
                && let Some(m) = found_core::size::measure_checkout(path, job, local_only)
            {
                let _ = tree.measurement.set(m);
                job.notify_throttled(Duration::from_millis(150));
            }
        }
    }
    /// The same rows with the sizes and dates that are known by now.
    pub fn measured(&self, rows: &[Entry]) -> Vec<Entry> {
        let mut rows = rows.to_vec();
        for j in 0..rows.len() {
            let title = !is_first_place(&rows, j);
            let Some((repo, tree)) = self.at(&rows[j].path) else {
                continue;
            };
            let main = repo.checkouts().next().is_some_and(|m| m.root == tree.root);
            let places: Vec<_> = match title && main {
                true => repo.checkouts().collect(),
                false => vec![tree],
            };
            summarize(&mut rows[j], &places)
        }
        rows
    }
    /// The project alone, a worktree under its project, or one by itself.
    pub fn project_title(&self, path: &Path, nested: bool) -> Option<String> {
        let (repo, tree) = self.at(path)?;
        let mut title = self.prefs.title(repo);
        let main = repo.checkouts().next().is_some_and(|m| m.root == tree.root);
        if nested {
            title = worktree_name(repo, &tree.root)
        } else if !main {
            title = format!("{title}  /  {}", worktree_name(repo, &tree.root))
        }
        Some(title)
    }
    pub fn project_group(&self, path: &Path) -> Option<String> {
        let (repo, _) = self.at(path)?;
        let group = self.prefs.group(repo);
        (!group.is_empty()).then(|| group.to_owned())
    }
}
/// From here on the buttons over the list have their words.
const WIDE: f32 = 520.;
impl Browser {
    /// How many of the counts over the list have room for their words.
    pub fn counts_in_words(&self, i: usize, w: &Window) -> usize {
        let t = look();
        let wide = |text: &str, size| bar::text_width(text, size, FontWeight::NORMAL, &t, w);
        let room = self.panes[i].room();
        // The buttons, and the space around everything.
        let buttons = if room >= WIDE {
            ["Add Project…", "Clone Repository…"]
                .map(|label| 8. + 24. + wide(&tr(label), 13.))
                .iter()
                .sum()
        } else {
            8. + 23.
        };
        let room = room - 20. - 2. * (8. + 23.) - buttons;
        let counts = self.projects.index.counts();
        let widths = counts.iter().map(|count| {
            let number = wide(&count.n.to_string(), 11.);
            let sign = match count.sign {
                "↑" | "↓" => wide(count.sign, 11.),
                icon => platform::symbol(icon, 11., t.soft).map_or(0., |p| p.width),
            };
            let sign = sign + SIGN;
            (sign + wide(&count.words, 11.), sign + number)
        });
        worded(&widths.collect::<Vec<_>>(), room)
    }
    pub fn projects_bar(
        &self,
        bar: Stateful<Div>,
        i: usize,
        w: &Window,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let index = &self.projects.index;
        let p = &self.panes[i];
        let status = if index.scanning {
            Some(tr("Scanning…"))
        } else if let Some(issue) = &index.issue {
            Some(issue.clone())
        } else if !p.query.is_empty() {
            Some(locale::count(p.rows.len()))
        } else {
            None
        };
        let line = row()
            .flex_1()
            .min_w_0()
            .h(px(20.))
            .overflow_hidden()
            .text_color(t.soft);
        let line = if let Some(status) = status {
            line.child(div().truncate().child(status))
        } else {
            let worded = self.counts_in_words(i, w);
            let active_states: Vec<_> = p
                .query
                .split_whitespace()
                .filter_map(project_state)
                .collect();
            let hover = t.hover;
            let counts = index.counts().into_iter().enumerate().map(|(n, count)| {
                let state = match count.sign {
                    UNCOMMITTED => Some("git:changed"),
                    "↑" => Some("git:push"),
                    "↓" => Some("git:pull"),
                    _ => None,
                };
                let lit = state.is_some_and(|s| active_states.contains(&s));
                let ink = if lit { t.accent_text } else { t.soft };
                let sign = match count.sign {
                    "↑" | "↓" => div().child(count.sign),
                    icon => symbol(icon, 11., ink),
                };
                let words = SharedString::from(count.words);
                let clickable = state.is_some()
                    || matches!(count.sign, PROJECTS | WORKTREES);
                let kind = count.sign;
                let tip_text = match kind {
                    PROJECTS if !active_states.is_empty() => {
                        format!("{words}\n{}", tr("Show all projects"))
                    }
                    WORKTREES => format!("{words}\n{}", tr("Expand or collapse worktrees")),
                    UNCOMMITTED | "↑" | "↓" => format!("{words}\n{}", tr("Filter Projects")),
                    _ => words.to_string(),
                };
                row()
                    .id(count.sign)
                    .role(if clickable { Role::Button } else { Role::Label })
                    .aria_label(words.clone())
                    .h(px(20.))
                    .gap(px(SIGN))
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .text_color(ink)
                    .when(clickable, |d| {
                        d.px(px(4.))
                            .mx(px(-4.))
                            .rounded(theme::round(5.))
                            .cursor_pointer()
                            .when(lit, |d| d.bg(t.pressed))
                            .when(!lit, |d| d.hover(move |s| s.bg(hover)))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.activate(i, cx);
                                if let Some(target) = state {
                                    let now = app.pane().query
                                        .split_whitespace()
                                        .filter_map(project_state)
                                        .any(|s| s == target);
                                    let words: Vec<_> = app
                                        .pane()
                                        .query
                                        .split_whitespace()
                                        .filter(|word| project_state(word).is_none())
                                        .chain((!now).then_some(target))
                                        .collect();
                                    app.retype(words.join(" "), w, cx);
                                } else if kind == PROJECTS {
                                    let words: Vec<_> = app
                                        .pane()
                                        .query
                                        .split_whitespace()
                                        .filter(|word| project_state(word).is_none())
                                        .collect();
                                    app.retype(words.join(" "), w, cx);
                                } else if kind == WORKTREES {
                                    let roots: Vec<PathBuf> = app
                                        .projects
                                        .index
                                        .listed()
                                        .filter(|r| r.checkouts().count() > 1)
                                        .map(|r| r.root().to_owned())
                                        .collect();
                                    let all_open = !roots.is_empty()
                                        && roots
                                            .iter()
                                            .all(|r| app.panes[i].expanded.contains(r));
                                    if all_open {
                                        for r in roots {
                                            app.panes[i].expanded.remove(&r);
                                        }
                                    } else {
                                        for r in roots {
                                            app.panes[i].expanded.insert(r);
                                        }
                                    }
                                    app.refresh_search(i, cx);
                                    cx.notify();
                                }
                            }))
                    })
                    .child(sign)
                    .map(|d| match n < worded {
                        true => d.child(words).when(clickable, |d| d.tooltip(tip(tip_text))),
                        false => d.child(count.n.to_string()).tooltip(tip(tip_text)),
                    })
            });
            // What does not fit whole is left out.
            line.flex_wrap()
                .gap_x(px(if worded > 0 { APART } else { 10. }))
                .children(counts)
        };
        bar.child(line)
        .child(self.refresh_button(i, cx))
        .child(self.states_button(i, cx))
        .when(p.room() >= WIDE, |d| {
            d.child(button(tr("Add Project…"), "Add Project", cx).h(px(21.)))
                .child(button(tr("Clone Repository…"), "Clone Repository", cx).h(px(21.)))
        })
        .when(p.room() < WIDE, |d| {
            d.child(tool_with_ink(
                format!("project-add-{i}"),
                "plus",
                t.ink,
                tr("Add Project"),
                move |a, w, cx| {
                    a.activate(i, cx);
                    a.add_project_menu(w, cx)
                },
                cx,
            ))
        })
    }
    /// Look again for projects and for what changed in them.
    fn refresh_button(&self, i: usize, cx: &mut Cx) -> Stateful<Div> {
        let arrow = theme::Turning {
            id: ("project-turns", i).into(),
            busy: self.projects.index.scanning,
            color: look().ink,
        };
        tool_around(
            format!("project-refresh-{i}"),
            row().child(arrow),
            tr("Refresh Projects"),
            |_, _, cx| refresh(cx),
            cx,
        )
    }
    /// Only the projects with something to do. It writes a word into the search,
    /// where one sees it and can take it out again.
    fn states_button(&self, i: usize, cx: &mut Cx) -> Stateful<Div> {
        let active: Vec<_> = self.panes[i].query.split_whitespace().filter_map(project_state).collect();
        let filled = !active.is_empty();
        let t = look();
        tool_with_ink(
            format!("project-states-{i}"),
            "line.3.horizontal.decrease.circle",
            if filled { t.accent_text } else { t.ink },
            tr("Filter Projects"),
            move |app, w, cx| {
                app.activate(i, cx);
                let mut m = Choices::default();
                let apply = |state: Option<&'static str>| {
                    move |app: &mut Browser, w: &mut Window, cx: &mut Cx| {
                        let words = app.pane().query.split_whitespace()
                            .filter(|word| project_state(word).is_none())
                            .chain(state)
                            .collect::<Vec<_>>();
                        app.retype(words.join(" "), w, cx)
                    }
                };
                m.line(tr("All"), true, Some(!filled), None, apply(None)).rule();
                for (title, state) in STATES {
                    let now = active.contains(&state);
                    m.line(tr(title), true, Some(now), None, apply((!now).then_some(state)));
                }
                m.open(w, cx)
            },
            cx,
        )
        .when(filled, |d| d.bg(t.pressed))
    }
    /// The picture of a project, or the sign of a worktree. Folders without
    /// an icon of their own look as they always do.
    pub fn project_picture(
        &mut self,
        row: &ProjectRow,
        e: &Entry,
        side: f32,
        ink: Rgba,
        cx: &mut Cx,
    ) -> Div {
        if row.part == Part::Place {
            let sign = if row.linked { WORKTREES } else { "folder" };
            return symbol(sign, side * 0.66, ink).size(px(side));
        }
        let icon = row
            .icon
            .as_ref()
            .and_then(|icon| self.image_at(icon, side, cx));
        icon.unwrap_or_else(|| self.picture(e, side, cx))
    }
    /// How many worktrees a project has, which also shows them.
    pub fn worktree_count(
        &self,
        i: usize,
        j: usize,
        row_of: &ProjectRow,
        open: bool,
        ink: Rgba,
        cx: &mut Cx,
    ) -> Option<Stateful<Div>> {
        let t = look();
        let (repo, _) = self.projects.index.at(&row_of.main)?;
        let n = row_of.worktrees;
        if n == 0 {
            return None;
        }
        // Closed, it still says that something in them is not finished.
        let news = !Sum::of(repo.checkouts().skip(1)).is_empty();
        let mut lines = vec![counted(n, "1 worktree", "%d worktrees")];
        lines.extend(state_of_all(repo));
        let ink = if news && !open && ink == t.soft {
            t.accent_text
        } else {
            ink
        };
        let hover = t.hover;
        Some(
            row()
                .id("worktrees")
                .role(Role::Button)
                .aria_label(lines[0].clone())
                .aria_expanded(open)
                .flex_shrink_0()
                .h(px(18.))
                .px(px(5.))
                .gap(px(3.))
                .rounded(theme::round(5.))
                .text_color(ink)
                .font_features(files::even_digits())
                .hover(move |s| s.bg(hover))
                .child(symbol(WORKTREES, 11., ink))
                .child(n.to_string())
                .tooltip(tip(lines.join("\n")))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.expand(i, j, cx)
                    }),
                ),
        )
    }
    /// Only expandable project titles summarize branches. Every checkout shows its name.
    /// Clicking the branch chip opens the quick branch & worktree menu.
    pub fn branch_cell(
        &self,
        i: usize,
        j: usize,
        path: &Path,
        part: Part,
        ink: Rgba,
        cx: &mut Cx,
    ) -> AnyElement {
        let Some((repo, tree)) = self.projects.index.at(path) else {
            return div().into_any_element();
        };
        let t = look();
        let hover = t.hover;
        let target = path.to_owned();
        if part != Part::Title {
            let label = tree.branch.clone();
            return row()
                .w_full()
                .child(
                    row()
                        .id(("row-branch", j))
                        .role(Role::Button)
                        .aria_label(format!("{label} · {}", tr("Switch Branch")))
                        .flex_initial()
                        .min_w_0()
                        .max_w_full()
                        .h(px(18.))
                        .px(px(4.))
                        .mx(px(-4.))
                        .rounded(theme::round(4.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(div().min_w_0().truncate().child(label.clone()))
                        .tooltip(tip(format!("{label}\n{}", tr("Switch Branch"))))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.activate(i, cx);
                                app.panes[i].select(j, Modifiers::default());
                                app.follow(cx);
                                app.branch_quick_menu(i, &target, w, cx);
                            }),
                        ),
                )
                .into_any_element();
        }
        let n = repo.active_branches();
        let tip_text = format!(
            "{}\n{}",
            counted(n, "1 branch", "%d branches"),
            tr("Switch Branch")
        );
        row()
            .w_full()
            .child(
                row()
                    .id(("row-branches", j))
                    .role(Role::Button)
                    .aria_label(tip_text.clone())
                    .flex_initial()
                    .h(px(18.))
                    .px(px(4.))
                    .mx(px(-4.))
                    .gap(px(3.))
                    .rounded(theme::round(4.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(symbol(BRANCH, 10., ink))
                    .child(n.to_string())
                    .tooltip(tip(tip_text))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.activate(i, cx);
                            app.panes[i].select(j, Modifiers::default());
                            app.follow(cx);
                            app.branch_quick_menu(i, &target, w, cx);
                        }),
                    ),
            )
            .into_any_element()
    }
    /// Files that are not committed, the lines in them, and commits that are
    /// only here or only there. Clicking opens Changes (or Map) in the inspector.
    #[allow(clippy::too_many_arguments)]
    pub fn changes_cell(
        &self,
        i: usize,
        j: usize,
        path: &Path,
        part: Part,
        chosen: Option<Rgba>,
        numbers: usize,
        cx: &mut Cx,
    ) -> AnyElement {
        let t = look();
        let Some((repo, tree)) = self.projects.index.at(path) else {
            return div().into_any_element();
        };
        let sum = Sum::for_row(repo, tree, part == Part::Title);
        let lines = match part {
            Part::Title => state_of_all(repo),
            _ => told(tree),
        };
        if sum.is_empty() {
            // As the size of nothing, so that what did change stands out.
            return div()
                .id("changes")
                .role(Role::Label)
                .aria_label(tr("Clean"))
                .child("–")
                .tooltip(tip(tr("Clean")))
                .into_any_element();
        }
        let size = theme::detail_size(self.settings.zoom);
        let line = (size * 1.6).ceil();
        let mark_part = |text: String, color: Rgba| {
            div()
                .flex_shrink_0()
                .text_color(chosen.unwrap_or(color))
                .child(text)
        };
        let marks = sum.marks().enumerate().map(|(k, mark)| {
            let (sign, n) = mark.parts();
            let (icon, ink) = match mark {
                Mark::Push(_) | Mark::Pull(_) => (mark_part(sign.into(), t.git_arrow), t.ink),
                Mark::Files(_) => (symbol(sign, size - 1., chosen.unwrap_or(t.soft)), t.ink),
                Mark::Added(_) => (mark_part(sign.into(), t.added), t.added),
                Mark::Removed(_) => (mark_part(sign.into(), t.danger), t.danger),
            };
            row()
                .flex_shrink_0()
                .when(sign == UNCOMMITTED, |d| d.gap(px(FILE_GAP)))
                .child(icon)
                .when(k < numbers, |d| d.child(mark_part(brief(n), ink)))
        });
        let hover = t.hover;
        let has_files = sum.files > 0;
        // If this is a project title whose own main tree is clean, jump directly
        // to the first linked worktree that actually has changes.
        let target = if part == Part::Title && tree.changes.is_empty() && has_files {
            repo.checkouts()
                .find(|other| !other.changes.is_empty())
                .map_or_else(|| path.to_owned(), |other| other.root.clone())
        } else {
            path.to_owned()
        };
        let main_to_expand = (part == Part::Title && target != path).then(|| path.to_owned());
        let tab = if has_files {
            ProjectTab::Changes
        } else {
            ProjectTab::Map
        };
        let mut tip_lines = lines.clone();
        tip_lines.push(tr(if has_files {
            "View Changes"
        } else {
            "Show on Map"
        }));
        row()
            .w_full()
            .h(px(line))
            .child(
                row()
                    .id(("row-changes", j))
                    .flex_initial()
                    .h(px(line))
                    .px(px(4.))
                    .mx(px(-4.))
                    .gap(px(PARTS))
                    .rounded(theme::round(4.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .role(Role::Button)
                    .aria_label(lines.join(", "))
                    .children(marks)
                    .tooltip(tip(tip_lines.join("\n")))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            if let Some(expand_root) = main_to_expand.clone()
                                && app.panes[i].expanded.insert(expand_root)
                            {
                                app.refresh_search(i, cx);
                            }
                            app.open_inspector_tab(i, target.clone(), tab, w, cx);
                        }),
                    ),
            )
            .into_any_element()
    }
    pub fn add_project_choices(&self, m: &mut Choices) {
        m.commands(
            self,
            &[
                "Find Projects…",
                "Add Project…",
                "Clone Repository…",
                "Initialize Repository…",
            ],
        );
    }
    pub fn add_project_menu(&mut self, w: &Window, cx: &mut Cx) {
        let mut m = Choices::default();
        self.add_project_choices(&mut m);
        m.open(w, cx)
    }
    pub fn no_projects(&self, i: usize, cx: &mut Cx) -> Div {
        let t = look();
        let index = &self.projects.index;
        let filter = self.panes[i].query.to_lowercase();
        let message = if index.scanning {
            "Scanning…"
        } else if filter.is_empty() {
            "Find the projects in your home folder, add one, or clone it."
        } else {
            "No matching projects"
        };
        col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .px(px(20.))
            .text_center()
            .child(symbol("folder", 32., t.faint))
            .child(tr(message))
            .when(
                self.panes[i].room() < 520. && !index.scanning && filter.is_empty(),
                |d| d.child(button(tr("Add Project…"), "Add Project", cx)),
            )
            .when(!index.scanning && filter.is_empty(), |d| {
                d.child(button(tr("Find Projects…"), "Find Projects", cx))
            })
            .when(
                index.clean.missing(index).any(|r| r.matches(&filter)),
                |d| d.child(button(tr("Repository Cleanup…"), "Repository Cleanup", cx)),
            )
    }
    pub fn git_settings(&self, cx: &mut Cx) -> settings::Form {
        let t = look();
        let p = &self.projects.index.prefs;
        let mut form = settings::Form::default()
            .section(tr("Projects"))
            .toggle(
                "show-projects",
                tr("Show Projects in sidebar"),
                self.settings.layout.shows_projects(),
                cx,
                |a, _, cx| a.set(cx, |s| s.layout.toggle_projects()),
            )
            .toggle(
                "discover-projects",
                tr("Discover repositories while browsing"),
                p.discover,
                cx,
                |a, _, cx| a.configure(cx, |p| p.discover ^= true),
            )
            .toggle(
                "git-status",
                tr("Show Git status next to filenames"),
                p.decorations,
                cx,
                |a, _, cx| a.configure(cx, |p| p.decorations ^= true),
            )
            .toggle(
                "dim-ignored",
                tr("Dim ignored files"),
                p.dim_ignored,
                cx,
                |a, _, cx| a.configure(cx, |p| p.dim_ignored ^= true),
            )
            .section(tr("Scan folders"));
        for (n, dir) in p.roots.iter().enumerate() {
            let root = dir.clone();
            form = form.item(
                row()
                    .px(px(12.))
                    .h(px(32.))
                    .gap(px(8.))
                    .child(symbol("folder", 13., t.accent_text))
                    .child(div().flex_1().min_w_0().truncate().child(paths::short(dir)))
                    .child(tool(
                        format!("remove-scan-{n}"),
                        "minus.circle",
                        tr("Remove Scan Folder"),
                        move |a, _, cx| a.configure(cx, |p| p.roots.retain(|d| d != &root)),
                        cx,
                    )),
            );
        }
        form = form.item(row().px(px(12.)).py(px(7.)).gap(px(8.)).flex_wrap()
            .child(button(tr("Add Scan Folder…"), "Add Scan Folder", cx))
            .when(!p.excluded.is_empty(), |d| d.child(button(tr("Show Hidden Projects"), "Show Hidden Projects", cx))))
            .note(tr("Found also remembers repositories you visit. Removing a scan folder keeps known projects."));
        form = form.gap();
        for (cmd, a, b) in [
            (
                "Developer Folders",
                paths::short(&p.projects),
                paths::short(&p.worktrees),
            ),
            ("Developer Apps", p.editor.clone(), p.terminal.clone()),
        ] {
            form = form.item(
                row()
                    .px(px(12.))
                    .py(px(7.))
                    .gap(px(12.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(tr(cmd))
                            .child(note(format!("{a}   ·   {b}")).truncate()),
                    )
                    .child(button(tr("Edit…"), cmd, cx)),
            );
        }
        form
    }

    pub fn project_sidebar(&self, h: f32, open: f32, w: &mut Window, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let index = &self.projects.index;
        let current = (!self.pane().find.projects)
            .then(|| index.at(self.pane().path()))
            .flatten();
        let mut rows = Vec::new();
        for (n, r) in index.listed().enumerate() {
            let expanded = self.projects.expanded.contains(&r.id);
            let trees = SharedString::from(format!("trees-{}", r.id.display()));
            let unfolded = theme::unfolding(trees.clone(), expanded, w);
            let tree = r
                .trees
                .iter()
                .find(|t| t.available())
                .unwrap_or(&r.trees[0]);
            let active = !expanded && current.is_some_and(|(repo, _)| repo.id == r.id);
            let side = customize::Side::Project(r.id.clone());
            let active = self.is_lit(&side, active);
            let title = index.prefs.title(r);
            let id = r.id.clone();
            let icon = if index.is_pinned(&id) {
                "pin"
            } else {
                "folder"
            };
            let ink = if active { t.side_chosen } else { t.side_soft };
            let arrow = row()
                .id("disclose")
                .role(Role::Button)
                .aria_label(tr("Worktrees"))
                .aria_expanded(expanded)
                .relative()
                .w(px(20.))
                .h_full()
                .justify_center()
                .child(
                    div()
                        .child(theme::disclosure(unfolded, ink))
                        .when(unfolded == 0. && r.trees.len() == 1, |d| {
                            d.invisible().group_hover("place", |s| s.visible())
                        }),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    if !app.projects.expanded.remove(&id) {
                        app.projects.expanded.insert(id.clone());
                    }
                    cx.notify()
                }));
            let line = self
                .project_cell(("project", n), icon, title.clone(), h, active)
                .aria_expanded(expanded)
                .child(arrow);
            let line = self.project_link(line, tree, side, cx);
            let line = self.project_drop(line, Some(r.id.clone()), title, cx);
            rows.push((h, line.into_any_element()));
            if unfolded > 0. {
                let mut lines = Vec::with_capacity(r.trees.len());
                for tree in &r.trees {
                    let side = customize::Side::Tree(tree.root.clone());
                    let chosen = current.is_some_and(|(_, t)| t.root == tree.root);
                    let chosen = self.is_lit(&side, chosen);
                    let line = self
                        .project_cell(
                            SharedString::from(format!("tree-{}", tree.root.display())),
                            BRANCH,
                            tree.branch.clone(),
                            h,
                            chosen,
                        )
                        .pl(px(28.))
                        .when(!tree.summary.is_empty(), |d| {
                            d.child(
                                div()
                                    .relative()
                                    .max_w(relative(0.4))
                                    .truncate()
                                    .text_size(px(
                                        self.settings.layout.side_size(&t.theme.side) - 2.
                                    ))
                                    .text_color(if chosen { t.side_chosen } else { t.side_soft })
                                    .child(tree.summary.clone()),
                            )
                        });
                    lines.push((h, self.project_link(line, tree, side, cx).into_any_element()));
                }
                let height = h * lines.len() as f32 * unfolded;
                let lines = theme::drawer(trees, unfolded, lines);
                rows.push((height, lines.into_any_element()))
            }
        }
        for (n, record) in index.clean.missing(index).enumerate() {
            rows.push((
                h,
                self.cleaned_side_row(n, h, record, cx).into_any_element(),
            ))
        }
        if rows.is_empty() {
            let title = tr(if index.scanning {
                "Scanning…"
            } else {
                "Find Projects…"
            });
            let line = self
                .project_cell("find-projects", "folder.badge.plus", title, h, false)
                .on_click(cx.listener(|a, _, w, cx| a.run("Find Projects", w, cx)));
            rows.push((h, line.into_any_element()));
        }
        let end = div().id("projects-end").h(px(7.)).flex_shrink_0();
        let end = self.project_drop(end, None, String::new(), cx);
        rows.push((7., end.into_any_element()));
        theme::drawer("projects-list", open, rows)
    }

    /// The rows of the projects in the sidebar, for choosing several.
    pub(crate) fn project_rows(&self) -> Vec<customize::Side> {
        let mut rows = vec![];
        for r in self.projects.index.listed() {
            rows.push(customize::Side::Project(r.id.clone()));
            if self.projects.expanded.contains(&r.id) {
                rows.extend(r.trees.iter().map(|t| customize::Side::Tree(t.root.clone())))
            }
        }
        rows
    }
    /// The one of those rows that the folder on show belongs to.
    pub(crate) fn current_project(&self) -> Option<customize::Side> {
        let pane = self.pane();
        if pane.find.projects {
            return None;
        }
        let (r, t) = self.projects.index.at(pane.path())?;
        Some(if self.projects.expanded.contains(&r.id) {
            customize::Side::Tree(t.root.clone())
        } else {
            customize::Side::Project(r.id.clone())
        })
    }
    /// The checkout a click on a project leads to.
    pub(crate) fn project_root(&self, id: &Path) -> Option<PathBuf> {
        let r = self.projects.index.listed().find(|r| r.id == id)?;
        r.trees.iter().find(|t| t.available()).map(|t| t.root.clone())
    }
    pub(crate) fn project_editor(&self, roots: Vec<PathBuf>) {
        platform::open_with(self.projects.index.prefs.editor.clone().into(), roots)
    }
    /// What can be done to several projects at once.
    pub(crate) fn marked_projects(&self, m: &mut Choices, ids: Vec<PathBuf>) {
        let pinned = ids.iter().all(|id| self.projects.index.is_pinned(id));
        let pins = ids.clone();
        let title = tr(if pinned { "Unpin Projects" } else { "Pin Projects" });
        m.add(title, move |a, _, cx| {
            // The last one pinned is the first of them.
            a.configure(cx, |p| pins.into_iter().rev().for_each(|id| p.pin(id, !pinned)))
        });
        m.add(tr("Hide Projects"), move |a, _, cx| {
            a.configure(cx, |p| p.excluded.extend(ids))
        });
    }

    fn project_link(
        &self,
        line: Stateful<Div>,
        tree: &Tree,
        side: customize::Side,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let root = tree.root.clone();
        let several = side.clone();
        let (tab, menu) = (root.clone(), root.clone());
        let hint = format!("{}  {}\n{}", tree.branch, tree.summary, tree.short_root);
        if !tree.available() {
            return line
                .opacity(0.65)
                .tooltip(tip(tree.error.clone().unwrap_or(hint)))
                .on_click(cx.listener(move |a, e: &ClickEvent, w, cx| {
                    a.leave_field(w, cx);
                    a.mark_side(&side, e.modifiers(), cx);
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |a, _, w, cx| {
                        if a.marks_menu(&several, w, cx) {
                            cx.stop_propagation()
                        }
                    }),
                );
        }
        line.tooltip(tip(hint))
            .on_click(cx.listener(move |a, e: &ClickEvent, w, cx| {
                a.leave_field(w, cx);
                if !a.mark_side(&side, e.modifiers(), cx) {
                    a.open_tree(root.clone(), "here", w, cx)
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |a, _, w, cx| a.open_tree(tab.clone(), "behind", w, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |a, _, w, cx| {
                    cx.stop_propagation();
                    a.leave_field(w, cx);
                    if !a.marks_menu(&several, w, cx) {
                        a.tree_menu(&menu, w, cx)
                    }
                }),
            )
    }

    pub fn branch_button(&self, i: usize, width: f32, cx: &mut Cx) -> Option<Stateful<Div>> {
        let pane = &self.panes[i];
        let (_, tree) = self.projects.index.at(pane.path())?;
        let root = tree.root.clone();
        let t = look();
        let hover = t.hover;
        let title = changed::title(tree);
        let wide = width > 24.;
        Some(
            row()
                .id(("branch", i))
                .role(Role::Button)
                .aria_label(title.clone())
                .rounded(theme::round(5.))
                .justify_center()
                .gap(px(4.))
                .h(px(22.))
                .w(px(width))
                .flex_shrink_0()
                .text_color(t.accent_text)
                .child(symbol(BRANCH, 12., t.accent_text))
                .when(wide, |d| {
                    d.child(div().truncate().child(title.clone())).child(symbol(
                        "chevron.down",
                        8.,
                        t.soft,
                    ))
                })
                .hover(move |s| s.bg(hover))
                .tooltip(tip(title))
                .on_click(cx.listener(move |a, _, w, cx| {
                    a.activate(i, cx);
                    a.tree_menu(&root, w, cx)
                })),
        )
    }

    /// Focused branch switcher popup (used by inspector header branch pill and
    /// Projects list Branch column). Strictly about branches: switching,
    /// creating, renaming, and deleting — without unrelated views or remote ops.
    pub(super) fn branch_quick_menu(&mut self, i: usize, path: &Path, w: &Window, cx: &mut Cx) {
        let Some((repo, tree)) = self.projects.index.at(path) else {
            return;
        };
        let root = tree.root.clone();
        let current = tree.branch.clone();
        let detached = tree.detached;
        let mut m = Choices::default();

        // 1-click branch switching (opens the linked worktree when checked out there).
        let branches: Vec<String> = repo.branches.clone();
        let many = branches.len() > 8;
        let add_branch = |m: &mut Choices, branch: String| {
            let is_here = !detached && branch == current;
            let other_wt = repo
                .checkout_of(&branch)
                .filter(|other| other.root != root)
                .map(|other| (other.root.clone(), worktree_name(repo, &other.root)));
            if let Some((wt_root, wt_name)) = other_wt {
                m.line(
                    format!("{branch}  •  {wt_name}"),
                    true,
                    Some(false),
                    None,
                    move |app, w, cx| {
                        app.activate(i, cx);
                        app.open_tree(wt_root, "here", w, cx);
                    },
                );
            } else {
                let sw_root = root.clone();
                let sw_branch = branch.clone();
                m.line(branch, !is_here, Some(is_here), None, move |app, w, cx| {
                    app.switch_branch_now(sw_root, sw_branch, w, cx);
                });
            }
        };
        if branches.len() <= 15 {
            for branch in branches {
                add_branch(&mut m, branch);
            }
        } else {
            // Keep the menu compact on repos with many branches.
            if !detached {
                m.line(current.clone(), false, Some(true), None, |_, _, _| {});
            }
            m.sub(tr("Local branches"), |m| {
                for branch in branches {
                    add_branch(m, branch);
                }
            });
        }

        // Branch lifecycle actions only.
        m.rule();
        if many {
            let r = root.clone();
            m.add(tr("Switch Branch…"), move |a, w, cx| {
                a.target_tree(&r);
                a.tree_action("Switch Branch", w, cx);
            });
        }
        {
            let r = root.clone();
            m.add(tr("New Branch…"), move |a, w, cx| {
                a.target_tree(&r);
                a.tree_action("New Branch", w, cx);
            });
        }
        if !detached {
            let r = root.clone();
            m.add(tr("Rename Branch…"), move |a, w, cx| {
                a.target_tree(&r);
                a.tree_action("Rename Branch", w, cx);
            });
        }
        let deletable: Vec<String> = repo
            .branches
            .iter()
            .filter(|b| repo.checkout_of(b).is_none())
            .cloned()
            .collect();
        if !deletable.is_empty() {
            m.sub(tr("Delete Branch"), |m| {
                for b in deletable {
                    let r = root.clone();
                    m.add(b.clone(), move |a, w, cx| {
                        a.delete_branch_prompt(r, b, w, cx);
                    });
                }
            });
        }
        m.open(w, cx);
    }

    /// Lean overflow menu for the Inspector header `…` button: omits actions
    /// that are already 1-click controls right next to it (Open, Terminal,
    /// Editor, Remote, Branch switcher, Inspector tabs, and Fetch).
    pub(super) fn inspector_more_menu(&mut self, i: usize, path: &Path, w: &Window, cx: &mut Cx) {
        let Some((r, t)) = self.projects.index.at(path) else {
            return;
        };
        let target = path.to_owned();
        let mut m = Choices::default();

        for (label, mode) in [
            ("Open in New Tab", "tab"),
            ("Open Beside Current Folder", "beside"),
        ] {
            let to = target.clone();
            m.add(tr(label), move |a, w, cx| {
                a.activate(i, cx);
                a.open_tree(to, mode, w, cx);
            });
        }
        let copy = path.display().to_string();
        m.add(tr("Copy Path"), move |a, _, cx| a.copy_text(copy, cx));

        m.rule();
        let checkouts: Vec<_> = r.trees.iter().filter(|t| t.available()).collect();
        if checkouts.len() > 1 {
            m.sub(tr("Worktrees"), |m| {
                for other in checkouts {
                    let to = other.root.clone();
                    let label = format!(
                        "{}  •  {}",
                        worktree_name(r, &other.root),
                        other.branch
                    );
                    m.line(label, to != path, Some(to == path), None, move |a, w, cx| {
                        a.activate(i, cx);
                        a.open_tree(to, "here", w, cx);
                    });
                }
                m.rule();
                let nw_root = target.clone();
                m.add(tr("New Worktree…"), move |a, w, cx| {
                    a.target_tree(&nw_root);
                    a.tree_action("New Worktree", w, cx);
                });
            });
        } else {
            let nw_root = target.clone();
            m.add(tr("New Worktree…"), move |a, w, cx| {
                a.target_tree(&nw_root);
                a.tree_action("New Worktree", w, cx);
            });
        }

        let has_remote = r.remote.is_some() || t.ahead > 0 || t.behind > 0;
        if has_remote {
            let pull_root = target.clone();
            let pull_label = if t.behind > 0 {
                format!("{} (↓{})", tr("Pull…"), t.behind)
            } else {
                tr("Pull…")
            };
            m.add(pull_label, move |a, w, cx| {
                a.target_tree(&pull_root);
                a.tree_action("Pull", w, cx);
            });
            let push_root = target.clone();
            let push_label = if t.ahead > 0 {
                format!("{} (↑{})", tr("Push…"), t.ahead)
            } else {
                tr("Push…")
            };
            m.add(push_label, move |a, w, cx| {
                a.target_tree(&push_root);
                a.tree_action("Push", w, cx);
            });
        }

        if path != r.root() {
            let mut wt_actions = Vec::new();
            if t.locked {
                wt_actions.push("Unlock Worktree");
            } else {
                wt_actions.extend(["Lock Worktree", "Move Worktree"]);
                if !t.detached {
                    wt_actions.push("Remove Worktree");
                }
            }
            if !wt_actions.is_empty() {
                m.rule();
                for cmd in wt_actions {
                    let root = target.clone();
                    m.add(tr(cmd), move |a, w, cx| {
                        a.target_tree(&root);
                        a.tree_action(cmd, w, cx);
                    });
                }
            }
        }

        let id = r.id.clone();
        let pinned = self.projects.index.is_pinned(&id);
        let edit_root = target;
        m.rule()
            .add(tr("Edit Project"), move |a, w, cx| {
                a.target_tree(&edit_root);
                a.tree_action("Edit Project", w, cx);
            })
            .add(
                tr(if pinned {
                    "Unpin Project"
                } else {
                    "Pin Project"
                }),
                move |a, _, cx| a.configure(cx, |p| p.pin(id, !pinned)),
            );
        let hide = r.id.clone();
        let hidden = self.projects.index.prefs.excluded.contains(&hide);
        self.clean_choices(&mut m, &hide);
        m.add(
            tr(if hidden {
                "Show Project"
            } else {
                "Hide Project"
            }),
            move |a, _, cx| {
                a.configure(cx, |p| {
                    if !p.excluded.remove(&hide) {
                        p.excluded.insert(hide);
                    }
                })
            },
        );
        m.open(w, cx);
    }

    pub(super) fn tree_menu(&mut self, path: &Path, w: &Window, cx: &mut Cx) {
        let mut m = Choices::default();
        self.tree_choices(&mut m, path);
        m.open(w, cx)
    }
    pub fn tree_choices(&self, m: &mut Choices, path: &Path) {
        let Some((r, t)) = self.projects.index.at(path) else {
            return;
        };
        let target = path.to_owned();
        let active = self.active;
        for (label, mode) in [
            ("Open", "here"),
            ("Open in New Tab", "tab"),
            ("Open Beside Current Folder", "beside"),
        ] {
            let to = path.to_owned();
            m.add(tr(label), move |a, w, cx| a.open_tree(to, mode, w, cx));
        }
        let to = path.to_owned();
        m.add(tr("Open in Terminal"), move |a, _, _| {
            a.project_terminal(to)
        });
        let to = path.to_owned();
        m.add(tr("Open in Editor"), move |a, _, _| {
            platform::open_with(a.projects.index.prefs.editor.clone().into(), vec![to])
        });
        let to = path.display().to_string();
        m.add(tr("Copy Path"), move |a, _, cx| a.copy_text(to, cx));

        // Direct 1-click branch switching submenu.
        m.rule();
        let current = t.branch.clone();
        let detached = t.detached;
        let root = t.root.clone();
        m.sub(tr("Switch Branch"), |m| {
            for branch in &r.branches {
                let is_here = !detached && *branch == current;
                let other_wt = r
                    .checkout_of(branch)
                    .filter(|other| other.root != root)
                    .map(|other| (other.root.clone(), worktree_name(r, &other.root)));
                if let Some((wt_root, wt_name)) = other_wt {
                    m.line(
                        format!("{branch}  •  {wt_name}"),
                        true,
                        Some(false),
                        None,
                        move |a, w, cx| a.open_tree(wt_root, "here", w, cx),
                    );
                } else {
                    let sw_root = root.clone();
                    let sw_b = branch.clone();
                    m.line(branch.clone(), !is_here, Some(is_here), None, move |a, w, cx| {
                        a.switch_branch_now(sw_root, sw_b, w, cx);
                    });
                }
            }
            m.rule();
            let nb_root = root.clone();
            m.add(tr("New Branch…"), move |a, w, cx| {
                a.target_tree(&nb_root);
                a.tree_action("New Branch", w, cx);
            });
            if !detached {
                let rn_root = root.clone();
                m.add(tr("Rename Branch…"), move |a, w, cx| {
                    a.target_tree(&rn_root);
                    a.tree_action("Rename Branch", w, cx);
                });
            }
            let deletable: Vec<String> = r
                .branches
                .iter()
                .filter(|b| r.checkout_of(b).is_none())
                .cloned()
                .collect();
            if !deletable.is_empty() {
                m.sub(tr("Delete Branch"), |m| {
                    for b in deletable {
                        let del_root = root.clone();
                        m.add(b.clone(), move |a, w, cx| {
                            a.delete_branch_prompt(del_root, b, w, cx);
                        });
                    }
                });
            }
        });

        m.sub(tr("Worktrees"), |m| {
            for other in r.trees.iter().filter(|t| t.available()) {
                let to = other.root.clone();
                m.line(
                    other.branch.clone(),
                    to != path,
                    Some(to == path),
                    None,
                    move |a, w, cx| a.open_tree(to, "here", w, cx),
                );
            }
            m.rule();
            let nw_root = target.clone();
            m.add(tr("New Worktree…"), move |a, w, cx| {
                a.target_tree(&nw_root);
                a.tree_action("New Worktree", w, cx);
            });
        });

        m.sub(tr("Show in Inspector"), |m| {
            for (label, tab) in [
                ("Map", ProjectTab::Map),
                ("History", ProjectTab::History),
                ("Changes", ProjectTab::Changes),
                ("Contents", ProjectTab::Contents),
            ] {
                let r = root.clone();
                m.add(tr(label), move |a, w, cx| {
                    a.open_inspector_tab(active, r, tab, w, cx);
                });
            }
        });

        let mut actions = vec!["Git Changes", "Git History"];
        if r.remote.is_some() {
            actions.extend(["Fetch", "Pull", "Push", "Open Remote"]);
        }
        if path != r.root() {
            if t.locked {
                actions.push("Unlock Worktree")
            } else {
                actions.extend(["Lock Worktree", "Move Worktree"]);
                if !t.detached {
                    actions.push("Remove Worktree")
                }
            }
        }
        for cmd in actions {
            let root = target.clone();
            m.add(tr(cmd), move |a, w, cx| {
                a.target_tree(&root);
                a.tree_action(cmd, w, cx)
            });
        }
        let id = r.id.clone();
        let pinned = self.projects.index.is_pinned(&id);
        let edit_root = target.clone();
        m.rule()
            .add(tr("Edit Project"), move |a, w, cx| {
                a.target_tree(&edit_root);
                a.tree_action("Edit Project", w, cx)
            })
            .add(
                tr(if pinned {
                    "Unpin Project"
                } else {
                    "Pin Project"
                }),
                move |a, _, cx| a.configure(cx, |p| p.pin(id, !pinned)),
            );
        if pinned {
            let id = r.id.clone();
            m.add(tr("Move Pin to Top"), move |a, _, cx| {
                a.configure(cx, |p| p.pin(id, true))
            });
        }
        let around: Vec<_> = self.projects.index.listed().map(|r| r.id.clone()).collect();
        if let Some(n) = around.iter().position(|id| *id == r.id) {
            let id = r.id.clone();
            customize::moves(m, n, &around, move |app, before, cx| {
                app.move_project(&id, before.as_deref(), cx)
            });
        }
        let hide = r.id.clone();
        let hidden = self.projects.index.prefs.excluded.contains(&hide);
        self.clean_choices(m, &hide);
        m.add(
            tr(if hidden {
                "Show Project"
            } else {
                "Hide Project"
            }),
            move |a, _, cx| {
                a.configure(cx, |p| {
                    if !p.excluded.remove(&hide) {
                        p.excluded.insert(hide);
                    }
                })
            },
        );
    }

    pub fn project_sheet(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let s = &self.projects;
        let index = &s.index;
        let title = if self.panel == "Git Form" {
            s.action
        } else {
            self.panel
        };
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height);
        let busy = is_busy(cx);
        let head = row()
            .gap(px(9.))
            .flex_shrink_0()
            .child(symbol(BRANCH, 16., t.accent))
            .child(dialog::heading(tr(title)))
            .child(div().flex_1())
            .when(busy, |d| d.child(note(tr("Working…"))))
            .when(self.panel != "Git Form", |d| {
                d.child(tool(
                    "close-git",
                    "xmark",
                    tr("Close"),
                    |a, w, cx| a.dismiss(w, cx),
                    cx,
                ))
            });
        let sheet =
            dialog::sheet((width - 44.).min(if self.panel == "Git Form" { 520. } else { 760. }))
                .text_size(px(13.))
                .child(head);
        if self.panel == "Git Form" {
            let sheet = sheet.when(self.page == Some("Git"), |d| {
                d.on_mouse_down_out(cx.listener(|app, _, w, cx| app.dismiss(w, cx)))
            });
            return self.git_form(sheet, cx);
        }
        // Nothing is typed in these two, so a click beside them loses nothing.
        let mut sheet = sheet
            .h(px((height - 52.).min(590.)))
            .when(matches!(self.panel, "Git Changes" | "Git History"), |d| {
                d.on_mouse_down_out(cx.listener(|app, _, w, cx| app.dismiss(w, cx)))
            });
        let mut list = col()
            .id(self.panel)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(3.));
        let mut footer = row().gap(px(8.)).flex_shrink_0();
        match self.panel {
            "Git Changes" => {
                if let Some((_, tree)) = index.at(&s.target) {
                    sheet = sheet.child(
                        note(format!(
                            "{}  /  {}    {}",
                            tree.short_root, tree.branch, tree.summary
                        ))
                        .truncate(),
                    );
                    if tree.changes.is_empty() {
                        list = list.child(note(
                            tree.error
                                .clone()
                                .unwrap_or_else(|| tr("Working tree clean")),
                        ))
                    } else {
                        let count = tree.changes.len();
                        let rows = uniform_list(
                            "changes",
                            count,
                            cx.processor(|a, range: std::ops::Range<usize>, _, cx| {
                                let items: Vec<_> = {
                                    let Some((_, tree)) = a.projects.index.at(&a.projects.target)
                                    else {
                                        return Vec::new();
                                    };
                                    range
                                        .filter_map(|i| Some((i, tree.changes.get(i)?.clone())))
                                        .collect()
                                };
                                items
                                    .into_iter()
                                    .map(|(i, change)| a.change_row(i, &change, cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&s.changes_scroll)
                        .size_full();
                        let rows = self.scrolled("changes-scroll", rows, &s.changes_scroll, cx);
                        list = col().id("changed-files").min_h_0().flex_1().child(rows);
                    }
                    let has_unstaged = tree.changes.iter().any(|c| c.is_unstaged());
                    let root_for_stage = s.target.clone();
                    let root_for_unstage = s.target.clone();
                    let root_for_info = s.target.clone();
                    let active = self.active;
                    footer = footer
                        .child(note(tr("Select a file to see its diff.")).truncate())
                        .child(div().flex_1())
                        .when(has_unstaged, |d| {
                            d.child(
                                row()
                                    .id("sheet-stage-all")
                                    .role(Role::Button)
                                    .aria_label(tr("Stage All"))
                                    .h(px(24.))
                                    .px(px(10.))
                                    .rounded(theme::pill())
                                    .bg(t.button)
                                    .hover(|s| s.bg(look().pressed))
                                    .cursor_pointer()
                                    .child(tr("Stage All"))
                                    .on_click(cx.listener(move |a, _, w, cx| {
                                        a.stage_all_now(root_for_stage.clone(), true, w, cx);
                                    })),
                            )
                        })
                        .when(tree.has_staged, |d| {
                            d.child(
                                row()
                                    .id("sheet-unstage-all")
                                    .role(Role::Button)
                                    .aria_label(tr("Unstage All"))
                                    .h(px(24.))
                                    .px(px(10.))
                                    .rounded(theme::pill())
                                    .bg(t.button)
                                    .hover(|s| s.bg(look().pressed))
                                    .cursor_pointer()
                                    .child(tr("Unstage All"))
                                    .on_click(cx.listener(move |a, _, w, cx| {
                                        a.stage_all_now(root_for_unstage.clone(), false, w, cx);
                                    })),
                            )
                        })
                        .child(
                            row()
                                .id("sheet-open-info")
                                .role(Role::Button)
                                .aria_label(tr("Show in Inspector"))
                                .h(px(24.))
                                .px(px(10.))
                                .rounded(theme::pill())
                                .bg(t.button)
                                .hover(|s| s.bg(look().pressed))
                                .cursor_pointer()
                                .child(tr("Show in Inspector"))
                                .on_click(cx.listener(move |a, _, w, cx| {
                                    a.open_inspector_tab(
                                        active,
                                        root_for_info.clone(),
                                        ProjectTab::Changes,
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(button(tr("Git History"), "Target History", cx))
                        .child(if tree.has_staged {
                            main_button(tr("Commit Staged…"), "Target Commit", cx)
                        } else {
                            disabled_button(tr("Commit Staged…"), "Target Commit")
                        });
                } else {
                    list = list.child(note(tr("Worktree registration changed")))
                }
            }
            _ => {
                if let Some(state) = s.preview_list.clone() {
                    let lines = s.preview.clone();
                    let (added, danger, soft, ink) = (t.added, t.danger, t.soft, t.ink);
                    let rows = gpui::list(state, move |i, _, _| {
                        let line = &lines[i];
                        let color = match line.as_bytes().first() {
                            Some(b'+') => added,
                            Some(b'-') => danger,
                            Some(b'@') => soft,
                            _ => ink,
                        };
                        div()
                            .w_full()
                            .text_color(color)
                            .child(line.clone())
                            .into_any_element()
                    })
                    .size_full();
                    list = col()
                        .id(self.panel)
                        .flex_1()
                        .min_h_0()
                        .font_family("Menlo")
                        .text_size(px(12.))
                        .child(rows);
                }
                let root_for_info = s.target.clone();
                let active = self.active;
                let info_tab = if self.panel == "Git Diff" {
                    ProjectTab::Changes
                } else {
                    ProjectTab::History
                };
                footer = footer
                    .child(button(tr("Git Changes"), "Target Changes", cx))
                    .child(div().flex_1())
                    .child(
                        row()
                            .id("sheet-hist-info")
                            .role(Role::Button)
                            .aria_label(tr("Show in Inspector"))
                            .h(px(24.))
                            .px(px(10.))
                            .rounded(theme::pill())
                            .bg(t.button)
                            .hover(|s| s.bg(look().pressed))
                            .cursor_pointer()
                            .child(tr("Show in Inspector"))
                            .on_click(cx.listener(move |a, _, w, cx| {
                                a.open_inspector_tab(active, root_for_info.clone(), info_tab, w, cx);
                            })),
                    );
            }
        }
        sheet.child(list).child(footer)
    }

    fn change_row(&mut self, i: usize, change: &git::Change, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let hover = t.hover;
        let full = self.projects.target.join(&change.file);
        let label = match &change.from {
            Some(old) => format!("{} → {}", old.display(), change.file.display()),
            None => change.file.display().to_string(),
        };
        let code_color = if change.is_untracked() || change.code.starts_with('A') {
            t.added
        } else if change.is_gone() || change.code.contains('U') {
            t.danger
        } else {
            t.accent_text
        };
        let icon = self.picture_at(&full, 15., cx);
        let mut line = row()
            .id(("change", i))
            .role(Role::Button)
            .aria_label(format!("{}   {}", change.code, label))
            .h(px(30.))
            .gap(px(8.))
            .px(px(6.))
            .rounded(theme::round(5.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(
                div()
                    .w(px(20.))
                    .flex_shrink_0()
                    .font_family(theme::MONO)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(code_color)
                    .child(shared_code(&change.code)),
            )
            .child(icon)
            .child(div().flex_1().min_w_0().truncate().child(label));
        for (stage, cmd, symbol, label) in [
            (true, "Stage Selection", "plus.circle", "Stage"),
            (false, "Unstage Selection", "minus.circle", "Unstage"),
        ] {
            let code = change.code.as_bytes();
            if (stage && code[1] == b'.') || (!stage && matches!(code[0], b'.' | b'?')) {
                continue;
            }
            let files = std::iter::once(change.file.clone())
                .chain(change.from.clone())
                .collect::<Vec<_>>();
            line = line.child(tool(
                format!("git-{stage}-{i}"),
                symbol,
                tr(label),
                move |a, w, cx| {
                    a.projects.selection = files.clone();
                    a.submit_action(cmd, String::new(), String::new(), w, cx)
                },
                cx,
            ));
        }
        let change = change.clone();
        line.on_click(cx.listener(move |a, _, w, cx| a.read_git(Some(change.clone()), w, cx)))
    }

    fn git_form(&self, sheet: Div, cx: &mut Cx) -> Div {
        let s = &self.projects;
        let mut body = col()
            .id("git-fields")
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(7.));
        if !s.description.is_empty() {
            body = body.child(note(s.description.clone()))
        }
        let new = s.action == "New Worktree";
        if new {
            body = body.child(toggle(
                "Use an existing branch",
                s.existing,
                |a, _| a.projects.existing ^= true,
                cx,
            ));
        }
        let mut valid = !is_busy(cx);
        if !s.input.is_empty() {
            let value = self.input.read(cx).content.trim().to_owned();
            valid &= !value.is_empty() || s.action == "Edit Project";
            let mut label = row().gap(px(7.)).child(note(tr(s.input)));
            if (s.existing || s.action == "Switch Branch")
                && let Some((r, _)) = s.index.at(&s.target)
                && !r.branches.is_empty()
            {
                let repo = r.id.clone();
                label = label.child(tool(
                    "pick-branch",
                    "chevron.down.circle",
                    tr("Local branches"),
                    move |a, w, cx| {
                        let Some(r) = a.projects.index.repos.iter().find(|r| r.id == repo) else {
                            return;
                        };
                        let mut m = Choices::default();
                        for branch in &r.branches {
                            let used = r.trees.iter().any(|t| t.branch == *branch);
                            let value = branch.clone();
                            m.line(value.clone(), !used, Some(used), None, move |a, w, cx| {
                                a.input.update(cx, |input, cx| input.set(value, 0, w, cx))
                            });
                        }
                        m.open(w, cx)
                    },
                    cx,
                ))
            }
            if s.action == "Developer Folders" {
                label = label.child(tool(
                    "choose-projects",
                    "folder",
                    tr("Choose Folder…"),
                    |a, w, cx| a.pick_git_folder(false, w, cx),
                    cx,
                ))
            }
            body = body.child(label).child(field(&self.input));
            // Quick-pick branch list when switching branches or attaching an existing branch.
            if (s.existing || s.action == "Switch Branch")
                && let Some((r, t)) = s.index.at(&s.target)
                && !r.branches.is_empty()
            {
                let query = value.to_lowercase();
                let current_root = t.root.clone();
                let current_branch = t.branch.clone();
                let is_switch = s.action == "Switch Branch";
                let look_t = look();
                let hover = look_t.hover;
                let matching: Vec<_> = r
                    .branches
                    .iter()
                    .filter(|b| query.is_empty() || b.to_lowercase().contains(&query))
                    .take(12)
                    .map(|branch| {
                        let used_here = branch == &current_branch;
                        let other_wt = r
                            .checkout_of(branch)
                            .filter(|o| o.root != current_root)
                            .map(|o| (o.root.clone(), worktree_name(r, &o.root)));
                        let b_val = branch.clone();
                        let b_switch = branch.clone();
                        let sw_root = current_root.clone();
                        let muted = used_here || other_wt.is_some();
                        row()
                            .id(SharedString::from(format!("pick-b-{branch}")))
                            .role(Role::Button)
                            .h(px(24.))
                            .px(px(7.))
                            .gap(px(6.))
                            .rounded(theme::round(5.))
                            .text_size(px(12.))
                            .when(!used_here, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
                            .text_color(if muted { look_t.soft } else { look_t.ink })
                            .child(symbol(
                                BRANCH,
                                11.,
                                if used_here {
                                    look_t.accent
                                } else {
                                    look_t.soft
                                },
                            ))
                            .child(div().flex_1().min_w_0().truncate().child(branch.clone()))
                            .when(used_here, |d| {
                                d.child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(look_t.accent_text)
                                        .child(tr("Current")),
                                )
                            })
                            .when_some(other_wt.clone(), |d, (_, wt_name)| {
                                d.child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(look_t.soft)
                                        .child(wt_name),
                                )
                            })
                            .when(!used_here, |d| {
                                d.on_click(cx.listener(move |a, e: &ClickEvent, w, cx| {
                                    cx.stop_propagation();
                                    if let Some((wt_root, _)) = other_wt.clone() {
                                        a.open_tree(wt_root, "here", w, cx);
                                    } else if is_switch && e.click_count() >= 2 {
                                        a.switch_branch_now(sw_root.clone(), b_switch.clone(), w, cx);
                                    } else {
                                        let val = b_val.clone();
                                        a.input.update(cx, |input, cx| input.set(val, 0, w, cx));
                                    }
                                }))
                            })
                    })
                    .collect();
                if !matching.is_empty() {
                    body = body.child(
                        col()
                            .max_h(px(172.))
                            .id("branch-pick-list")
                            .overflow_y_scroll()
                            .p(px(3.))
                            .rounded(theme::round(6.))
                            .bg(look_t.button)
                            .gap(px(1.))
                            .children(matching),
                    );
                }
            }
            if self.git_two_fields() {
                let mut label = row().gap(px(7.)).child(note(tr(s.other)));
                if s.action == "Developer Folders" {
                    label = label.child(tool(
                        "choose-worktrees",
                        "folder",
                        tr("Choose Folder…"),
                        |a, w, cx| a.pick_git_folder(true, w, cx),
                        cx,
                    ))
                }
                body = body.child(label).child(field(&self.other));
                if matches!(s.action, "Developer Folders" | "Developer Apps" | "New Branch") {
                    valid &= !self.other.read(cx).content.trim().is_empty();
                }
            }
            if new && let Some((r, _)) = s.index.at(&s.target) {
                let dest = actions::destination(
                    &s.index.prefs.worktrees,
                    r.root(),
                    &value,
                    s.destination.as_deref(),
                );
                body = body
                    .child(
                        row()
                            .gap(px(5.))
                            .child(tool(
                                "choose-dest",
                                "folder",
                                tr("Choose Parent Folder…"),
                                |a, w, cx| a.pick_git_folder(false, w, cx),
                                cx,
                            ))
                            .child(note(paths::short(&dest)).truncate()),
                    )
                    .child(toggle(
                        "Open in Editor",
                        s.open_editor,
                        |a, _| a.projects.open_editor ^= true,
                        cx,
                    ))
                    .child(toggle(
                        "Copy .env from this worktree",
                        s.copy_env,
                        |a, _| a.projects.copy_env ^= true,
                        cx,
                    ));
                valid &= s.existing || !self.other.read(cx).content.trim().is_empty();
            }
        }
        let label = tr(match s.action {
            "Developer Folders" | "Developer Apps" | "Edit Project" | "Cleanup Time" => "Save",
            "New Worktree" | "New Branch" => "Create",
            "Rename Branch" => "Rename",
            "Delete Branch" => "Delete",
            "Discard Changes" => "Discard",
            cmd => cmd,
        });
        let apply = if !valid {
            disabled_button(label, "Git Apply")
        } else if matches!(
            s.action,
            "Remove Worktree" | "Delete Branch" | "Discard Changes"
        ) {
            dialog::risky(button(label, "Git Apply", cx))
        } else {
            main_button(label, "Git Apply", cx)
        };
        sheet.child(body).child(
            row()
                .flex_shrink_0()
                .justify_end()
                .gap(px(8.))
                .child(button(tr("Cancel"), "Dismiss", cx))
                .child(apply),
        )
    }
}
