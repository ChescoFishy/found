//! The files of a pane: as a list, as icons or as columns. Every row and cell
//! has its place by its number alone, so 10,000 files cost what ten do.
use super::*;
use settings::{BRANCH, CHANGES, Column, FIELDS};
use theme::{GridMark, Mark, look};
use view::*;

mod counts;
mod grid;
mod header;
mod marquee;
pub mod notice;
mod scroll;
mod typed;
pub use counts::{Count, count};
pub use grid::Grid;
pub use marquee::Marquee;
pub use scroll::scroll_to;
pub use typed::Typed;

/// How something chosen stands out: where the keyboard is, or elsewhere.
#[derive(Clone, Copy, PartialEq)]
enum Shade {
    Plain,
    Chosen,
    Idle,
}
/// Room for the sort mark and the chevron.
pub const COMPACT: f32 = 600.;
/// What the name keeps: enough to read it, and what is before it.
const NAME: f32 = 60. + 140.;
/// How wide a pane is before it shows a column that nobody asked for.
const LEAST: [f32; FIELDS.len()] = [0., 340., 720., 300., 600., 720., 660.];
/// Leave room for the date and right-aligned size in a native table.
fn table_extra(field: usize) -> f32 {
    match field {
        1 | 2 | 5 => 21.,
        3 => 17.,
        4 => -19.,
        _ => 0.,
    }
}
fn drawn_width(field: usize, width: f32) -> f32 {
    if look().theme.chrome.table {
        (width + table_extra(field)).max(settings::narrowest(field))
    } else {
        width
    }
}
/// The other way: what to remember for a column that is drawn so wide.
fn kept_width(field: usize, width: f32) -> f32 {
    if look().theme.chrome.table {
        width - table_extra(field)
    } else {
        width
    }
}
/// The columns of projects that fit, with the least important left out first:
/// those of folders, then where it is, what changed and last the branch.
fn project_fields(columns: &[Column], room: f32) -> Vec<(usize, f32)> {
    let mut left = room - NAME;
    let mut all: Vec<_> = columns.iter().enumerate().filter(|(_, c)| c.on).collect();
    all.sort_by_key(|(_, c)| match c.field {
        BRANCH => 0,
        CHANGES => 1,
        settings::LOCATION => 2,
        _ => 3,
    });
    let set = |c: &Column| (c.width > 0.).then(|| drawn_width(c.field, c.width));
    let mut fields = vec![];
    for (n, &(at, c)) in all.iter().enumerate() {
        let width = if c.field == BRANCH && room < 340. {
            // There the branch is next to the name.
            None
        } else if let Some(width) = set(c) {
            let least = drawn_width(c.field, settings::narrowest(c.field));
            (left >= least.min(width)).then_some(width.min(left))
        } else {
            // What has no width leaves the room to what someone gave one.
            let taken: f32 = all[n + 1..].iter().filter_map(|(_, c)| set(c)).sum();
            let free = left - taken;
            match c.field {
                BRANCH => Some((room * 0.22).clamp(110., 200.).min(free.max(110.))),
                // The lines that changed need more room than how many files.
                CHANGES => {
                    let lines = left >= 330. && free >= 172.;
                    (left >= 115.).then_some(if lines { 172. } else { 104. })
                }
                settings::LOCATION => {
                    (left >= 100.).then_some((left / 2.).min(200.).min(free.max(50.)))
                }
                field => {
                    let width = drawn_width(field, settings::usual_width(field));
                    let fits = room >= COMPACT && room >= LEAST[field] + 160.;
                    (fits && free >= width).then_some(width)
                }
            }
        };
        if let Some(width) = width {
            left -= width;
            fields.push((at, c.field, width))
        }
    }
    fields.sort_by_key(|(at, ..)| *at);
    fields.into_iter().map(|(_, field, width)| (field, width)).collect()
}

/// Digits of one width, so that dates and sizes line up under each other.
pub fn even_digits() -> FontFeatures {
    static EVEN: std::sync::LazyLock<FontFeatures> =
        std::sync::LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
    EVEN.clone()
}
fn list_margin() -> f32 {
    if look().theme.chrome.table { 5. } else { 4. }
}

/// What a detail keeps from the next one. Numbers end right before it, so
/// they need more.
fn ending(table: bool, ends: bool) -> f32 {
    match (table, ends) {
        (true, _) => 14.,
        (false, true) => 16.,
        (false, false) => 10.,
    }
}

