// Adapted from gpui 0.3.0 examples/input.rs, Zed Industries.
// Apache-2.0, see ../LICENSE-GPUI. Single line editor for Found.
use gpui::{prelude::*, *};
use std::ops::Range;
use unicode_segmentation::*;
mod area;
actions!(
    text_input,
    [
        SelectAll,
        Undo,
        Redo,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        NewLine,
    ]
);

/// How far a key goes: with Option it is a word, with Command everything.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    Letter,
    Word,
    Line,
    /// Only where there are several lines.
    Row,
    All,
}
/// Move the cursor, taking the selection along or not.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = text_input, no_json, no_register)]
struct Go {
    reach: Reach,
    back: bool,
    select: bool,
}
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = text_input, no_json, no_register)]
struct Erase {
    reach: Reach,
    back: bool,
}

/// More than anyone goes back in one line.
const REMEMBERED: usize = 100;

pub struct TextInput {
    focus_handle: FocusHandle,
    pub content: SharedString,
    placeholder: SharedString,
    /// What it is called, if that is written next to it instead.
    name: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    /// How much of a long text is hidden at the left.
    scroll: Pixels,
    /// The text and the cursor before each change, and after those undone.
    past: Vec<(SharedString, usize)>,
    future: Vec<(SharedString, usize)>,
    /// Whether the last change was typing, which is undone together.
    was_typing: bool,
    /// The keys up and down belong to a list that goes with the field.
    pub has_list: bool,
    /// How high it is, if it takes more than one line.
    rows: Option<f32>,
    page: area::Page,
    /// How far right the cursor was before it went up or down.
    column: Option<Pixels>,
}

