//! The same field with room for several lines, which wrap at its edge.
use super::*;

/// A line up to where someone pressed Return. It takes as many rows as needed.
pub(super) struct Line {
    from: usize,
    top: Pixels,
    text: WrappedLine,
}
impl Line {
    fn rows(&self) -> usize {
        self.text.wrap_boundaries().len() + 1
    }
    /// Where each row begins and ends, in this line.
    fn spans(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let starts = self
            .text
            .wrap_boundaries()
            .iter()
            .map(|b| self.text.runs()[b.run_ix].glyphs[b.glyph_ix].index);
        let ends = starts.clone().chain([self.text.len()]);
        std::iter::once(0)
            .chain(starts)
            .zip(ends)
            .map(|(a, b)| a..b)
    }
}
/// The text as it was last drawn.
#[derive(Default)]
pub(super) struct Page {
    lines: Vec<Line>,
    row: Pixels,
    height: Pixels,
    /// What the scroll position was made for.
    seen: Option<(usize, usize)>,
}
impl Page {
    fn new(lines: impl IntoIterator<Item = WrappedLine>, row: Pixels) -> Self {
        let (mut from, mut top) = (0, px(0.));
        let mut all = vec![];
        for text in lines {
            let line = Line { from, top, text };
            from += line.text.len() + 1;
            top += row * line.rows() as f32;
            all.push(line)
        }
        Self {
            lines: all,
            row,
            height: top,
            seen: None,
        }
    }
    pub fn row(&self) -> Pixels {
        self.row
    }
    pub fn len(&self) -> usize {
        self.lines.last().map_or(0, |l| l.from + l.text.len())
    }
    /// The upper left corner of the letter at `at`.
    pub fn place(&self, at: usize) -> Point<Pixels> {
        let n = self.lines.partition_point(|l| l.from <= at).max(1) - 1;
        let Some(line) = self.lines.get(n) else {
            return Default::default();
        };
        let inside = (at - line.from).min(line.text.len());
        let place = line.text.position_for_index(inside, self.row);
        place.unwrap_or_default() + point(px(0.), line.top)
    }
    pub fn letter(&self, place: Point<Pixels>) -> usize {
        if place.y < px(0.) {
            return 0;
        }
        let n = self.lines.partition_point(|l| l.top <= place.y).max(1) - 1;
        let Some(line) = self.lines.get(n) else {
            return 0;
        };
        if place.y >= self.height {
            return self.len();
        }
        let inside = point(place.x.max(px(0.)), place.y - line.top);
        let at = line.text.closest_index_for_position(inside, self.row);
        line.from + at.unwrap_or_else(|end| end)
    }
    /// One row up or down, from `at` and as far right as `x`.
    fn beside(&self, at: usize, x: Pixels, up: bool) -> usize {
        let here = self.place(at);
        // The middle of a row, which no rounding takes to the next one.
        let y = here.y + self.row * if up { -0.5 } else { 1.5 };
        self.letter(point(x, y))
    }
    fn selected(&self, range: &Range<usize>, width: Pixels) -> Vec<Bounds<Pixels>> {
        let mut all = vec![];
        for line in &self.lines {
            let whole = line.from..line.from + line.text.len();
            if range.start > whole.end || range.end < whole.start {
                continue;
            }
            for (n, span) in line.spans().enumerate() {
                let (from, to) = (line.from + span.start, line.from + span.end);
                if range.start > to || range.end < from {
                    continue;
                }
                let start = line.text.x_of(range.start.max(from) - line.from, span.start);
                // Return is chosen too when the selection goes on below.
                let end = if range.end > to {
                    width
                } else {
                    line.text.x_of(range.end - line.from, span.start)
                };
                if end > start {
                    let top = line.top + self.row * n as f32;
                    all.push(Bounds::new(point(start, top), size(end - start, self.row)))
                }
            }
        }
        all
    }
}
trait Across {
    fn x_of(&self, at: usize, row: usize) -> Pixels;
}
impl Across for WrappedLine {
    /// How far right a letter is, in the row that begins with another.
    fn x_of(&self, at: usize, row: usize) -> Pixels {
        self.unwrapped_layout.x_for_index(at) - self.unwrapped_layout.x_for_index(row)
    }
}

