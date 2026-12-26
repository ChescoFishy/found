//! The files of a pane: as a list, as icons or as columns. Every row and cell
//! has its place by its number alone, so 10,000 files cost what ten do.
use super::*;
use settings::{Column, FIELDS};
use theme::{GridMark, Mark, look};
use view::*;

/// How something chosen stands out: where the keyboard is, or elsewhere.
#[derive(Clone, Copy, PartialEq)]
enum Shade {
    Plain,
    Chosen,
    Idle,
}
/// Measures of the icon view, for one width and one icon size.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Grid {
    pub columns: usize,
    pub slot: f32,
    pub width: f32,
    pub height: f32,
    pub gap: f32,
    pub margin: f32,
}
/// Above the picture, below it, and below the name.
const ABOVE: f32 = 8.;
const BETWEEN: f32 = 7.;
const BELOW: f32 = 8.;
impl Grid {
    pub fn new(side: f32, room: f32) -> Self {
        let g = &look().theme.grid;
        let width = (side + g.padding).max(g.narrowest);
        let inside = (room - g.margin * 2.).max(width);
        let columns = ((inside / (width + 4.)) as usize).max(1);
        Self {
            columns,
            slot: inside / columns as f32,
            width,
            height: side + ABOVE + BETWEEN + 2. * line(g.size) + BELOW,
            gap: g.gap,
            margin: g.margin,
        }
    }
    /// The items a rectangle touches, given from the top left of the first.
    fn inside(&self, [left, top, right, bottom]: [f32; 4], count: usize) -> Vec<usize> {
        let first = ((top - self.margin) / (self.height + self.gap)).max(0.) as usize;
        let mut hit = vec![];
        for row in first.. {
            let y = self.margin + row as f32 * (self.height + self.gap);
            if y > bottom || row * self.columns >= count {
                break;
            }
            if y + self.height < top {
                continue;
            }
            for column in 0..self.columns {
                let i = row * self.columns + column;
                let x = self.margin + (column as f32 + 0.5) * self.slot - self.width / 2.;
                if i < count && x < right && x + self.width > left {
                    hit.push(i)
                }
            }
        }
        hit
    }
}
fn line(size: f32) -> f32 {
    (size * 1.25).round()
}
/// A rectangle being drawn around files, from where the button went down.
#[derive(Clone)]
pub struct Marquee {
    pane: usize,
    /// In the contents of the list, so it stays with the files while scrolling.
    from: Point<Pixels>,
    to: Point<Pixels>,
    before: HashSet<PathBuf>,
}
/// Room for the sort mark and the chevron.
pub const COMPACT: f32 = 600.;