impl TextInput {
    fn go(&mut self, to: &Go, window: &mut Window, cx: &mut Context<Self>) {
        self.was_typing = false;
        if to.reach != Reach::Row {
            self.column = None
        }
        let selected = self.selected_range.clone();
        if to.select {
            let at = self.reach(self.cursor_offset(), to.reach, to.back);
            self.select_to(at, window, cx)
        } else if to.reach == Reach::Letter && !selected.is_empty() {
            self.move_to(
                if to.back {
                    selected.start
                } else {
                    selected.end
                },
                window,
                cx,
            )
        } else {
            let at = self.reach(self.cursor_offset(), to.reach, to.back);
            let column = self.column;
            self.move_to(at, window, cx);
            // The next row goes back to where the first one was.
            self.column = column.or(self.column).filter(|_| to.reach == Reach::Row)
        }
    }
    fn reach(&mut self, from: usize, reach: Reach, back: bool) -> usize {
        if self.rows.is_some() {
            self.reached_in_page(from, reach, back)
        } else {
            self.reached(from, reach, back)
        }
    }
    fn erase(&mut self, what: &Erase, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let cursor = self.cursor_offset();
            let at = self.reach(cursor, what.reach, what.back);
            if at == cursor {
                return window.play_system_bell();
            }
            self.select_to(at, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }
    fn reached(&self, from: usize, reach: Reach, back: bool) -> usize {
        match (reach, back) {
            (Reach::Letter, true) => self.previous_boundary(from),
            (Reach::Letter, false) => self.next_boundary(from),
            (Reach::Word, _) => word(&self.content, from, back),
            (_, true) => 0,
            (_, false) => self.content.len(),
        }
    }
    /// Whether a command of the Edit menu would do something here.
    pub fn can(&self, cmd: &str) -> bool {
        match cmd {
            "Undo" => !self.past.is_empty(),
            "Redo" => !self.future.is_empty(),
            "Cut" | "Copy" => !self.selected_range.is_empty(),
            _ => true,
        }
    }
    /// Before a change. `typing` goes back all at once.
    fn remember(&mut self, typing: bool) {
        if !(typing && self.was_typing && self.selected_range.is_empty()) {
            self.past.push((self.content.clone(), self.cursor_offset()));
            if self.past.len() > REMEMBERED {
                self.past.remove(0);
            }
        }
        self.was_typing = typing;
        self.future.clear()
    }
    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.past.pop() {
            self.future
                .push((self.content.clone(), self.cursor_offset()));
            self.restore(state, window, cx)
        }
    }
    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.future.pop() {
            self.past.push((self.content.clone(), self.cursor_offset()));
            self.restore(state, window, cx)
        }
    }
    fn restore(
        &mut self,
        (text, cursor): (SharedString, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.content = text;
        self.was_typing = false;
        self.marked_range = None;
        self.move_to(cursor, window, cx);
        window.notify_text_input_changed(&self.focus_handle)
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        window.request_virtual_keyboard();

        self.was_typing = false;
        let at = self.index_for_mouse_position(event.position);
        match event.click_count {
            2 => {
                self.is_selecting = false;
                let end = word(&self.content, at, false);
                self.move_to(word(&self.content, end, true).min(at), window, cx);
                self.select_to(end, window, cx)
            }
            3.. => {
                self.is_selecting = false;
                self.select_all(&SelectAll, window, cx)
            }
            _ if event.modifiers.shift => self.select_to(at, window, cx),
            _ => self.move_to(at, window, cx),
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let clean = if self.rows.is_some() {
                text.replace("\r\n", "\n").replace('\r', "\n")
            } else {
                text.replace("\r\n", " ").replace(['\r', '\n'], " ")
            };
            self.replace_text_in_range(None, &clean, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            crate::platform::claim();
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            crate::platform::claim();
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.column = None;
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        if self.rows.is_some() {
            let Some(bounds) = self.last_bounds else {
                return 0;
            };
            if self.page.len() != self.content.len() {
                return self.cursor_offset();
            }
            let inside = position - bounds.origin + point(px(0.), self.scroll);
            return self.page.letter(inside);
        }

        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if line.text != self.content {
            return self.cursor_offset();
        }
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        line.closest_index_for_x(position.x - bounds.left() + self.scroll)
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        let start = range_utf16.start.min(range_utf16.end);
        let end = range_utf16.start.max(range_utf16.end);
        self.offset_from_utf16(start)..self.offset_from_utf16(end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: "".into(),
            name: "".into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            scroll: px(0.),
            past: vec![],
            future: vec![],
            was_typing: false,
            has_list: false,
            rows: None,
            page: Default::default(),
            column: None,
        }
    }
    /// The text, or what an empty field asks for, and how it looks.
    fn drawn(&self, style: &TextStyle) -> (SharedString, Vec<TextRun>) {
        let (display_text, text_color) = if self.content.is_empty() {
            let soft = crate::theme::look().soft;
            (self.placeholder.clone(), soft.into())
        } else {
            (self.content.clone(), style.color)
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked_range) = self.marked_range.as_ref() {
            vec![
                TextRun {
                    len: marked_range.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked_range.end - marked_range.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: display_text.len() - marked_range.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        };
        (display_text, runs)
    }
    /// What an empty field asks for.
    pub fn hint(&mut self, text: String) {
        self.placeholder = text.into()
    }
    /// For who can't see the words next to it.
    pub fn call(&mut self, name: impl Into<SharedString>) {
        self.name = name.into()
    }
    /// Change the text of a field nobody is typing in.
    pub fn fill(&mut self, text: String) {
        self.selected_range = text.len()..text.len();
        self.start_with(text)
    }
    fn start_with(&mut self, text: String) {
        self.content = text.into();
        self.marked_range = None;
        self.selection_reversed = false;
        self.is_selecting = false;
        self.was_typing = false;
        self.scroll = px(0.);
        self.column = None;
        self.past.clear();
        self.future.clear()
    }
    pub fn set(&mut self, text: String, select: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = if select == 0 {
            text.len()..text.len()
        } else {
            0..select.min(text.len())
        };
        self.start_with(text);
        w.focus(&self.focus_handle, cx);
        w.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }
}
impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        // What an input method composes was remembered when it began.
        if self.marked_range.is_none() {
            self.remember(new_text.chars().count() == 1)
        }

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        // What an input method composes was remembered when it began.
        if self.marked_range.is_none() {
            self.remember(new_text.chars().count() == 1)
        }

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;

        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        if self.rows.is_some() {
            if self.page.len() != self.content.len() {
                return None;
            }
            let at = self.page.place(range.start) - point(px(0.), self.scroll);
            return Some(Bounds::new(
                bounds.origin + at,
                size(px(2.), self.page.row()),
            ));
        }
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.content {
            return None;
        }
        Some(Bounds::from_corners(
            point(
                bounds.left() - self.scroll + last_layout.x_for_index(range.start),
                bounds.top(),
            ),
            point(
                bounds.left() - self.scroll + last_layout.x_for_index(range.end),
                bounds.bottom(),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        if self.rows.is_some() {
            let at = self.index_for_mouse_position(point);
            return Some(self.offset_to_utf16(at));
        }
        let last_layout = self.last_layout.as_ref()?;

        if last_layout.text != self.content {
            return None;
        }
        let utf8_index = last_layout.closest_index_for_x(line_point.x + self.scroll);
        Some(self.offset_to_utf16(utf8_index))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    scroll: Pixels,
    line: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let look = crate::theme::look();
        let input = self.input.read(cx);
        let selected_range = input.selected_range.clone();
        let cursor = input.cursor_offset();
        let style = window.text_style();
        let (display_text, runs) = input.drawn(&style);

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let cursor_pos = line.x_for_index(cursor);
        // The cursor stays in sight, and no room is left over at the end.
        let room = (bounds.size.width - px(2.)).max(px(0.));
        let most = (line.width - room).max(px(0.));
        let scroll = input
            .scroll
            .clamp((cursor_pos - room).max(px(0.)), cursor_pos)
            .min(most);
        let left = bounds.left() - scroll;
        let (selection, cursor) = if selected_range.is_empty() {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(left + cursor_pos, bounds.top()),
                        size(px(2.), bounds.bottom() - bounds.top()),
                    ),
                    look.accent,
                )),
            )
        } else {
            (
                Some(fill(
                    Bounds::from_corners(
                        point(left + line.x_for_index(selected_range.start), bounds.top()),
                        point(left + line.x_for_index(selected_range.end), bounds.bottom()),
                    ),
                    Rgba {
                        a: 0.35,
                        ..look.accent
                    },
                )),
                None,
            )
        };
        PrepaintState {
            scroll,
            line: Some(line),
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        if let Some(selection) = prepaint.selection.take() {
            window.paint_quad(selection)
        }
        let line = prepaint.line.take().unwrap();
        line.paint(
            bounds.origin - point(prepaint.scroll, px(0.)),
            window.line_height(),
            TextAlign::Left,
            None,
            window,
            cx,
        )
        .unwrap();

        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }

        self.input.update(cx, |input, _cx| {
            input.scroll = prepaint.scroll;
            input.last_layout = Some(line);
            input.last_bounds = Some(bounds);
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .key_context(match (self.has_list, self.rows) {
                (true, _) => "TextInput HasList",
                (false, None) => "TextInput",
                (false, Some(_)) => "TextInput HasRows",
            })
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::go))
            .on_action(cx.listener(Self::erase))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::new_line))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .id("editor")
            .role(if self.rows.is_some() {
                Role::MultilineTextInput
            } else {
                Role::TextInput
            })
            .aria_label(if self.name.is_empty() {
                self.placeholder.clone()
            } else {
                self.name.clone()
            })
            .overflow_hidden()
            .w_full()
            .line_height(relative(1.3))
            .map(|d| match self.rows {
                Some(_) => d
                    .on_scroll(cx.listener(Self::turn_wheel))
                    .child(area::AreaElement { input: cx.entity() }),
                None => d.child(TextElement { input: cx.entity() }),
            })
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Where a word begins or ends, seen from `from`.
fn word(text: &str, from: usize, back: bool) -> usize {
    let mut words = text.unicode_word_indices();
    if back {
        words
            .take_while(|(at, _)| *at < from)
            .last()
            .map_or(0, |(at, _)| at)
    } else {
        words
            .find_map(|(at, word)| Some(at + word.len()).filter(|end| *end > from))
            .unwrap_or(text.len())
    }
}

pub fn bind(cx: &mut App) {
    use Reach::{All, Letter, Line, Row, Word};
    let context = Some("TextInput");
    let go = |reach, back, select| Go {
        reach,
        back,
        select,
    };
    // As in every text field of macOS, the keys from Emacs among them.
    for (key, shifted, reach, back) in [
        ("left", "shift-left", Letter, true),
        ("right", "shift-right", Letter, false),
        ("alt-left", "shift-alt-left", Word, true),
        ("alt-right", "shift-alt-right", Word, false),
        ("cmd-left", "shift-cmd-left", Line, true),
        ("cmd-right", "shift-cmd-right", Line, false),
        ("home", "shift-home", Line, true),
        ("end", "shift-end", Line, false),
        ("ctrl-b", "shift-ctrl-b", Letter, true),
        ("ctrl-f", "shift-ctrl-f", Letter, false),
        ("ctrl-a", "shift-ctrl-a", Line, true),
        ("ctrl-e", "shift-ctrl-e", Line, false),
    ] {
        cx.bind_keys([
            KeyBinding::new(key, go(reach, back, false), context),
            KeyBinding::new(shifted, go(reach, back, true), context),
        ])
    }
    for (key, shifted, back) in [("up", "shift-up", true), ("down", "shift-down", false)] {
        let alone = Some("TextInput && !HasList");
        cx.bind_keys([KeyBinding::new(key, go(Line, back, false), alone)]);
        cx.bind_keys([KeyBinding::new(shifted, go(Line, back, true), context)])
    }
    // With several lines these go from one to the next. Return writes one more.
    let several = Some("TextInput && HasRows");
    for (key, shifted, reach, back) in [
        ("up", "shift-up", Row, true),
        ("down", "shift-down", Row, false),
        ("ctrl-p", "shift-ctrl-p", Row, true),
        ("ctrl-n", "shift-ctrl-n", Row, false),
        ("cmd-up", "shift-cmd-up", All, true),
        ("cmd-down", "shift-cmd-down", All, false),
    ] {
        cx.bind_keys([
            KeyBinding::new(key, go(reach, back, false), several),
            KeyBinding::new(shifted, go(reach, back, true), several),
        ])
    }
    cx.bind_keys([
        KeyBinding::new("enter", NewLine, several),
        KeyBinding::new("shift-enter", NewLine, several),
    ]);
    for (key, reach, back) in [
        ("backspace", Letter, true),
        ("shift-backspace", Letter, true),
        ("alt-backspace", Word, true),
        ("cmd-backspace", Line, true),
        ("delete", Letter, false),
        ("alt-delete", Word, false),
        ("ctrl-h", Letter, true),
        ("ctrl-d", Letter, false),
        ("ctrl-k", Line, false),
    ] {
        cx.bind_keys([KeyBinding::new(key, Erase { reach, back }, context)])
    }
    cx.bind_keys([
        KeyBinding::new("cmd-a", SelectAll, context),
        KeyBinding::new("cmd-z", Undo, context),
        KeyBinding::new("shift-cmd-z", Redo, context),
        KeyBinding::new("cmd-v", Paste, context),
        KeyBinding::new("cmd-c", Copy, context),
        KeyBinding::new("cmd-x", Cut, context),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, context),
    ]);
    crate::inspector::bind_editor(cx);
}

#[::core::prelude::v1::test]
fn words_are_found_both_ways() {
    let text = "Año nuevo, 2026.txt";
    assert_eq!(word(text, 0, false), 4);
    assert_eq!(word(text, 4, false), 10);
    assert_eq!(word(text, text.len(), false), text.len());
    assert_eq!(word(text, 10, true), 5);
    assert_eq!(word(text, 7, true), 5);
    assert_eq!(word(text, 3, true), 0);
    assert_eq!(word("...", 3, true), 0);
}
