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
pub use counts::Count;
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
/// What the name keeps: enough to read it, and what is before it.
const NAME: f32 = 60. + 140.;
/// The same in a pane that is `room` wide. In a narrow one the names are most
/// of what shows without scrolling to the side, so they get more.
fn name_room(room: f32) -> f32 {
    (NAME + ((900. - room) / 5.).clamp(0., 60.)).min((room * 0.8).max(140.))
}
/// The least that dragging their edge leaves of the names.
const NAME_LEAST: f32 = 140.;
/// The most, so that the next column can still be seen.
fn name_most(room: f32) -> f32 {
    name_room(room).max(room - 60.)
}
/// What the names get next to columns that take `columns`. In a list narrower
/// than the one they were given their room in, they give way first.
fn name_beside(columns: f32, room: f32, names: settings::Names) -> f32 {
    let usual = name_room(room);
    let least = if names.least > 0. {
        let gone = (names.room - room).max(0.);
        (names.least - gone).max(names.least.min(usual))
    } else {
        usual
    };
    least.max(room - columns - names.rest)
}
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
/// The columns of projects. Those without a width of their own share the room
/// there is: first the branch, then what changed, where it is and the rest.
fn project_fields(columns: &[Column], room: f32, changes: f32) -> Vec<(usize, f32)> {
    let mut left = room - NAME;
    let mut all: Vec<_> = columns.iter().enumerate().filter(|(_, c)| c.on).collect();
    all.sort_by_key(|(_, c)| match c.field {
        BRANCH => 0,
        CHANGES => 1,
        settings::LOCATION => 2,
        _ => 3,
    });
    let set = |c: &Column| {
        (c.width > 0.).then(|| {
            let width = drawn_width(c.field, c.width);
            if c.field == CHANGES { width.max(changes) } else { width }
        })
    };
    let mut fields = vec![];
    for (n, &(at, c)) in all.iter().enumerate() {
        let width = set(c).unwrap_or_else(|| {
            // What has no width leaves the room to what someone gave one.
            let taken: f32 = all[n + 1..].iter().filter_map(|(_, c)| set(c)).sum();
            let free = left - taken;
            match c.field {
                BRANCH => (room * 0.22).clamp(110., 200.).min(free.max(110.)),
                CHANGES if left >= 330. && free >= 172. => changes.max(172.),
                CHANGES => changes.max(104.),
                settings::LOCATION => (left / 2.).min(free).clamp(140., 200.),
                field => drawn_width(field, settings::usual_width(field)),
            }
        });
        left -= width;
        fields.push((at, c.field, width))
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
    pub fn shows_sizes(&self) -> bool {
        self.find.projects || self.sizes != settings::FolderSizes::Off
    }
    /// Whether the size of a folder is how many items are in it.
    pub fn counts_items(&self) -> bool {
        !self.shows_sizes() && !look().theme.chrome.table
    }
    fn names(&self) -> settings::Names {
        if self.find.projects { self.project_list.names } else { self.opts.names }
    }
    /// How wide a column is where its edge is taken. Zero is that of the names.
    fn width_of(&self, field: usize) -> f32 {
        if field == 0 {
            return self.named;
        }
        let shown = self.fields.iter().find(|(f, _)| *f == field);
        shown.map_or(0., |&(_, shown)| kept_width(field, shown))
    }
    /// The settings were read again. An edge that is being dragged is not in
    /// them yet, so the columns stay as they are until it is let go.
    pub fn take_view(&mut self, opts: settings::Options, list: &settings::ProjectList) {
        let held = self.held.then(|| self.list_columns().to_vec());
        self.opts = opts;
        self.project_list.clone_from(list);
        if let Some(held) = held {
            let columns = self.list_columns_mut();
            if columns.len() == held.len() {
                columns.copy_from_slice(&held)
            }
        }
    }
    /// The edge of a column is where it ends, and stays below the pointer. No
    /// other column gets wider or narrower: what is after it moves along.
    pub fn resize_column(&mut self, field: usize, width: f32) {
        if !std::mem::replace(&mut self.held, true) {
            self.name = Some(self.named);
            // Those that follow the room stay as they are from now on.
            for at in 0..if self.find.projects { self.project_list.columns.len() } else { 0 } {
                let column = self.project_list.columns[at];
                if column.width == 0. && self.fields.iter().any(|(f, _)| *f == column.field) {
                    self.project_list.columns[at].width = self.width_of(column.field)
                }
            }
        }
        // Keep a column dragged to its limit at the limit as the filter changes.
        let kept = if field == CHANGES && width.floor() <= self.minimum_changes() {
            settings::narrowest(field)
        } else {
            width.clamp(settings::narrowest(field), 600.).floor()
        };
        if field == 0 {
            self.name = Some(width.clamp(NAME_LEAST, name_most(self.room())).floor())
        } else if let Some(c) = self.list_columns_mut().iter_mut().find(|c| c.field == field) {
            c.width = kept
        } else {
            self.place = Some(kept)
        }
        self.fit(self.width)
    }
    /// What to remember of the names, if an edge was moved.
    pub fn let_go_of_column(&mut self) -> Option<settings::Names> {
        if !std::mem::take(&mut self.held) {
            return None;
        }
        let (room, name) = (self.room(), self.named);
        let columns: f32 = self.fields.iter().map(|(_, w)| w).sum();
        let over = name + columns > room + 0.5;
        let usual = name_room(room);
        let own = name < usual - 0.5 || over && name > usual + 0.5;
        let names = settings::Names {
            least: if own { name } else { 0. },
            room: if own { room } else { 0. },
            rest: (room - name - columns).max(0.),
        };
        if self.find.projects {
            self.project_list.names = names
        } else {
            self.opts.names = names
        }
        self.name = None;
        self.fit(self.width);
        // Nothing is left to hold a list that got shorter where it was.
        let most = px(self.whole - self.room());
        let x = self.sideways.offset().x.clamp(-most, px(0.));
        self.sideways.set_offset(point(x, px(0.)));
        Some(names)
    }
    fn minimum_changes(&self) -> f32 {
        self.changes.minimum + ending(look().theme.chrome.table, false)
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
                .scroll_to_item(self.list_slot(i) / self.columns, ScrollStrategy::Nearest)
        }
        self.fields.clear();
        self.whole = room;
        self.spare = 0.;
        if self.opts.mode != 1 {
            return;
        }
        if self.find.projects {
            self.fields = project_fields(&self.project_list.columns, room, self.minimum_changes())
        } else {
            if self.searching() {
                let width = self.place.unwrap_or(((room - NAME) / 2.).clamp(120., 200.));
                self.fields.push((settings::LOCATION, width))
            }
            let on = self.opts.columns.iter().filter(|c| c.on);
            self.fields.extend(on.map(|c| (c.field, drawn_width(c.field, c.width))))
        }
        let columns: f32 = self.fields.iter().map(|(_, w)| w).sum();
        self.named = self.name.unwrap_or_else(|| name_beside(columns, room, self.names()));
        let mut least = room;
        if self.held {
            // A list that gets shorter would slide away below the pointer.
            least -= f32::from(self.sideways.offset().x)
        }
        self.whole = least.max(self.named + columns);
        self.spare = self.whole - self.named - columns
    }
    /// Whether there is more of the list than shows, to scroll to.
    fn is_wide(&self) -> bool {
        self.whole > self.room() + 0.5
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
        let near = |other: Option<usize>| {
            other.and_then(|j| Some((j, rows.get(j)?))).is_some_and(|(j, next)| {
                chosen && p.is_chosen(n, &next.path) && !p.is_other(j)
                    && (p.find.project_slots.is_none()
                        || self.projects.index.project_group(&e.path)
                            == self.projects.index.project_group(&next.path))
            })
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
        let (name_room, spare) = (p.named, p.spare);
        let indent = (depth as f32 * 16.).min((name_room - 140.).max(0.));
        let show_sizes = p.shows_sizes();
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
        // All that can be deleted from here. A project can be from elsewhere.
        let icon = if chosen || project.is_some() {
            self.noted(icon, e, icon_size, cx)
        } else {
            icon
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
                .when(
                    project.is_some()
                        && part != projects::Part::Place
                        && name_room > 310.
                        && !self.projects.index.shows_groups(),
                    |d| {
                        d.children(self.projects.index.project_group(&e.path).map(|detail| {
                            div()
                                .text_size(px(detail_size))
                                .text_color(soft)
                                .max_w(relative(0.45))
                                .truncate()
                                .child(detail)
                        }))
                    },
                )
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
                settings::LOCATION if part == projects::Part::Title => "".into(),
                1 => platform::date(e.modified, self.settings.dates),
                2 => platform::date(e.created, self.settings.dates),
                3 if e.is_dir && !show_sizes && table => "--".into(),
                3 if e.is_dir && !show_sizes => {
                    items.map_or("–".into(), |n| counts::words(n).into())
                }
                3 if table && e.size == Some(0) && !e.size_estimated => tr("Zero bytes").into(),
                3 => platform::size_text(e.size, e.size_estimated),
                4 if project.is_some() => part.kind().into(),
                4 => SharedString::from(platform::kind(e)),
                5 => platform::date(e.accessed, self.settings.dates),
                6 if e.opens == 0 => "–".into(),
                6 => e.opens.to_string().into(),
                _ => location(e, self.panes[i].path()).into(),
            };
            let ends = field == 3 || field == 6;
            let content = match field {
                BRANCH => self.branch_cell(&e.path, part, soft),
                CHANGES => {
                    let chosen = (shade == Shade::Chosen).then_some(soft);
                    let room = width - ending(table, false);
                    self.changes_cell(&e.path, part, chosen, self.panes[i].changes.numbers(j, room))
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
            .when_some(self.vanish.left_of(&e.path), |d, left| d.opacity(left))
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
            .when(list, |d| d.child(div().w(px(spare)).flex_shrink_0()))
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
    pub fn body(&mut self, i: usize, w: &Window, cx: &mut Cx) -> Div {
        if let Some(tips) = self.search_tips(i, w, cx) {
            return tips;
        }
        if self.choosing_filter(i) {
            return self.filter_choices(i, w, cx);
        }
        let p = &self.panes[i];
        let columns = p.opts.mode == 2 && p.shows_columns();
        let columns = columns.then(|| self.columns_view(i, cx));
        let p = &self.panes[i];
        let project_slots = p.find.project_slots.clone();
        let empty = match &project_slots {
            Some(slots) => slots.is_empty(),
            None => p.rows.is_empty(),
        };
        let content = match p.opts.mode {
            _ if let Some(columns) = columns => columns,
            _ if empty => {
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
                let item_count = match &project_slots {
                    Some(slots) => slots.len(),
                    None => n.div_ceil(cols),
                };
                let margin = if mode == 0 {
                    p.grid.margin
                } else {
                    list_margin()
                };
                let slots = project_slots;
                let rows = uniform_list(
                    ("files", i),
                    item_count,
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
                                if let Some(slots) = &slots {
                                    return match slots.get(r) {
                                        Some(projects::ProjectListItem::Group {
                                            name,
                                            count,
                                            collapsed,
                                            position,
                                        }) => app
                                            .project_group_row(
                                                i,
                                                r,
                                                name.clone(),
                                                *count,
                                                *collapsed,
                                                *position,
                                                cx,
                                            )
                                            .into_any_element(),
                                        Some(projects::ProjectListItem::Row(j)) if *j < n => {
                                            app.line(i, 0, *j, &dir_git, cx).into_any_element()
                                        }
                                        _ => div().into_any_element(),
                                    };
                                }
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
                if mode == 1 {
                    self.scrolled_both(i, rows, item_count, cx)
                } else {
                    self.scrolled(("files-bar", i), rows, &p.scroll, cx)
                }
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
            // Below files they are part of the list, and scroll with it.
            .when(p.opts.mode == 1 && p.error.is_none() && empty, |d| {
                d.children(self.empty_stripes(0))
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
            .children(self.search_bar(i, w, cx))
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

    fn columns(pane: &Pane) -> f32 {
        pane.fields.iter().map(|(_, w)| *w).sum()
    }
    #[::core::prelude::v1::test]
    fn the_name_keeps_its_room_and_the_rest_is_scrolled_to() {
        for query in ["", "file"] {
            let mut pane = Pane::new(PathBuf::new());
            pane.opts.mode = 1;
            pane.query = query.into();
            for width in (160..1600).step_by(10) {
                pane.fit(width as f32);
                let on = pane.opts.columns.iter().filter(|c| c.on).count();
                assert_eq!(pane.fields.len(), on + usize::from(!query.is_empty()));
                let name = pane.named;
                assert!(name >= name_room(pane.room()) - 0.01, "{width}");
                // Nothing to scroll to while all of it fits.
                assert_eq!(pane.is_wide(), name_room(pane.room()) + columns(&pane) > pane.room());
            }
        }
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
    fn all_columns_of_projects_are_there_however_narrow() {
        const LOCATION: usize = settings::LOCATION;
        for width in (240..1600).step_by(10) {
            let pane = projects(width as f32);
            assert_eq!(shown(&pane), [BRANCH, CHANGES, LOCATION, 1, 3, 4], "{width}");
            assert!(pane.named >= name_room(pane.room()) - 0.01, "{width}");
        }
        let mut pane = projects(480.);
        settings::move_column(&mut pane.project_list.columns, LOCATION, 0);
        settings::move_column(&mut pane.project_list.columns, CHANGES, 0);
        pane.fit(480.);
        assert_eq!(shown(&pane), [CHANGES, LOCATION, BRANCH, 1, 3, 4]);
    }
    /// Where each column is seen to end, the names first.
    fn ends(pane: &Pane) -> Vec<f32> {
        let mut x = f32::from(pane.sideways.offset().x);
        let widths = std::iter::once(pane.named).chain(pane.fields.iter().map(|(_, w)| *w));
        widths
            .map(|w| {
                x += w;
                x
            })
            .collect()
    }
    fn close(a: &[f32], b: &[f32], by: f32) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
    }
    #[::core::prelude::v1::test]
    fn the_minimum_changes_width_tracks_the_current_rows() {
        let mut pane = projects(1240.);
        pane.changes.minimum = 73.;
        pane.resize_column(CHANGES, pane.minimum_changes());
        pane.let_go_of_column();
        assert_eq!(pane.width_of(CHANGES), pane.minimum_changes());
        pane.changes.minimum = 10.;
        pane.fit(1240.);
        assert_eq!(pane.width_of(CHANGES), pane.minimum_changes());
        assert!(pane.width_of(CHANGES) < 30.);
        pane.changes.minimum = 73.;
        pane.fit(1240.);
        assert_eq!(pane.width_of(CHANGES), pane.minimum_changes());
    }
    fn folder(width: f32) -> Pane {
        let mut pane = Pane::new(PathBuf::new());
        pane.opts.mode = 1;
        for c in &mut pane.opts.columns {
            c.on = true
        }
        pane.fit(width);
        pane
    }
    #[::core::prelude::v1::test]
    fn an_edge_takes_its_column_along_and_no_other() {
        let mut found = folder(871.);
        found.query = "file".into();
        found.fit(871.);
        // Some need more room than there is, some don't.
        for mut pane in [projects(871.), projects(1240.), projects(1600.), projects(560.), folder(871.), folder(1500.), found] {
            for n in 0..=pane.fields.len() {
                let field = if n == 0 { 0 } else { pane.fields[n - 1].0 };
                let (from, width, before) = (ends(&pane), pane.width_of(field), pane.fields.clone());
                let (named, room) = (pane.named, pane.room());
                let (least, most) = match field {
                    0 => (NAME_LEAST, name_most(room)),
                    CHANGES => (pane.minimum_changes(), 600.),
                    _ => (settings::narrowest(field), 600.),
                };
                for x in [-10., -25., -60., -20., 30., 90., 200., 15., -40., 25., -35.] {
                    let x = f32::clamp(x, least - width, most - width);
                    pane.resize_column(field, width + x);
                    pane.fit(pane.width);
                    let now = ends(&pane);
                    assert!(close(&now[..n], &from[..n], 0.1), "{field} {x}");
                    // What is after it moves as far, below the pointer.
                    let moved: Vec<_> = from[n..].iter().map(|at| at + x).collect();
                    assert!(close(&now[n..], &moved, 1.1), "{field} {x} {now:?} {from:?}");
                    let others = pane.fields.iter().zip(&before).all(|(a, b)| a.0 == field || a == b);
                    assert!(others && (field == 0 || pane.named == named), "{field} {x}");
                    assert!(pane.spare >= -0.1 && pane.named >= NAME_LEAST);
                }
                // Letting go changes nothing.
                let (fields, named) = (pane.fields.clone(), pane.named);
                pane.let_go_of_column().unwrap();
                assert_eq!(pane.fields, fields);
                assert!((pane.named - named).abs() < 0.1, "{field} {} {named}", pane.named);
            }
        }
    }
    #[::core::prelude::v1::test]
    fn what_was_dragged_is_the_same_later_and_follows_the_window() {
        for (field, by) in [(0, -60.), (0, 200.), (BRANCH, -50.), (CHANGES, 90.), (4, 300.), (0, -400.)] {
            let mut pane = projects(1240.);
            let width = pane.width_of(field);
            pane.resize_column(field, width + by);
            pane.let_go_of_column();
            let mut again = projects(1240.);
            again.project_list = pane.project_list.clone();
            again.fit(1240.);
            assert_eq!((&again.fields, again.named), (&pane.fields, pane.named));
            // Nothing jumps while the window gets another size.
            let mut last = pane.named;
            for width in (300..1240).rev().chain(300..2000) {
                pane.fit(width as f32);
                assert_eq!(pane.fields, again.fields);
                let jump = (pane.named - last).abs();
                assert!(jump <= 1.3 || width == 300, "{field} {width} {jump}");
                last = pane.named
            }
            pane.fit(1240.);
            assert_eq!(pane.named, again.named);
        }
        let mut pane = projects(1240.);
        assert_eq!(pane.let_go_of_column(), None);
    }
    #[::core::prelude::v1::test]
    fn reading_again_does_not_undo_a_drag() {
        let mut pane = projects(871.);
        let saved = pane.project_list.clone();
        pane.resize_column(CHANGES, 212.);
        let held = pane.fields.clone();
        let opts = pane.opts;
        pane.take_view(opts, &saved);
        pane.fit(871.);
        assert_eq!(pane.fields, held);
        pane.let_go_of_column();
        pane.take_view(opts, &saved);
        assert!(pane.project_list == saved);
    }
    #[::core::prelude::v1::test]
    fn a_column_of_projects_has_the_width_it_was_given() {
        let mut pane = projects(1000.);
        let width = |pane: &Pane, field| {
            let found = pane.fields.iter().find(|(f, _)| *f == field);
            found.map(|(_, width)| *width)
        };
        pane.resize_column(BRANCH, 5000.);
        assert_eq!(width(&pane, BRANCH), Some(600.));
        pane.resize_column(BRANCH, 260.);
        pane.let_go_of_column();
        for room in [1000., 1400., 700., 420.] {
            pane.fit(room);
            assert_eq!(width(&pane, BRANCH), Some(260.), "{room}");
        }
        let pane = projects(560.);
        assert_eq!(width(&pane, 3), Some(80.));
    }
}