impl Pane {
    /// Settle what depends on the width. Called before every drawing.
    pub fn fit(&mut self, width: f32) {
        self.width = width;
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
        self.fields.clear();
        if self.opts.mode != 1 {
            return;
        }
        let searching = !self.query.is_empty();
        let mut left = room - 60. - 140.;
        if searching {
            self.fields.push((5, 200f32.min(left / 2.)));
            left -= 200f32.min(left / 2.)
        }
        if room < COMPACT {
            // As in a phone: only what tells two versions apart.
            if room > 300. && !searching {
                self.fields.push((1, 74.))
            }
            return;
        }
        for Column { field, width, on } in self.opts.columns {
            let least = [0., 340., 720., 300., 600.][field] + if searching { 160. } else { 0. };
            if on && room >= least && left >= width {
                left -= width;
                self.fields.push((field, width))
            }
        }
    }
    /// Inside the margins of the sheet.
    pub fn room(&self) -> f32 {
        self.width - 2. * look().theme.margin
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
    fn title(&self, e: &Entry, shade: Shade) -> StyledText {
        let t = look();
        let full = name(&e.path);
        let ext = if e.is_folder() || !platform::can_hide_extension(&full) {
            0
        } else {
            platform::extension(&full).len() + 1
        };
        if ext > 0 && self.settings.hide_extensions {
            return StyledText::new(full[..full.len() - ext].to_owned());
        }
        let soft = match shade {
            Shade::Chosen => t.chosen_soft,
            _ => t.soft,
        };
        let range = full.len() - ext..full.len();
        let dim = HighlightStyle {
            color: Some(soft.into()),
            ..Default::default()
        };
        StyledText::new(full).with_highlights((ext > 0).then_some((range, dim)))
    }
    fn dots(&mut self, e: &Entry, on: Rgba, cx: &mut Cx) -> Option<Div> {
        let colors = self.tags_of(e, cx);
        (!colors.is_empty()).then(|| {
            row()
                .flex_shrink_0()
                .children(colors.into_iter().enumerate().map(|(i, color)| {
                    div()
                        .size(px(8.))
                        .when(i > 0, |d| d.ml(px(-2.)))
                        .rounded_full()
                        .border(px(0.75))
                        .border_color(on)
                        .bg(rgb(platform::tags::COLORS[color]))
                }))
        })
    }
    /// The colors of its Finder tags. They are read once per version of a file.
    fn tags_of(&mut self, e: &Entry, cx: &mut Cx) -> Vec<usize> {
        let stamp = e.changed;
        if let Some((time, colors)) = self.tags.get(&e.path)
            && *time == stamp
        {
            return colors.clone();
        }
        if self.tags.len() > 8192 {
            self.tags.clear()
        }
        // What was there stays until the new ones are read, or dots would blink.
        let old = self.tags.get(&e.path).map(|(_, c)| c.clone());
        let shown = old.unwrap_or_default();
        self.tags.insert(e.path.clone(), (stamp, shown.clone()));
        let key = e.path.clone();
        let task = cx.background_executor().spawn(async move {
            let colors: Vec<_> = platform::tags::read(&key)
                .unwrap_or_default()
                .iter()
                .map(|s| platform::tags::index(s))
                .filter(|i| *i > 0)
                .take(3)
                .collect();
            (key, colors)
        });
        cx.spawn(async move |this, cx| {
            let (key, colors) = task.await;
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
    fn line(&mut self, i: usize, n: usize, j: usize, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let p = &self.panes[i];
        let rows = p.rows_at(n);
        let e = &rows[j];
        let list = p.opts.mode == 1;
        let chosen = p.is_chosen(n, &e.path);
        let near = |j: Option<usize>| {
            j.and_then(|j| rows.get(j))
                .is_some_and(|e| p.is_chosen(n, &e.path))
        };
        let joins = [near(j.checked_sub(1)), near(Some(j + 1))];
        let shade = match self.shade(i, chosen) {
            // The way here, not what the keyboard is on.
            Shade::Chosen if n < p.before.len() => Shade::Idle,
            shade => shade,
        };
        let ink = if shade == Shade::Chosen {
            t.chosen
        } else {
            t.ink
        };
        let depth = if list && p.query.is_empty() {
            e.path
                .strip_prefix(p.path())
                .map_or(0, |path| path.components().count().saturating_sub(1))
        } else {
            0
        };
        let open = p.expanded.contains(&e.path);
        let folder = e.is_folder();
        let nested = list && p.query.is_empty();
        let faint = e.is_hidden || self.cut.contains(&e.path);
        let fields = if list { p.fields.clone() } else { vec![] };
        let compact = p.room() < COMPACT;
        let sizes = p.sizes;
        let renaming = n == p.before.len() && self.renaming(i, &e.path);
        let height = theme::row_height(self.settings.density);
        let mark = t.theme.list.mark;
        let fill = match shade {
            Shade::Plain => None,
            Shade::Chosen => Some((t.selection, t.mark)),
            Shade::Idle => Some((t.idle, t.idle)),
        };
        let back = t.stripe.filter(|_| list && j % 2 == 1);
        let soft = if shade == Shade::Chosen {
            t.chosen_soft
        } else {
            t.soft
        };
        let icon = self.picture(e, t.theme.list.icon, cx);
        let dots = self.dots(
            e,
            fill.map_or(t.list, |(fill, _)| theme::over(fill, t.list)),
            cx,
        );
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
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis_middle()
                        .child(self.title(e, shade)),
                )
                .children(dots)
                .into_any_element()
        };
        let name_part = row()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(7.))
            .pr(px(8.))
            .font_family(t.theme.family)
            .font_weight(t.weight(folder))
            .text_size(px(t.theme.name_size))
            .when(faint, |d| d.opacity(0.45))
            .child(icon)
            .child(field);
        let details = fields.into_iter().map(|(field, width)| {
            let text: SharedString = match field {
                1 if compact => platform::date(e.modified, 4),
                1 => platform::date(e.modified, self.settings.dates),
                2 => platform::date(e.created, self.settings.dates),
                3 if e.is_dir && !sizes => "–".into(),
                3 => platform::bytes(e.size).into(),
                4 => SharedString::from(platform::kind(e)),
                _ => location(e, self.panes[i].path()).into(),
            };
            div()
                .w(px(width))
                .flex_shrink_0()
                .pr(px(10.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_family(t.theme.details)
                .text_size(px(t.theme.detail_size))
                .text_color(soft)
                .when(field == 3 || compact, |d| d.text_right())
                .child(text)
        });
        let cell = row()
            .relative()
            .w_full()
            .h(px(height))
            .px(px(if list { 14. } else { 16. }))
            .text_color(ink)
            .when_some(back, |d, stripe| d.bg(stripe))
            .when(t.theme.list.lines && list, |d| {
                d.border_b_1().border_color(t.line)
            })
            .when_some(fill, |d, (fill, line)| {
                d.child(theme::plate(
                    mark,
                    t.theme.list.gap,
                    fill,
                    Some(line),
                    joins,
                ))
            })
            .when(nested, |d| {
                let chevron = if !folder {
                    div().w(px(14.)).flex_shrink_0().into_any_element()
                } else {
                    symbol_in(
                        14.,
                        if open {
                            "chevron.down"
                        } else {
                            "chevron.right"
                        },
                        9.,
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
                d.child(div().w(px(depth as f32 * 16.)).flex_shrink_0())
                    .child(chevron)
            })
            .child(name_part)
            .children(details)
            .when(!list && folder, |d| {
                d.child(symbol("chevron.right", 9., soft))
            });
        let cell = cell
            .id(("line", (n << 32) + j))
            .when(nested && folder, |d| d.aria_expanded(open));
        self.behave(cell, i, n, j, e, chosen, cx)
    }
    fn icon_cell(&mut self, i: usize, j: usize, cx: &mut Cx) -> Div {
        let t = look();
        let p = &self.panes[i];
        let rows = p.rows.clone();
        let e = &rows[j];
        let g = p.grid;
        let side = p.opts.size;
        let chosen = p.selected.contains(&e.path);
        let shade = self.shade(i, chosen);
        let renaming = self.renaming(i, &e.path);
        let faint = e.is_hidden || self.cut.contains(&e.path);
        let soft = |alpha| Rgba {
            a: alpha,
            ..t.accent
        };
        let bare = t.card.unwrap_or(rgba(0));
        let (mut back, mut label) = match shade {
            Shade::Plain => (bare, rgba(0)),
            Shade::Chosen => (soft(0.18), t.selection),
            Shade::Idle => (t.pressed, t.idle),
        };
        let mut ring = (if t.card.is_some() { 1. } else { 0. }, t.line);
        match t.theme.grid.mark {
            GridMark::Plate => {
                if shade == Shade::Chosen
                    && let Mark::Outline { width, .. } = t.theme.list.mark
                {
                    ring = (width, t.mark)
                }
            }
            GridMark::Cell => {
                if shade != Shade::Plain {
                    (back, label) = (label, rgba(0))
                }
                if shade == Shade::Chosen {
                    ring.1 = t.mark
                }
            }
            GridMark::Ring(width) => match shade {
                Shade::Plain => {}
                Shade::Chosen => (back, ring) = (bare, (width, t.mark)),
                Shade::Idle => (back, ring) = (bare, (width, t.idle)),
            },
        }
        let whole = t.theme.grid.mark == GridMark::Cell;
        let ink = if shade == Shade::Chosen {
            t.chosen
        } else {
            t.ink
        };
        let picture = self.picture(e, side, cx);
        let dots = self.dots(e, t.list, cx);
        let plate = div()
            .absolute()
            .when_else(
                whole,
                |d| d.inset_0(),
                |d| {
                    d.left(px((g.width - side) / 2. - 7.))
                        .top(px(ABOVE - 6.))
                        .w(px(side + 14.))
                        .h(px(side + 10.))
                },
            )
            .rounded(px(t.theme.grid.corner))
            .bg(back)
            .border(px(ring.0))
            .border_color(ring.1)
            .when(shade == Shade::Plain, |d| {
                d.group_hover("cell", |s| s.bg(t.hover))
            });
        let size = t.theme.grid.size;
        let words = if renaming {
            div().w_full().child(field(&self.input)).into_any_element()
        } else {
            row()
                .max_w_full()
                .justify_center()
                .items_start()
                .gap(px(4.))
                .children(dots.map(|d| d.pt(px((line(size) - 8.) / 2.))))
                .child(
                    div()
                        .min_w_0()
                        .px(px(5.))
                        .py(px(1.))
                        .rounded(px(t.theme.grid.label_corner))
                        .bg(label)
                        .text_center()
                        .overflow_hidden()
                        .line_clamp(2)
                        .text_ellipsis_middle()
                        .child(self.title(e, shade)),
                )
                .into_any_element()
        };
        let detail = if e.is_dir {
            platform::kind(e).to_string()
        } else {
            format!("{} · {}", platform::kind(e), platform::bytes(e.size))
        };
        let cell = col()
            .id(("cell", j))
            .group("cell")
            .relative()
            .w(px(g.width))
            .h(px(g.height))
            .items_center()
            .child(plate)
            .child(
                div()
                    .relative()
                    .mt(px(ABOVE))
                    .when(faint, |d| d.opacity(0.45))
                    .child(picture),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .justify_center()
                    .mt(px(BETWEEN - 1.))
                    .font_family(t.theme.family)
                    .font_weight(t.weight(e.is_folder()))
                    .text_size(px(size))
                    .line_height(px(line(size)))
                    .text_color(ink)
                    .when(faint, |d| d.opacity(0.45))
                    .child(words),
            )
            .when(!renaming, |d| {
                d.tooltip(tip(format!("{}\n{detail}", name(&e.path))))
            });
        div()
            .w(px(g.slot))
            .flex()
            .flex_shrink_0()
            .justify_center()
            .child(self.behave(cell, i, p_active(&self.panes[i]), j, e, chosen, cx))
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
            .aria_label(name(&e.path))
            .aria_selected(chosen)
            .aria_position_in_set(j + 1)
            .aria_size_of_set(p.rows_at(n).len());
        if active && self.renaming(i, &path) {
            // Clicks in the name being edited belong to the text.
            return cell.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        }
        let drag = if chosen && active && p.selected.len() > 1 {
            p.picked.drag.clone()
        } else {
            drag::Drag(Arc::new(vec![(path.clone(), e.is_dir)]))
        };
        let cell = drag::source(cell, drag);
        let cell = if folder {
            drag::target(cell, path.clone(), cx)
        } else {
            cell
        };
        let middle = path.clone();
        cell.when(folder, |d| {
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
                app.current().enter(n);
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
                app.current().enter(n);
                let m = event.modifiers;
                if event.click_count == 2 && !m.shift {
                    app.current().pick();
                    app.open(m.platform, cx)
                } else if !chosen || !active || m.platform || m.shift {
                    app.current().select(j, m);
                    app.follow(cx)
                }
                cx.notify()
            }),
        )
        // Several could be about to be dragged: only letting go picks one.
        .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
            if chosen && !e.modifiers().modified() && app.pane().selected.len() > 1 {
                app.current().select(j, Modifiers::default());
                app.follow(cx);
                cx.notify()
            }
        }))
    }
    fn header(&self, i: usize, cx: &mut Cx) -> Stateful<Div> {
        let p = &self.panes[i];
        let t = look();
        let titles = std::iter::once((0, 0.)).chain(p.fields.iter().copied());
        let compact = p.room() < COMPACT;
        let cells: Vec<_> = titles
            .map(|(field, width)| {
                let sorted = p.opts.sort.0 == field;
                let up = p.opts.sort.1;
                let title = tr(match field {
                    5 => "Location",
                    1 if compact => "Modified",
                    field => FIELDS[field],
                });
                let at = p.opts.columns.iter().position(|c| c.field == field);
                row()
                    .id(("header", field))
                    .role(Role::ColumnHeader)
                    .aria_label(title.clone())
                    .relative()
                    .h_full()
                    .gap(px(4.))
                    .when_else(
                        field == 0,
                        |d| d.flex_1().min_w_0().pl(px(4.)),
                        |d| d.w(px(width)).flex_shrink_0().pr(px(10.)),
                    )
                    .when(field == 3 || compact && field != 0, |d| d.justify_end())
                    .child(div().truncate().child(title))
                    .when(sorted, |d| {
                        d.text_color(t.ink).child(symbol(
                            if up { "chevron.up" } else { "chevron.down" },
                            8.,
                            t.soft,
                        ))
                    })
                    .when(field < 5, |d| {
                        d.on_click(cx.listener(move |app, _, w, cx| {
                            app.activate(i, cx);
                            app.run(FIELDS[field], w, cx)
                        }))
                    })
                    .when_some(at.filter(|_| !compact), |d, at| {
                        d.on_drag(ColumnDrag(at), |d, _, _, cx| cx.new(|_| d.clone()))
                            .drag_over::<ColumnDrag>(move |s, _, _, _| {
                                s.border_l_2().border_color(t.accent)
                            })
                            .on_drop(cx.listener(move |app, from: &ColumnDrag, _, cx| {
                                let from = from.0;
                                app.change_view(cx, |o| {
                                    let end = if from < at { at } else { from };
                                    let start = from.min(at);
                                    if from < at {
                                        o.columns[start..=end].rotate_left(1)
                                    } else {
                                        o.columns[start..=end].rotate_right(1)
                                    }
                                })
                            }))
                            .child(
                                div()
                                    .id("edge")
                                    .absolute()
                                    .left(px(-6.))
                                    .top_0()
                                    .bottom_0()
                                    .w(px(9.))
                                    .cursor_ew_resize()
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(3.))
                                            .top(px(7.))
                                            .bottom(px(7.))
                                            .w(px(1.))
                                            .bg(t.line),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            app.activate(i, cx);
                                            app.grab = Some(Grab::Column(
                                                at,
                                                f32::from(e.position.x),
                                                width,
                                            ))
                                        }),
                                    ),
                            )
                    })
            })
            .collect();
        row()
            .id("headers")
            .h(px(27.))
            .flex_shrink_0()
            .pl(px(28.))
            .pr(px(14.))
            .border_b_1()
            .border_color(t.line)
            .text_size(px(11.))
            .font_family(t.theme.details)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.soft)
            .children(cells)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.activate(i, cx);
                    let mut m = context::Choices::default();
                    let mut columns = app.pane().opts.columns;
                    columns.sort_by_key(|c| c.field);
                    for c in columns {
                        let title = tr(FIELDS[c.field]);
                        m.line(title, true, Some(c.on), None, move |app, _, cx| {
                            app.change_view(cx, |o| o.toggle(c.field))
                        });
                    }
                    m.open(w, cx)
                }),
            )
    }
    /// What a pane shows, without its bar.
    pub fn body(&self, i: usize, cx: &mut Cx) -> Div {
        let p = &self.panes[i];
        let content = match p.opts.mode {
            2 if p.shows_columns() => self.columns_view(i, cx),
            _ if p.rows.is_empty() => self.notice(i, p.error, p.loading, cx),
            mode => {
                let cols = p.columns;
                let n = p.rows.len();
                let margin = if mode == 0 { p.grid.margin } else { 4. };
                let rows = uniform_list(
                    ("files", i),
                    n.div_ceil(cols),
                    cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                        // The files can change between laying out and drawing.
                        let n = app.panes.get(i).map_or(0, |p| p.rows.len());
                        range
                            .map(|r| {
                                if mode != 0 {
                                    return if r < n {
                                        app.line(i, 0, r, cx).into_any_element()
                                    } else {
                                        div().into_any_element()
                                    };
                                }
                                let g = app.panes[i].grid;
                                row()
                                    .w_full()
                                    .px(px(g.margin))
                                    .pb(px(g.gap))
                                    .children(
                                        (r * cols..((r + 1) * cols).min(n))
                                            .map(|j| app.icon_cell(i, j, cx)),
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
            .child(content)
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
            .when(p.opts.mode == 1 && p.error.is_none(), |d| {
                d.child(self.header(i, cx))
            })
            .child(place)
    }
    /// Why there is nothing to see, and what can be done about it.
    pub fn notice(&self, i: usize, error: Option<i32>, loading: bool, cx: &mut Cx) -> Div {
        let t = look();
        let searching = !self.panes[i].query.is_empty();
        let (icon, title, detail, privacy) = match error {
            // Reading takes no time worth a word, except for a search.
            None if loading => (
                "",
                tr(if searching { "Searching…" } else { "" }),
                String::new(),
                false,
            ),
            None if searching => (
                "magnifyingglass",
                locale::trf("No results for “%@”", &[&self.panes[i].query]),
                String::new(),
                false,
            ),
            None => ("folder", tr("This folder is empty"), String::new(), false),
            Some(libc::EPERM) => (
                "lock",
                tr("Found can’t open this folder yet"),
                tr("Give Found Full Disk Access in Privacy & Security, then try again."),
                true,
            ),
            Some(libc::EACCES) => (
                "lock",
                tr("You don’t have permission to open this folder"),
                tr("Its owner can change that with Get Info in Finder."),
                false,
            ),
            Some(code) => (
                "exclamationmark.triangle",
                tr("This folder can’t be opened"),
                platform::error(code),
                false,
            ),
        };
        col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .px(px(24.))
            .text_center()
            .when(!icon.is_empty(), |d| d.child(symbol(icon, 38., t.faint)))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.soft)
                    .child(title),
            )
            .when(!detail.is_empty(), |d| {
                d.child(
                    div()
                        .max_w(px(320.))
                        .text_size(px(12.))
                        .text_color(t.soft)
                        .child(detail),
                )
            })
            .when(privacy, |d| {
                d.child(button(tr("Open Privacy Settings…"), "Privacy Settings", cx).mt(px(6.)))
            })
    }
    /// A list with a scroll bar that shows while the pointer is over it.
    pub fn scrolled(
        &self,
        id: impl Into<ElementId>,
        list: impl IntoElement,
        scroll: &UniformListScrollHandle,
        cx: &mut Cx,
    ) -> Div {
        let t = look();
        let same = |other: &UniformListScrollHandle| std::rc::Rc::ptr_eq(&other.0, &scroll.0);
        let held = matches!(&self.grab, Some(Grab::Scroll(other, _)) if same(other));
        let handle = scroll.clone();
        let thumb = thumb(scroll).map(|(top, length)| {
            div()
                .id(id)
                .absolute()
                .right_0()
                .top(px(top))
                .h(px(length))
                .w(px(12.))
                .child(
                    div()
                        .absolute()
                        .right(px(2.))
                        .w(px(if held { 9. } else { 7. }))
                        .h_full()
                        .rounded_full()
                        .bg(t.faint)
                        .when(!held, |d| {
                            d.invisible().group_hover("scrolled", |s| s.visible())
                        }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let above = handle.0.borrow().base_handle.bounds().top();
                        let from = f32::from(e.position.y - above) - top;
                        app.grab = Some(Grab::Scroll(handle.clone(), from));
                        cx.notify()
                    }),
                )
        });
        div()
            .group("scrolled")
            .relative()
            .size_full()
            .child(list)
            .children(thumb)
    }
    fn start_marquee(&mut self, i: usize, e: &MouseDownEvent, cx: &mut Cx) {
        let p = &mut self.panes[i];
        let adds = e.modifiers.platform || e.modifiers.shift;
        if !adds {
            p.selected.clear()
        }
        if p.opts.mode != 2 {
            let from = p.within(e.position);
            let before = (*p.selected).clone();
            self.grab = Some(Grab::Marquee(Box::new(Marquee {
                pane: i,
                from,
                to: from,
                before,
            })))
        }
        self.follow(cx);
        cx.notify()
    }
    /// The pointer moved: select what the rectangle now touches.
    pub fn sweep(&mut self, m: &mut Marquee, at: Point<Pixels>) {
        let density = self.settings.density;
        let Some(p) = self.panes.get_mut(m.pane) else {
            return;
        };
        let handle = p.scroll.0.borrow().base_handle.clone();
        let bounds = handle.bounds();
        // Past an edge the files come along.
        let over = (at.y - bounds.bottom()).max(px(0.)) + (at.y - bounds.top()).min(px(0.));
        if over != px(0.) {
            let mut offset = handle.offset();
            offset.y = (offset.y - over / 3.).clamp(-handle.max_offset().y, px(0.));
            handle.set_offset(offset)
        }
        m.to = p.within(at);
        let [left, right] = [m.from.x.min(m.to.x), m.from.x.max(m.to.x)].map(f32::from);
        let [top, bottom] = [m.from.y.min(m.to.y), m.from.y.max(m.to.y)].map(f32::from);
        let hit = if p.opts.mode == 0 {
            p.grid.inside([left, top, right, bottom], p.rows.len())
        } else {
            let height = theme::row_height(density);
            let first = ((top - 4.) / height).max(0.) as usize;
            let end = ((((bottom - 4.) / height).max(0.)) as usize + 1).min(p.rows.len());
            (first.min(end)..end).collect()
        };
        let mut next = m.before.clone();
        next.extend(
            hit.iter()
                .filter_map(|j| Some(p.rows.get(*j)?.path.clone())),
        );
        if next != *p.selected {
            p.cursor = hit.last().copied();
            p.anchor = hit.first().copied();
            p.selected = next.into()
        }
    }
    fn outline(&self, i: usize) -> Option<Div> {
        let Some(Grab::Marquee(m)) = self.grab.as_ref() else {
            return None;
        };
        if m.pane != i || m.from == m.to {
            return None;
        }
        let t = look();
        let offset = self.panes[i].scroll.0.borrow().base_handle.offset();
        let fill = Rgba {
            a: 0.12,
            ..t.accent
        };
        Some(
            div()
                .absolute()
                .left(m.from.x.min(m.to.x))
                .top(m.from.y.min(m.to.y) + offset.y)
                .w((m.from.x - m.to.x).abs())
                .h((m.from.y - m.to.y).abs())
                .bg(fill)
                .border_1()
                .border_color(Rgba { a: 0.5, ..t.accent }),
        )
    }
    pub fn line_at(&mut self, i: usize, n: usize, j: usize, cx: &mut Cx) -> AnyElement {
        if self.panes.get(i).is_some_and(|p| j < p.rows_at(n).len()) {
            self.line(i, n, j, cx).into_any_element()
        } else {
            div().into_any_element()
        }
    }
}
/// Where the thumb of a list is and how long, or nothing if all of it shows.
fn thumb(scroll: &UniformListScrollHandle) -> Option<(f32, f32)> {
    let state = scroll.0.borrow();
    let shown = f32::from(state.base_handle.bounds().size.height);
    let all = f32::from(state.last_item_size?.contents.height);
    if all <= shown + 1. || shown <= 40. {
        return None;
    }
    let length = (shown * shown / all).max(28.);
    let part = -f32::from(state.base_handle.offset().y) / (all - shown);
    Some((part.clamp(0., 1.) * (shown - length - 4.) + 2., length))
}
pub fn scroll_to(scroll: &UniformListScrollHandle, y: Pixels, from: f32) {
    let Some((_, length)) = thumb(scroll) else {
        return;
    };
    let handle = scroll.0.borrow().base_handle.clone();
    let bounds = handle.bounds();
    let room = f32::from(bounds.size.height) - length - 4.;
    let part = (f32::from(y - bounds.top()) - from - 2.) / room;
    let mut offset = handle.offset();
    offset.y = -handle.max_offset().y * part.clamp(0., 1.);
    handle.set_offset(offset)
}
fn p_active(p: &Pane) -> usize {
    p.before.len()
}
impl Pane {
    /// A place in the window as one in the contents of the list.
    fn within(&self, at: Point<Pixels>) -> Point<Pixels> {
        let state = self.scroll.0.borrow();
        let handle = &state.base_handle;
        at - handle.bounds().origin - point(px(0.), handle.offset().y)
    }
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
#[derive(Clone)]
struct ColumnDrag(usize);
impl Render for ColumnDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = look();
        div().size(px(10.)).rounded_full().bg(t.accent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn a_rectangle_finds_the_icons_it_touches() {
        let g = Grid {
            columns: 3,
            slot: 100.,
            width: 80.,
            height: 90.,
            gap: 10.,
            margin: 10.,
        };
        // Between the first two, then into the second row.
        assert_eq!(g.inside([101., 0., 109., 500.], 8), Vec::<usize>::new());
        assert_eq!(g.inside([101., 0., 130., 20.], 8), [1]);
        assert_eq!(g.inside([0., 105., 310., 120.], 5), [3, 4]);
        assert_eq!(g.inside([0., 0., 310., 1000.], 8).len(), 8);
        assert!(g.inside([0., 900., 310., 1000.], 8).is_empty());
    }
    #[::core::prelude::v1::test]
    fn icons_share_out_the_width() {
        let g = Grid::new(72., 600.);
        assert!(g.columns >= 2);
        assert!((g.slot * g.columns as f32 + 2. * g.margin - 600.).abs() < 0.1);
        assert_eq!(Grid::new(200., 50.).columns, 1);
    }
}