impl TextInput {
    /// Room for several lines, this many rows high.
    pub fn with_rows(mut self, rows: f32) -> Self {
        self.rows = Some(rows);
        self
    }
    pub(super) fn new_line(&mut self, _: &NewLine, w: &mut Window, cx: &mut Context<Self>) {
        if self.rows.is_some() {
            self.replace_text_in_range(None, "\n", w, cx)
        }
    }
    /// The place a key goes to when there are several lines.
    pub(super) fn reached_in_page(&mut self, from: usize, reach: Reach, back: bool) -> usize {
        let text = &self.content;
        match (reach, back) {
            (Reach::Line, true) => text[..from].rfind('\n').map_or(0, |at| at + 1),
            (Reach::Line, false) => text[from..].find('\n').map_or(text.len(), |at| from + at),
            (Reach::All, true) => 0,
            (Reach::All, false) => text.len(),
            // Not drawn since it changed: there are no rows to count.
            (Reach::Row, _) if self.page.len() != text.len() => from,
            (Reach::Row, _) => {
                let x = *self.column.get_or_insert(self.page.place(from).x);
                self.page.beside(from, x, back)
            }
            _ => self.reached(from, reach, back),
        }
    }
    pub(super) fn turn_wheel(
        &mut self,
        e: &ScrollEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = self.last_bounds.filter(|_| self.rows.is_some()) else {
            return;
        };
        let most = (self.page.height - bounds.size.height).max(px(0.));
        let to = (self.scroll - e.delta.pixel_delta(w.line_height()).y).clamp(px(0.), most);
        if to != self.scroll {
            self.scroll = to;
            cx.notify()
        }
        // At its end the sheet around it stays where it is.
        cx.stop_propagation()
    }
}

pub(super) struct AreaElement {
    pub input: Entity<TextInput>,
}
pub(super) struct Ready {
    page: Page,
    scroll: Pixels,
    cursor: Option<Bounds<Pixels>>,
    selection: Vec<Bounds<Pixels>>,
}
impl Element for AreaElement {
    type RequestLayoutState = ();
    type PrepaintState = Ready;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let rows = self.input.read(cx).rows.unwrap_or(1.);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = (window.line_height() * rows).into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Ready {
        let input = self.input.read(cx);
        let style = window.text_style();
        let (text, runs) = input.drawn(&style);
        let font_size = style.font_size.to_pixels(window.rem_size());
        let row = window.line_height();
        // The cursor at the end of a full row still has to fit.
        let width = (bounds.size.width - px(3.)).max(px(10.));
        let lines = window
            .text_system()
            .shape_text(text, font_size, &runs, Some(width), None)
            .unwrap_or_default();
        let mut page = Page::new(lines, row);
        let empty = input.content.is_empty();
        let at = input.cursor_offset();
        let cursor = if empty {
            Default::default()
        } else {
            page.place(at)
        };
        let most = (page.height - bounds.size.height).max(px(0.));
        let mut scroll = input.scroll.min(most);
        // Scrolled away by hand it stays there, until something is typed.
        let seen = Some((at, input.content.len()));
        if input.page.seen != seen {
            let lo = (cursor.y + row - bounds.size.height).clamp(px(0.), most);
            let hi = cursor.y.clamp(px(0.), most);
            scroll = if lo <= hi {
                scroll.clamp(lo, hi)
            } else {
                hi
            };
        }
        page.seen = seen;
        let range = &input.selected_range;
        let (selection, cursor) = if range.is_empty() || empty {
            (vec![], Some(Bounds::new(cursor, size(px(2.), row))))
        } else {
            (page.selected(range, width), None)
        };
        Ready {
            page,
            scroll,
            cursor,
            selection,
        }
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        ready: &mut Ready,
        window: &mut Window,
        cx: &mut App,
    ) {
        let look = crate::theme::look();
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let origin = bounds.origin - point(px(0.), ready.scroll);
        let there = |b: Bounds<Pixels>| Bounds::new(b.origin + origin, b.size);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for part in ready.selection.drain(..) {
                let color = Rgba {
                    a: 0.35,
                    ..look.accent
                };
                window.paint_quad(fill(there(part), color))
            }
            let page = &ready.page;
            for line in &page.lines {
                let top = line.top - ready.scroll;
                let height = page.row * line.rows() as f32;
                if top + height >= px(0.) && top <= bounds.size.height {
                    let at = origin + point(px(0.), line.top);
                    let _ = line
                        .text
                        .paint(at, page.row, TextAlign::Left, None, window, cx);
                }
            }
            if focus_handle.is_focused(window)
                && let Some(cursor) = ready.cursor.take()
            {
                window.paint_quad(fill(there(cursor), look.accent))
            }
        });
        self.input.update(cx, |input, _| {
            input.scroll = ready.scroll;
            input.page = std::mem::take(&mut ready.page);
            input.last_bounds = Some(bounds);
        });
    }
}