impl Pane {
    /// The columns of the list, on show or not.
    pub fn list_columns(&self) -> &[Column] {
        if self.find.projects {
            &self.project_list.columns
        } else {
            &self.opts.columns
        }
    }
    fn list_columns_mut(&mut self) -> &mut [Column] {
        if self.find.projects {
            &mut self.project_list.columns
        } else {
            &mut self.opts.columns
        }
    }
    /// The column that decides the order of the list, if one does.
    pub fn sorted_by(&self) -> Option<(usize, bool)> {
        if self.find.projects {
            self.project_list.sort
        } else {
            (!self.shows_best_first()).then_some(self.opts.sort)
        }
    }
    /// Whether the size of a folder is how many items are in it.
    pub fn counts_items(&self) -> bool {
        self.sizes == settings::FolderSizes::Off && !look().theme.chrome.table
    }
    /// How wide a column is where its edge is taken.
    fn width_of(&self, at: usize) -> f32 {
        let Column { field, width, .. } = self.list_columns()[at];
        let shown = self.fields.iter().find(|(f, _)| *f == field);
        match shown.filter(|_| self.find.projects) {
            Some(&(_, shown)) => kept_width(field, shown),
            None => width,
        }
    }
    /// The edge of a column is on its left, and the names give or take the rest.
    pub fn resize_column(&mut self, at: usize, width: f32) {
        let field = self.list_columns()[at].field;
        let least = settings::narrowest(field);
        let mut most = 600f32;
        if self.find.projects {
            if !std::mem::replace(&mut self.held, true) {
                // The others stay as they are, or they would follow the room.
                for at in 0..self.project_list.columns.len() {
                    if self.fields.iter().any(|(f, _)| *f == self.project_list.columns[at].field) {
                        self.project_list.columns[at].width = self.width_of(at)
                    }
                }
            }
            let others = self.fields.iter().filter(|(f, _)| *f != field);
            let others: f32 = others.map(|(_, w)| w).sum();
            let room = self.room() - NAME - others;
            most = most.min(kept_width(field, room)).max(least)
        }
        self.list_columns_mut()[at].width = width.clamp(least, most).floor()
    }
    /// Settle what depends on the width. Called before every drawing.
    pub fn fit(&mut self, width: f32) {
        if std::mem::replace(&mut self.width, width) > width && !self.before.is_empty() {
            // The columns that no longer fit are those one came through.
            self.across.scroll_to_item(self.before.len())
        }
        let room = self.room();
        self.grid = Grid::new(self.opts.size, room);
        let old = std::mem::replace(
            &mut self.columns,
            if self.opts.mode == 0 {
                self.grid.columns
            } else {
                1
            },
        );
        if old != self.columns
            && let Some(i) = self.cursor
        {
            // Another number of columns moves everything: stay with the file.
            self.scroll
                .scroll_to_item(i / self.columns, ScrollStrategy::Nearest)
        }
        let shown = std::mem::take(&mut self.fields);
        if self.opts.mode != 1 {
            return;
        }
        if self.find.projects {
            let mut columns = self.project_list.columns.clone();
            if self.held {
                // Another one would come in below the pointer.
                columns.retain(|c| shown.iter().any(|(field, _)| *field == c.field))
            }
            self.fields = project_fields(&columns, room);
            return;
        }
        let searching = self.searching();
        let mut left = room - NAME;
        // Hide Location before it would crowd out the name in a split pane.
        if searching && left >= 100. {
            let width = (left / 2.).min(200.);
            self.fields.push((settings::LOCATION, width));
            left -= width;
        }
        if room < COMPACT {
            // As in a phone: only what tells two versions apart.
            if room > 300. && !searching {
                self.fields.push((1, 74.))
            }
            return;
        }
        for Column { field, width, on } in self.opts.columns {
            let least = LEAST[field] + if searching { 160. } else { 0. };
            let width = drawn_width(field, width);
            if on && room >= least && left >= width {
                left -= width;
                self.fields.push((field, width))
            }
        }
    }
    /// Inside the margins of the sheet.
    pub fn room(&self) -> f32 {
        let theme = look().theme;
        let edge = theme.margin + if theme.outlined { 1. } else { 0. };
        (self.width - 2. * edge).max(0.)
    }
    pub fn picked_folders(&self) -> usize {
        self.picked.folders
    }
}
impl Browser {
    fn shade(&self, i: usize, chosen: bool) -> Shade {
        match chosen {
            false => Shade::Plain,
            true if self.active == i && self.front => Shade::Chosen,
            true => Shade::Idle,
        }
    }
    /// The name as shown. Extensions carry less weight, or none at all.
    fn title(&self, i: usize, e: &Entry, shade: Shade) -> StyledText {
        self.styled(i, self.shown_name(e).into(), e, shade)
    }
    /// Where the arrow keys go on from, if the selection doesn't show it: it
    /// is one of many, or not chosen at all.
    fn is_cursor(&self, i: usize, n: usize, j: usize, chosen: bool) -> bool {
        let p = &self.panes[i];
        p.by_keys
            && self.front
            && self.active == i
            && n == p.before.len()
            && p.cursor == Some(j)
            && (!chosen || p.selected.len() > 1)
    }
    pub fn shown_name(&self, e: &Entry) -> String {
        let mut full = entry_name(e).into_owned();
        // Apps are known by their icon, as everywhere in macOS.
        let hides = e.is_package
            && full.len() >= 4
            && full.as_bytes()[full.len() - 4..].eq_ignore_ascii_case(b".app")
            || self.settings.hide_extensions && !e.is_folder();
        if hides && platform::can_hide_extension(&full) {
            full.truncate(full.len() - platform::extension(&full).len() - 1)
        }
        full
    }
    /// `text` is the name, or as much of it as fits.
    fn styled(&self, i: usize, text: SharedString, e: &Entry, shade: Shade) -> StyledText {
        let t = look();
        let typed = self.typed_part(i, &text).map(|part| {
            let line = UnderlineStyle {
                thickness: px(1.5),
                ..Default::default()
            };
            let mark = HighlightStyle {
                underline: Some(line),
                ..Default::default()
            };
            (part, mark)
        });
        let ext = platform::extension(&text).len();
        let harmless =
            self.settings.hide_extensions && platform::can_hide_extension(&entry_name(e));
        if t.theme.chrome.table || e.is_dir || harmless || ext == 0 {
            return StyledText::new(text).with_highlights(typed);
        }
        // gpui mixes a translucent color with the one already there.
        let list = theme::over(t.list, t.window);
        let soft = match shade {
            Shade::Chosen => theme::over(t.chosen_soft, theme::over(t.selection, list)),
            Shade::Idle => theme::over(t.soft, theme::over(t.idle, list)),
            Shade::Plain => theme::over(t.soft, list),
        };
        let dim = HighlightStyle {
            color: Some(soft.into()),
            ..Default::default()
        };
        let range = text.len() - ext - 1..text.len();
        let both = combine_highlights([(range, dim)], typed).collect::<Vec<_>>();
        StyledText::new(text).with_highlights(both)
    }
    fn dots(&mut self, e: &Entry, on: Rgba, cx: &mut Cx) -> Option<(Div, f32)> {
        let colors = self.tags_of(e, cx);
        let count = colors.slice().len();
        (count > 0).then(|| {
            let width = 8. + 6. * (count - 1) as f32;
            let row = row()
                .flex_shrink_0()
                .children(colors.slice().iter().enumerate().map(|(i, &color)| {
                    div()
                        .size(px(8.))
                        .when(i > 0, |d| d.ml(px(-2.)))
                        .rounded_full()
                        .border(px(0.75))
                        .border_color(on)
                        .bg(rgb(platform::tags::COLORS[color as usize]))
                }));
            (row, width)
        })
    }
    /// The colors of its Finder tags. They are read once per version of a file.
    fn tags_of(&mut self, e: &Entry, cx: &mut Cx) -> TagDots {
        if archive::is_inside(&e.path) {
            return TagDots::default();
        }
        let stamp = e.changed;
        if let Some(&(time, colors)) = self.tags.get(&e.path)
            && time == stamp
        {
            return colors;
        }
        if self.tags.len() > 8192 {
            self.tags.clear()
        }
        // What was there stays until the new ones are read, or dots would blink.
        let shown = self.tags.get(&e.path).map_or_default(|&(_, c)| c);
        self.tags.insert(e.path.clone(), (stamp, shown));
        let key = e.path.clone();
        let task = cx.background_executor().spawn(async move {
            let colors = TagDots::from_iter(
                platform::tags::read(&key)
                    .unwrap_or_default()
                    .iter()
                    .map(|s| platform::tags::index(s))
                    .filter(|i| *i > 0),
            );
            (key, colors)
        });
        cx.spawn(async move |this, cx| {
            let (key, colors) = task.await;
            // Skip waking the main thread when the file has no tags (the 99% case)
            // and nothing stale was cached for it.
            if colors == shown {
                return;
            }
            this.update(cx, |app, cx| {
                if let Some((time, known)) = app.tags.get_mut(&key)
                    && *time == stamp
                    && *known != colors
                {
                    *known = colors;
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
        shown
    }
    fn renaming(&self, i: usize, path: &Path) -> bool {
        self.panel == "Rename" && self.active == i && self.edit.is_about(path)
    }
    /// A line of the list or of a column: what they share is the name.
    fn line(
        &mut self,
        i: usize,
        n: usize,
        j: usize,
        dir_git: &projects::DirGit<'_, '_>,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let rows = self.panes[i].rows_at(n);
        let e = &rows[j];
        let hidden = self.panes[i].hidden;
        let counted = self.panes[i].fields.iter().any(|(field, _)| *field == 3)
            && self.panes[i].counts_items()
            && e.is_folder();
        let items = if counted {
            self.count_of(e, hidden, cx)
        } else {
            None
        };
        let p = &self.panes[i];
        let list = p.opts.mode == 1;
        let table = t.theme.chrome.table;
        let chosen = p.is_chosen(n, &e.path) && !p.is_other(j);
        let near = |j: Option<usize>| {
            j.and_then(|j| Some((j, rows.get(j)?)))
                .is_some_and(|(j, e)| p.is_chosen(n, &e.path) && !p.is_other(j))
        };
        let joins = [near(j.checked_sub(1)), near(Some(j + 1))];
        let shade = match self.shade(i, chosen) {
            // The way here, not what the keyboard is on.
            Shade::Chosen if n < p.before.len() => Shade::Idle,
            shade => shade,
        };
        let (git_dim, git_mark) = dir_git.row_decoration(e);
        let git_mark = git_mark
            .filter(|_| !p.fields.iter().any(|(field, _)| *field == CHANGES))
            .map(str::to_owned);
        let faint = e.is_hidden || self.cut.contains(&e.path) || git_dim;
        let ink = match shade {
            Shade::Chosen => t.chosen,
            _ if faint => t.soft,
            _ => t.ink,
        };
        let cursor = self.is_cursor(i, n, j, chosen);
        let project = p.find.projects.then(|| self.projects.index.row_of(&rows, j));
        let project = project.flatten();
        let index = &self.projects.index;
        let depth = if project.as_ref().is_some_and(|row| row.nested(&rows[..j], index)) {
            1
        } else if list && !p.searching() {
            e.path
                .strip_prefix(p.path())
                .map_or(0, |path| path.components().count().saturating_sub(1))
        } else {
            0
        };
        let part = project.as_ref().map_or(projects::Part::Alone, |row| row.part);
        let open = p.expanded.contains(&e.path) && part != projects::Part::Place;
        let folder = e.is_folder();
        // An archive opens in its place too, and is still a file.
        let opens = match &project {
            Some(row) => row.worktrees > 0,
            None => archive::leads_in(e),
        };
        let nested = list && (!p.searching() || p.find.projects);
        let fields: smallvec::SmallVec<[(usize, f32); 8]> = if list {
            p.fields.iter().copied().collect()
        } else {
            smallvec::SmallVec::new()
        };
        // Keep the disclosure, icon and a readable name inside their column
        // even when the tree is many levels deep.
        let name_room = p.room() - fields.iter().map(|(_, w)| *w).sum::<f32>();
        let indent = (depth as f32 * 16.).min((name_room - 140.).max(0.));
        let compact = p.room() < COMPACT;
        let show_sizes = p.sizes != settings::FolderSizes::Off;
        let renaming = n == p.before.len() && self.renaming(i, &e.path);
        let zoom = self.settings.zoom;
        let height = theme::row_height_at(self.settings.density, zoom);
        let icon_size = theme::list_icon(zoom);
        let name_size = theme::name_size(zoom);
        let detail_size = theme::detail_size(zoom);
        let mark = t.theme.list.mark;
        let fill = match shade {
            Shade::Plain => None,
            Shade::Chosen => Some((t.selection, t.mark)),
            Shade::Idle => Some((t.idle, t.idle)),
        };
        // Rows that touch are one shape, which a gradient in each would cut up.
        let paint = |fill: Rgba| match shade {
            Shade::Chosen if joins == [false; 2] || t.theme.list.gap > 0. => t.chosen_fill(),
            _ => fill.into(),
        };
        // A translucent inactive selection should read as one continuous fill.
        let back = t.stripe.filter(|_| list && !chosen && j % 2 == 1);
        let soft = if shade == Shade::Chosen {
            t.chosen_soft
        } else {
            t.soft
        };
        let icon = match &project {
            Some(row) => self.project_picture(row, e, icon_size, soft, cx),
            None => self.picture(e, icon_size, cx),
        };
        let surface = theme::over(t.list, t.window);
        let dots = self
            .dots(
                e,
                fill.map_or(surface, |(fill, _)| theme::over(fill, surface)),
                cx,
            )
            .map(|(d, _)| d);
        let count = project.as_ref().and_then(|row| {
            // Next to the title, as it is about what is inside.
            self.worktree_count(i, j, row, open, soft, cx)
        });
        let field = if renaming {
            div()
                .flex_1()
                .min_w_0()
                .child(field(&self.input))
                .into_any_element()
        } else {
            row()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(
                    div()
                        .map(|d| if count.is_some() { d.flex_initial() } else { d.flex_1() })
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis_middle()
                        .child(
                            self.found_title(i, e, depth > 0, shade == Shade::Chosen)
                                .unwrap_or_else(|| self.title(i, e, shade)),
                        ),
                )
                .children(count.map(|count| {
                    let count = count.text_size(px(detail_size));
                    row().flex_1().flex_shrink_0().child(count)
                }))
                .when(project.is_some() && part != projects::Part::Place && name_room > 310., |d| {
                    d.children(self.projects.index.project_detail(&e.path).map(|detail| {
                        div()
                            .text_size(px(detail_size))
                            .text_color(soft)
                            .max_w(relative(0.45))
                            .truncate()
                            .child(detail)
                    }))
                })
                .children(git_mark.map(|code| {
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if shade == Shade::Chosen {
                            ink
                        } else {
                            t.accent_text
                        })
                        .child(code)
                }))
                .children(dots)
                .children(self.mark_of(i, &e.path, shade == Shade::Chosen))
                .children(self.run_mark(&e.path, soft, cx))
                .into_any_element()
        };
        let name_part = row()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(if table { 5. } else { 7. }))
            .pr(px(8.))
            .font_family(t.theme.family)
            // A project is the heading of what is in it.
            .font_weight(match project {
                Some(_) if part != projects::Part::Place => FontWeight::SEMIBOLD,
                _ => t.weight(folder),
            })
            .text_size(px(name_size))
            .child(icon.when(faint, |d| d.opacity(0.45)))
            .child(field);
        let details = fields.into_iter().map(|(field, width)| {
            let text: SharedString = match field {
                BRANCH | CHANGES => "".into(),
                1 if compact => platform::date(e.modified, 4),
                1 => platform::date(e.modified, self.settings.dates),
                2 => platform::date(e.created, self.settings.dates),
                3 if e.is_dir && !show_sizes && table => "--".into(),
                // It is in several folders, so what is in one says little.
                3 if part == projects::Part::Title && !show_sizes => "–".into(),
                3 if e.is_dir && !show_sizes => {
                    items.map_or("–".into(), |n| counts::words(n).into())
                }
                3 if table && e.size == Some(0) && !e.size_estimated => tr("Zero bytes").into(),
                3 => platform::size_text(e.size, e.size_estimated),
                4 => SharedString::from(platform::kind(e)),
                5 => platform::date(e.accessed, self.settings.dates),
                6 if e.opens == 0 => "–".into(),
                6 => e.opens.to_string().into(),
                _ => location(e, self.panes[i].path()).into(),
            };
            let ends = field == 3 || field == 6 || compact;
            let content = match field {
                BRANCH => self.branch_cell(&e.path, part, ends, soft),
                CHANGES => {
                    let chosen = (shade == Shade::Chosen).then_some(soft);
                    self.changes_cell(&e.path, part, width, ends, chosen)
                }
                _ => text.into_any_element(),
            };
            div()
                .w(px(width))
                .flex_shrink_0()
                .pr(px(ending(table, ends)))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_family(t.theme.details)
                .text_size(px(detail_size))
                .text_color(soft)
                .font_features(even_digits())
                .when(ends, |d| d.text_right())
                .child(content)
        });
        let shape = |color: Rgba| theme::plate(mark, t.theme.list.gap, color, None, [false; 2]);
        let hover = t.hover;
        // Finder's own table has none.
        let hovers = shade == Shade::Plain && !table && !renaming;
        let cell = row()
            .group("line")
            .relative()
            .w_full()
            .h(px(height))
            .px(px(if list { 14. } else { 16. }))
            .when(table && list, |d| d.pl(px(12.)).pr(px(3.)))
            .text_color(ink)
            // In the shape a chosen row has, as in Finder.
            .when_some(back, |d, stripe| d.child(shape(stripe)))
            .when(hovers, |d| {
                d.child(shape(rgba(0)).group_hover("line", move |s| s.bg(hover)))
            })
            .when_some(t.row_line.filter(|_| list), |d, line| {
                // A border would shorten the selection by a pixel, splitting
                // the outline of adjacent selected rows.
                let inset = if t.theme.list.lines { 0. } else { mark.inset() };
                let rule = div().absolute().bottom_0().h(px(1.)).bg(line);
                d.child(rule.left(px(inset)).right(px(inset)))
            })
            .when_some(fill, |d, (fill, line)| {
                d.child(theme::emphasize(
                    theme::plate(mark, t.theme.list.gap, paint(fill), Some(line), joins),
                    "line-selection",
                ))
            })
            .when(cursor, |d| {
                let color = if shade == Shade::Chosen {
                    t.chosen
                } else {
                    t.accent
                };
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(shape(rgba(0)).border(px(1.5)).border_color(color)),
                )
            })
            .when(nested, |d| {
                let chevron = if !opens {
                    div().w(px(14.)).flex_shrink_0().into_any_element()
                } else {
                    symbol_in(
                        14.,
                        if open {
                            "chevron.down"
                        } else {
                            "chevron.right"
                        },
                        if table { 9.5 } else { 9. },
                        soft,
                    )
                    .id("disclose")
                    .h_full()
                    .role(Role::Button)
                    .aria_label(tr(if open { "Collapse" } else { "Expand" }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.expand(i, j, cx)
                        }),
                    )
                    .into_any_element()
                };
                d.child(div().w(px(indent)).flex_shrink_0()).child(chevron)
            })
            .child(name_part)
            .children(details)
            .when(!list && opens, |d| {
                let ink = if shade == Shade::Chosen {
                    soft
                } else {
                    t.faint
                };
                d.child(symbol("chevron.right", 9., ink))
            });
        let cell = cell
            .id(("line", (n << 32) + j))
            .when(nested && folder, |d| d.aria_expanded(open));
        self.behave(cell, i, n, j, e, chosen, cx)
    }
    /// Clicks, menus, dragging and dropping: the same however a file is shown.
    #[allow(clippy::too_many_arguments)]
    fn behave(
        &self,
        cell: Stateful<Div>,
        i: usize,
        n: usize,
        j: usize,
        e: &Entry,
        chosen: bool,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let p = &self.panes[i];
        let active = n == p.before.len();
        let path = e.path.clone();
        let folder = e.is_folder();
        let cell = cell
            .role(Role::ListItem)
            .aria_label(entry_name(e).into_owned())
            .aria_selected(chosen)
            .aria_position_in_set(j + 1)
            .aria_size_of_set(p.rows_at(n).len());
        if active && self.renaming(i, &path) {
            // Clicks in the name being edited belong to the text.
            return cell.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        }
        let drag = if chosen && active && p.selected.len() > 1 {
            p.picked.drag.clone().with_leader(path.clone())
        } else {
            drag::Drag::new(vec![(path.clone(), e.is_dir)])
        };
        let cell = drag::source(cell, drag);
        let cell = if folder {
            drag::target(cell, path.clone(), cx)
        } else {
            cell
        };
        let [middle, pressed] = [path.clone(), path.clone()];
        cell.when(archive::leads_in(e), |d| {
            d.on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.new_tab_behind(middle.clone(), cx)
                }),
            )
        })
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.leave_field(w, cx);
                app.activate(i, cx);
                app.enter_column(n, cx);
                if !chosen || !active {
                    app.current().select(j, Modifiers::default());
                    app.follow(cx)
                }
                app.current().pick();
                app.file_menu(w, cx);
                cx.notify()
            }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                app.leave_field(w, cx);
                app.activate(i, cx);
                app.enter_column(n, cx);
                app.current().by_keys = false;
                app.end_typing();
                let m = event.modifiers;
                app.forced = false;
                app.pressed = (event.click_count == 1).then(|| pressed.clone());
                if event.click_count == 2 && !m.shift && app.is_heading(i, j) {
                    // There is more than one place it could lead to.
                    app.expand(i, j, cx)
                } else if event.click_count == 2 && !m.shift {
                    app.current().pick();
                    app.open(m.platform, cx)
                } else if !chosen || !active || m.platform || m.shift {
                    app.current().select(j, m);
                    app.follow(cx)
                }
                cx.notify()
            }),
        )
        .on_mouse_pressure(cx.listener(move |app, e: &MousePressureEvent, w, cx| {
            if e.stage == PressureStage::Force && app.pressed.as_ref() == Some(&path) {
                app.force_click(w, cx)
            }
        }))
        // Several could be about to be dragged: only letting go picks one.
        .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
            if std::mem::take(&mut app.forced) {
                return;
            }
            if chosen && !e.modifiers().modified() && app.pane().selected.len() > 1 {
                app.current().select(j, Modifiers::default());
                app.follow(cx);
                cx.notify()
            }
        }))
    }
    /// Fill the space below the files without adding selectable or scrollable rows.
    fn empty_stripes(&self, count: usize) -> Option<Div> {
        let t = look();
        let color = t.stripe.filter(|_| t.theme.chrome.table)?;
        let Mark::Fill { inset, corner } = t.theme.list.mark else {
            return None;
        };
        let height = theme::row_height_at(self.settings.density, self.settings.zoom);
        let first_stripe = count + usize::from(count.is_multiple_of(2));
        let first = list_margin() + first_stripe as f32 * height;
        let stripes = canvas(
            |_, _, _| {},
            move |bounds, _, w, _| {
                let width = bounds.size.width - px(2. * inset);
                let mut y = bounds.top() + px(first);
                while y < bounds.bottom() && width > px(0.) {
                    let rect =
                        Bounds::new(point(bounds.left() + px(inset), y), size(width, px(height)));
                    w.paint_quad(fill(rect, color).corner_radii(px(corner)));
                    y += px(2. * height);
                }
            },
        );
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(stripes.size_full()),
        )
    }
    /// What a pane shows, without its bar.
    pub fn body(&mut self, i: usize, cx: &mut Cx) -> Div {
        if let Some(tips) = self.search_tips(i, cx) {
            return tips;
        }
        if self.choosing_filter(i) {
            return self.filter_choices(i, cx);
        }
        let p = &self.panes[i];
        let columns = p.opts.mode == 2 && p.shows_columns();
        let columns = columns.then(|| self.columns_view(i, cx));
        let p = &self.panes[i];
        let content = match p.opts.mode {
            _ if let Some(columns) = columns => columns,
            _ if p.rows.is_empty() => {
                let why = notice::Why {
                    error: p.error,
                    loading: p.loading,
                    unseen: p.unseen,
                    narrow: p.room() < 280.,
                    active: true,
                };
                self.notice(i, p.path(), why, cx)
            }
            mode => {
                let cols = p.columns;
                let n = p.rows.len();
                let margin = if mode == 0 {
                    p.grid.margin
                } else {
                    list_margin()
                };
                let rows = uniform_list(
                    ("files", i),
                    n.div_ceil(cols),
                    cx.processor(move |app, range: std::ops::Range<usize>, w, cx| {
                        // The files can change between laying out and drawing.
                        let Some((n, dir)) = app.panes.get(i).map(|p| (p.rows.len(), p.path().to_owned()))
                        else {
                            return range.map(|_| div().into_any_element()).collect::<Vec<_>>();
                        };
                        let git_index = app.projects.index.clone();
                        let dir_git = git_index.for_dir(&dir);
                        range
                            .map(|r| {
                                if mode != 0 {
                                    return if r < n {
                                        app.line(i, 0, r, &dir_git, cx).into_any_element()
                                    } else {
                                        div().into_any_element()
                                    };
                                }
                                let Some(g) = app.panes.get(i).map(|p| p.grid) else {
                                    return div().into_any_element();
                                };
                                row()
                                    .w_full()
                                    .px(px(g.margin))
                                    .pb(px(g.gap))
                                    .children(
                                        (r * cols..((r + 1) * cols).min(n))
                                            .map(|j| app.icon_cell(i, j, &dir_git, w, cx)),
                                    )
                                    .into_any_element()
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&p.scroll)
                .py(px(margin))
                .size_full();
                self.scrolled(("files-bar", i), rows, &p.scroll, cx)
                    .children(self.outline(i))
            }
        };
        let place = drag::target(div().id(("content", i)), p.path().to_owned(), cx)
            .role(Role::List)
            .aria_label(name(p.path()))
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .on_pinch(cx.listener(move |app, e: &PinchEvent, _, cx| {
                app.activate(i, cx);
                app.pinch(e, cx)
            }))
            .when(p.opts.mode == 1 && p.error.is_none(), |d| {
                d.children(self.empty_stripes(p.rows.len()))
            })
            .child(self.swipes(i, cx))
            .child(content)
            .children(self.swipe_arrow(i))
            .children(self.typed_view(i))
            .children(self.zoom_bar(i, cx))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    app.leave_field(w, cx);
                    app.activate(i, cx);
                    app.current().selected.clear();
                    app.follow(cx);
                    app.folder_menu(w, cx);
                    cx.notify()
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, w, cx| {
                    app.leave_field(w, cx);
                    app.activate(i, cx);
                    app.start_marquee(i, e, cx)
                }),
            );
        col()
            .size_full()
            .children(self.search_bar(i, cx))
            .when(p.opts.mode == 1 && p.error.is_none(), |d| {
                d.child(self.header(i, cx))
            })
            .child(place)
    }
    pub fn line_at(
        &mut self,
        i: usize,
        n: usize,
        j: usize,
        dir_git: &projects::DirGit<'_, '_>,
        cx: &mut Cx,
    ) -> AnyElement {
        if self.panes.get(i).is_some_and(|p| j < p.rows_at(n).len()) {
            self.line(i, n, j, dir_git, cx).into_any_element()
        } else {
            div().into_any_element()
        }
    }
}
fn p_active(p: &Pane) -> usize {
    p.before.len()
}
/// "folder › inside" for what is below the folder searched.
fn location(e: &Entry, root: &Path) -> String {
    let parent = e.path.parent().unwrap_or(root);
    match parent.strip_prefix(root) {
        Ok(rest) if rest.as_os_str().is_empty() => name(root),
        Ok(rest) => rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy().replace(':', "/"))
            .collect::<Vec<_>>()
            .join(" › "),
        Err(_) => paths::short(parent),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn narrow_search_panes_leave_room_for_the_name() {
        let mut pane = Pane::new(PathBuf::new());
        pane.opts.mode = 1;
        pane.query = "file".into();
        for width in [160., 200., 260., 320., 500., 800.] {
            pane.fit(width);
            assert!(pane.fields.iter().all(|(_, w)| *w > 0.));
            let used = pane.fields.iter().map(|(_, w)| *w).sum::<f32>();
            assert!(used <= (pane.room() - 200.).max(0.));
        }
        assert!(pane.fields.contains(&(settings::LOCATION, 200.)));
    }
    fn projects(width: f32) -> Pane {
        let mut pane = Pane::new(PathBuf::new());
        pane.opts.mode = 1;
        pane.find.projects = true;
        pane.project_list =
            settings::ProjectList::beside(&settings::Options::default().columns);
        pane.fit(width);
        pane
    }
    fn shown(pane: &Pane) -> Vec<usize> {
        pane.fields.iter().map(|(field, _)| *field).collect()
    }
    #[::core::prelude::v1::test]
    fn projects_leave_out_what_matters_least() {
        const LOCATION: usize = settings::LOCATION;
        for width in (150..1600).step_by(10) {
            let pane = projects(width as f32);
            let used = pane.fields.iter().map(|(_, w)| *w).sum::<f32>();
            assert!(used <= (pane.room() - 200.).max(0.), "{width}");
        }
        let of = |width| shown(&projects(width));
        assert!(of(280.).is_empty());
        assert_eq!(of(400.), [BRANCH]);
        assert_eq!(of(480.), [BRANCH, CHANGES]);
        assert_eq!(of(590.), [BRANCH, CHANGES, LOCATION]);
        assert_eq!(of(1500.), [BRANCH, CHANGES, LOCATION, 1, 3, 4]);
        // Where they are does not say which of them matters.
        let mut pane = projects(480.);
        settings::move_column(&mut pane.project_list.columns, LOCATION, 0);
        settings::move_column(&mut pane.project_list.columns, CHANGES, 0);
        pane.fit(480.);
        assert_eq!(shown(&pane), [CHANGES, BRANCH]);
        pane.fit(590.);
        assert_eq!(shown(&pane), [CHANGES, LOCATION, BRANCH]);
    }
    #[::core::prelude::v1::test]
    fn a_column_of_projects_has_the_width_it_was_given() {
        let mut pane = projects(1000.);
        let at = |pane: &Pane, field| {
            let mut all = pane.project_list.columns.iter();
            all.position(|c| c.field == field).unwrap()
        };
        let width = |pane: &Pane, field| {
            let found = pane.fields.iter().find(|(f, _)| *f == field);
            found.map(|(_, width)| *width)
        };
        let before = pane.fields.clone();
        let branch = at(&pane, BRANCH);
        assert_eq!(pane.width_of(branch), before[0].1);
        // The others stay as wide as they are, and none comes in meanwhile.
        pane.resize_column(branch, 90.);
        pane.fit(1000.);
        assert_eq!(pane.fields[0], (BRANCH, 90.));
        assert_eq!(pane.fields[1..], before[1..]);
        // As far as the name can still be read.
        pane.resize_column(branch, 5000.);
        pane.fit(1000.);
        assert_eq!(pane.fields.iter().map(|(_, w)| *w).sum::<f32>(), pane.room() - NAME);
        assert_eq!(pane.fields[1..], before[1..]);
        pane.resize_column(branch, 260.);
        pane.held = false;
        for room in [1000., 1400., 700.] {
            pane.fit(room);
            assert_eq!(width(&pane, BRANCH), Some(260.), "{room}");
        }
        pane.fit(420.);
        assert!(width(&pane, BRANCH).unwrap() <= pane.room() - NAME);
        // One that was asked for comes before room that nobody asked for.
        let mut pane = projects(560.);
        assert_eq!(width(&pane, 3), None);
        settings::toggle(&mut pane.project_list.columns, 3);
        settings::toggle(&mut pane.project_list.columns, 3);
        settings::toggle(&mut pane.project_list.columns, BRANCH);
        pane.fit(560.);
        assert_eq!(shown(&pane), [CHANGES, settings::LOCATION, 3]);
        assert_eq!(width(&pane, 3), Some(80.));
    }
}
