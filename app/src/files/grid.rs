//! Files as icons: where each goes and how it looks.
use super::*;

/// Measures of the icon view, for one width and one icon size.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Grid {
    pub columns: usize,
    pub side: f32,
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
        // A single large thumbnail must still fit the pane. Reduce margins
        // first, then scale the displayed icon without changing the preference.
        let margin = g.margin.min(((room - side - 14.) / 2.).max(0.));
        let inside = (room - margin * 2.).max(0.);
        let width = (side + g.padding).max(g.narrowest).min(inside);
        let side = side.min((width - 14.).max(1.));
        let columns = ((inside / (width + 4.)) as usize).max(1);
        Self {
            columns,
            side,
            slot: inside / columns as f32,
            width,
            height: side + ABOVE + BETWEEN + 2. * line_of(g.size) + BELOW,
            gap: g.gap,
            margin,
        }
    }
    /// The items a rectangle touches, given from the top left of the first.
    pub(super) fn inside(&self, [left, top, right, bottom]: [f32; 4], count: usize) -> Vec<usize> {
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
fn line_of(size: f32) -> f32 {
    (size * 1.25).round()
}
/// The name if two lines are enough for it, and otherwise its start and its
/// end: that is where dates, numbers and extensions are. Also how wide it is.
fn two_lines(
    text: String,
    width: f32,
    size: f32,
    weight: FontWeight,
    w: &Window,
) -> (SharedString, f32) {
    use std::{
        cell::RefCell,
        hash::{DefaultHasher, Hash, Hasher},
    };
    // The same names are on screen for many frames, and measuring sets them.
    thread_local! {
        static FITTED: RefCell<HashMap<u64, (SharedString, f32)>> = RefCell::default();
    }
    let mut key = DefaultHasher::new();
    let numbers = [width, size, weight.0].map(f32::to_bits);
    (&text, numbers, look().theme.family).hash(&mut key);
    let key = key.finish();
    if let Some(known) = FITTED.with_borrow(|all| all.get(&key).cloned()) {
        return known;
    }
    let (text, wide) = fit_two_lines(text, width, size, weight, w);
    let fitted = (SharedString::from(text), wide);
    FITTED.with_borrow_mut(|all| {
        if all.len() > 4096 {
            all.clear()
        }
        all.insert(key, fitted.clone())
    });
    fitted
}
fn fit_two_lines(
    text: String,
    width: f32,
    size: f32,
    weight: FontWeight,
    w: &Window,
) -> (String, f32) {
    use unicode_segmentation::UnicodeSegmentation;
    // Measure the same single paragraph that the label will actually render.
    let text = text.replace(['\n', '\r'], " ");
    let measure = |text: &str| {
        let run = TextRun {
            len: text.len(),
            font: Font {
                weight,
                ..font(look().theme.family)
            },
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = SharedString::from(text.to_owned());
        let system = w.text_system();
        let lines = system.shape_text(text, px(size), &[run], Some(px(width)), None);
        let line = lines.ok()?.into_iter().next()?;
        let whole = f32::from(line.unwrapped_layout.width);
        let wide = match line.wrap_boundaries() {
            [] => whole,
            [at] => {
                let glyph = &line.unwrapped_layout.runs[at.run_ix].glyphs[at.glyph_ix];
                let first = f32::from(glyph.position.x);
                first.max(whole - first)
            }
            _ => return None,
        };
        Some(wide.ceil().min(width))
    };
    if let Some(wide) = measure(&text) {
        return (text, wide);
    }
    // Wide glyphs or a narrow pane can leave fewer than twelve characters
    // for the whole label. Shorten the suffix too, keeping graphemes intact.
    let chars: Vec<_> = text.graphemes(true).collect();
    let shorter = |n: usize| {
        let tail = (n / 2).min(12);
        let start = chars[..n - tail].concat();
        let end = chars[chars.len() - tail..].concat();
        format!("{}…{end}", start.trim_end())
    };
    let mut best = ("…".to_owned(), width);
    let (mut low, mut high) = (1, chars.len().saturating_sub(1));
    while low <= high {
        let middle = (low + high) / 2;
        let attempt = shorter(middle);
        if let Some(wide) = measure(&attempt) {
            best = (attempt, wide);
            low = middle + 1
        } else {
            high = middle - 1
        }
    }
    best
}
impl Browser {
    pub(super) fn icon_cell(
        &mut self,
        i: usize,
        j: usize,
        dir_git: &projects::DirGit<'_, '_>,
        w: &Window,
        cx: &mut Cx,
    ) -> Div {
        let t = look();
        let p = &self.panes[i];
        let rows = p.rows.clone();
        let e = &rows[j];
        let g = p.grid;
        let side = g.side;
        let chosen = p.selected.contains(&e.path);
        let shade = self.shade(i, chosen);
        let renaming = self.renaming(i, &e.path);
        let (git_dim, git_mark) = dir_git.row_decoration(e);
        let git_mark = git_mark.map(str::to_owned);
        let faint = e.is_hidden || self.cut.contains(&e.path) || git_dim;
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
            GridMark::NeutralPlate => {
                if shade != Shade::Plain {
                    back = t.idle;
                }
            }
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
        let ink = match shade {
            Shade::Chosen => t.chosen,
            _ if faint => t.soft,
            _ => t.ink,
        };
        if self.is_cursor(i, p_active(p), j, chosen) {
            let color = if whole && shade == Shade::Chosen {
                t.chosen
            } else {
                t.accent
            };
            ring = (2., color)
        }
        let surface = theme::over(t.list, t.window);
        let dot_bg = if whole {
            theme::over(back, surface)
        } else {
            surface
        };
        let hover_bg = if bare.a > 0.01 {
            theme::over(t.hover, bare)
        } else {
            t.hover
        };
        let picture = self.picture(e, side, cx);
        let picture = if chosen {
            self.noted(picture, e, side, cx)
        } else {
            picture
        };
        let dots = self.dots(e, dot_bg, cx);
        let mark = self.mark_of(i, &e.path, whole && shade == Shade::Chosen);
        let run = self.run_mark(&e.path, t.soft, cx);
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
            .when_else(
                whole && shade == Shade::Chosen,
                |d| d.bg(t.chosen_fill()),
                |d| d.bg(back),
            )
            .border(px(ring.0))
            .border_color(ring.1)
            .when(
                shade == Shade::Plain && t.theme.grid.mark != GridMark::NeutralPlate,
                |d| d.group_hover("cell", |s| s.bg(hover_bg)),
            );
        let size = t.theme.grid.size;
        let words = if renaming {
            div().w_full().child(field(&self.input)).into_any_element()
        } else {
            let text = self.shown_name(e);
            let dots_room = dots.as_ref().map_or(0., |(_, w)| *w + 4.) + run.as_ref().map_or(0., |_| 22.);
            let room = (g.width - 12. - dots_room).max(1.);
            let (text, wide) = two_lines(text, room, size, t.weight(e.is_folder()), w);
            row()
                .max_w_full()
                .justify_center()
                .items_start()
                .gap(px(4.))
                .children(dots.map(|(d, _)| d.pt(px((line_of(size) - 8.) / 2.))))
                .children(mark.map(|d| d.pt(px((line_of(size) - 8.) / 2.))))
                .children(run.map(|d| d.h(px(line_of(size)))))
                .child(
                    div()
                        // A little more, or rounding would break the line again.
                        .w(px((wide + 12.).min(g.width - dots_room).max(12.)))
                        .max_w_full()
                        .flex_shrink_0()
                        .px(px(5.))
                        .py(px(1.))
                        .rounded(px(t.theme.grid.label_corner))
                        .when_else(
                            !whole && shade == Shade::Chosen,
                            |d| d.bg(t.chosen_fill()),
                            |d| d.bg(label),
                        )
                        .text_center()
                        .child(self.styled(i, text, e, shade)),
                )
                .into_any_element()
        };
        let cell = col()
            .id(("cell", j))
            .group("cell")
            .relative()
            .w(px(g.width))
            .h(px(g.height))
            .items_center()
            .when_some(self.vanish.opacity_of(&e.path), |d, left| d.opacity(left))
            .child(if chosen {
                theme::emphasize(plate, "icon-selection")
            } else {
                plate.into_any_element()
            })
            .child(
                div()
                    .relative()
                    .mt(px(ABOVE))
                    .when(faint, |d| d.opacity(0.45))
                    .child(picture)
                    .children(git_mark.map(|code| {
                        div()
                            .absolute()
                            .bottom_0()
                            .right_0()
                            .rounded_full()
                            .px(px(4.))
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(t.panel)
                            .text_color(t.accent_text)
                            .child(code)
                    })),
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
                    .line_height(px(line_of(size)))
                    .text_color(ink)
                    .child(words),
            )
            .when(!renaming, |d| {
                // Compute kind and formatted size lazily only when a tooltip opens.
                let tip_rows = rows.clone();
                d.tooltip(move |_, cx| {
                    let text: SharedString = match tip_rows.get(j) {
                        Some(entry) => {
                            let title = entry_name(entry);
                            if entry.is_dir {
                                format!("{title}\n{}", platform::kind(entry)).into()
                            } else {
                                format!(
                                    "{title}\n{} · {}",
                                    platform::kind(entry),
                                    platform::bytes(entry.size)
                                )
                                .into()
                            }
                        }
                        None => SharedString::default(),
                    };
                    cx.new(|_| Tip(text)).into()
                })
            });
        div()
            .w(px(g.slot))
            .flex()
            .flex_shrink_0()
            .justify_center()
            .child(self.behave(cell, i, self.panes[i].before.len(), j, e, chosen, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn a_rectangle_finds_the_icons_it_touches() {
        let g = Grid {
            columns: 3,
            side: 60.,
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
        for room in [50., 150., 210., 240.] {
            let g = Grid::new(200., room);
            assert_eq!(g.columns, 1);
            assert!(g.side + 14. <= g.width);
            assert!(g.width <= g.slot);
            assert_eq!(g.slot + 2. * g.margin, room);
        }
    }
}
