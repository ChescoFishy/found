//! Multiline text editor for the inspector text viewer.
use super::code::{self, Ink};
use super::quote_on;
use crate::{
    locale::tr,
    platform,
    theme::{self, look},
};
use gpui::{prelude::*, *};
use std::{
    ops::Range,
    path::{Path, PathBuf},
};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    text_editor,
    [
        SelectAll,
        Undo,
        Redo,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        InsertNewline,
        InsertTab,
        Save,
        Cancel,
    ]
);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Up,
    Down,
    PageUp,
    PageDown,
    DocStart,
    DocEnd,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = text_editor, no_json, no_register)]
struct Go {
    dir: Move,
    select: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum EraseReach {
    Letter,
    Word,
    Line,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = text_editor, no_json, no_register)]
struct Erase {
    reach: EraseReach,
    back: bool,
}

pub enum EditorEvent {
    Save,
    Cancel,
}

/// Files larger than this are read-only in the inspector preview.
pub const MAX_EDIT_BYTES: u64 = 2 << 20;
const HIGHLIGHT_LIMIT: usize = 256 << 10;
const MAX_UNDO_BYTES: usize = 16 << 20;
const REMEMBERED: usize = 200;
const PAD_X: f32 = 10.;
const PAD_Y: f32 = 8.;
const SCROLLBAR_W: f32 = 6.;

/// Text encoding detected when loading a file so saving preserves it losslessly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8 { bom: bool },
    Utf16Le { bom: bool },
    Utf16Be { bom: bool },
}

struct EditStep {
    start: usize,
    removed: String,
    inserted: String,
    before_sel: Range<usize>,
    before_rev: bool,
    after_sel: Range<usize>,
    after_rev: bool,
}

impl EditStep {
    fn bytes(&self) -> usize {
        self.removed.len() + self.inserted.len()
    }
}

/// Raw file text loaded for editing, preserving encoding details for saving.
pub struct Loaded {
    pub content: String,
    pub line_ending: &'static str,
    pub encoding: Encoding,
    pub use_tabs: bool,
}

/// Writes `bytes` safely to `path`: resolves symlinks so links are not replaced
/// with regular files, writes a temp file in the target's folder with the
/// original permissions, syncs it, and renames it atomically into place.
pub fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);
    let target = if path.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
    } else {
        path.to_owned()
    };
    let mode = target.metadata().ok().map(|m| m.mode() & 0o7777);
    if let Some(parent) = target.parent() {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(".found-edit-{}-{seq}", std::process::id()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(mut file) => {
                let res = (|| -> std::io::Result<()> {
                    file.write_all(bytes)?;
                    if let Some(mode) = mode {
                        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
                    }
                    file.sync_all()?;
                    drop(file);
                    std::fs::rename(&tmp, &target)
                })();
                return match res {
                    Ok(()) => Ok(()),
                    Err(e) => {
                        let _ = std::fs::remove_file(&tmp);
                        Err(e.to_string())
                    }
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&target)
        .map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())
}

/// Reads the full text of a file for editing. Never call on the main thread.
pub fn load(path: &Path) -> Result<Loaded, String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;

    if super::text::is_away(path) {
        return Err(tr("In iCloud"));
    }
    let _unnoticed = found_core::sys::Unnoticed::new();
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err(tr("Not a regular file"));
    }
    if meta.len() > MAX_EDIT_BYTES {
        return Err(tr("File is too large to edit"));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize + 1);
    file.take(MAX_EDIT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_EDIT_BYTES {
        return Err(tr("File is too large to edit"));
    }
    decode_editable(&bytes).ok_or_else(|| tr("This file can’t be edited as text"))
}

fn decode_utf16_strict(bytes: &[u8], read: fn([u8; 2]) -> u16) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| read(*pair));
    let mut text = String::with_capacity(bytes.len() / 2);
    for ch in char::decode_utf16(units) {
        let ch = ch.ok()?;
        if ch == '\0' {
            return None;
        }
        text.push(ch);
    }
    Some(text)
}

fn decode_editable(bytes: &[u8]) -> Option<Loaded> {
    if bytes.is_empty() {
        return Some(Loaded {
            content: String::new(),
            line_ending: "\n",
            encoding: Encoding::Utf8 { bom: false },
            use_tabs: false,
        });
    }
    let (encoding, text) = match bytes {
        [0xFF, 0xFE, 0, 0, ..] | [0, 0, 0xFE, 0xFF, ..] => return None,
        [0xEF, 0xBB, 0xBF, rest @ ..] => {
            let s = std::str::from_utf8(rest).ok()?;
            if s.contains('\0') {
                return None;
            }
            (Encoding::Utf8 { bom: true }, s.to_owned())
        }
        [0xFF, 0xFE, rest @ ..] => (
            Encoding::Utf16Le { bom: true },
            decode_utf16_strict(rest, u16::from_le_bytes)?,
        ),
        [0xFE, 0xFF, rest @ ..] => (
            Encoding::Utf16Be { bom: true },
            decode_utf16_strict(rest, u16::from_be_bytes)?,
        ),
        _ if [&b"%PDF"[..], b"%!PS", b"{\\rtf"]
            .iter()
            .any(|start| bytes.starts_with(start)) =>
        {
            return None;
        }
        _ => {
            let s = std::str::from_utf8(bytes).ok()?;
            if s.contains('\0') {
                return None;
            }
            (Encoding::Utf8 { bom: false }, s.to_owned())
        }
    };
    let line_ending = if text.contains("\r\n") {
        "\r\n"
    } else if !text.contains('\n') && text.contains('\r') {
        "\r"
    } else {
        "\n"
    };
    let content = match line_ending {
        "\r\n" => text.replace("\r\n", "\n"),
        "\r" => text.replace('\r', "\n"),
        _ => text,
    };
    let use_tabs = content.lines().any(|l| l.starts_with('\t'));
    Some(Loaded {
        content,
        line_ending,
        encoding,
        use_tabs,
    })
}

pub struct TextEditor {
    focus_handle: FocusHandle,
    pub path: PathBuf,
    file_name: String,
    content: String,
    saved: String,
    line_ending: &'static str,
    encoding: Encoding,
    use_tabs: bool,
    line_starts: Vec<usize>,
    line_inks: Vec<Vec<(Range<usize>, Ink)>>,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    preferred_x: Option<Pixels>,
    scroll: Point<Pixels>,
    needs_reveal: bool,
    is_selecting: bool,
    past: Vec<EditStep>,
    future: Vec<EditStep>,
    past_bytes: usize,
    was_typing: bool,
    pub font_size: f32,
    pub error: Option<String>,
    last_bounds: Option<Bounds<Pixels>>,
    last_gutter: Pixels,
    last_line_height: Pixels,
    last_max_x: Pixels,
    last_shaped: Vec<(usize, ShapedLine)>,
}

impl EventEmitter<EditorEvent> for TextEditor {}

impl TextEditor {
    pub fn new(
        path: PathBuf,
        loaded: Loaded,
        font_size: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let file_name = crate::name(&path).to_lowercase();
        let saved = loaded.content.clone();
        let mut editor = Self {
            focus_handle: focus_handle.clone(),
            path,
            file_name,
            content: loaded.content,
            saved,
            line_ending: loaded.line_ending,
            encoding: loaded.encoding,
            use_tabs: loaded.use_tabs,
            line_starts: vec![0],
            line_inks: vec![],
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            preferred_x: None,
            scroll: point(px(0.), px(0.)),
            needs_reveal: false,
            is_selecting: false,
            past: vec![],
            future: vec![],
            past_bytes: 0,
            was_typing: false,
            font_size,
            error: None,
            last_bounds: None,
            last_gutter: px(0.),
            last_line_height: px((font_size * 1.5).round()).max(px(1.)),
            last_max_x: px(0.),
            last_shaped: vec![],
        };
        editor.rebuild_index();
        w.focus(&focus_handle, cx);
        editor
    }

    pub fn is_dirty(&self) -> bool {
        self.content != self.saved
    }

    pub fn content(&self) -> &str {
        &self.content
    }

    pub fn serialize(&self) -> Vec<u8> {
        let body = match self.line_ending {
            "\r\n" => self.content.replace('\n', "\r\n"),
            "\r" => self.content.replace('\n', "\r"),
            _ => self.content.clone(),
        };
        match self.encoding {
            Encoding::Utf8 { bom: true } => {
                let mut out = Vec::with_capacity(3 + body.len());
                out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
                out.extend_from_slice(body.as_bytes());
                out
            }
            Encoding::Utf8 { bom: false } => body.into_bytes(),
            Encoding::Utf16Le { bom } => {
                let mut out = Vec::with_capacity(body.len() * 2 + if bom { 2 } else { 0 });
                if bom {
                    out.extend_from_slice(&[0xFF, 0xFE]);
                }
                for unit in body.encode_utf16() {
                    out.extend_from_slice(&unit.to_le_bytes());
                }
                out
            }
            Encoding::Utf16Be { bom } => {
                let mut out = Vec::with_capacity(body.len() * 2 + if bom { 2 } else { 0 });
                if bom {
                    out.extend_from_slice(&[0xFE, 0xFF]);
                }
                for unit in body.encode_utf16() {
                    out.extend_from_slice(&unit.to_be_bytes());
                }
                out
            }
        }
    }

    pub fn mark_saved(&mut self, saved_content: &str) {
        self.saved = saved_content.to_owned();
        self.error = None;
    }

    pub fn can(&self, cmd: &str) -> bool {
        match cmd {
            "Undo" => !self.past.is_empty(),
            "Redo" => !self.future.is_empty(),
            "Cut" | "Copy" => !self.selected_range.is_empty(),
            "Paste" | "Select All" => true,
            _ => false,
        }
    }

    fn rebuild_index(&mut self) {
        self.line_starts.clear();
        self.line_starts.push(0);
        for (i, b) in self.content.bytes().enumerate() {
            if b == b'\n' {
                self.line_starts.push(i + 1);
            }
        }
        self.line_inks.clear();
        if self.content.len() <= HIGHLIGHT_LIMIT {
            let mut painter = code::Painter::new(&self.file_name);
            self.line_inks.reserve(self.line_starts.len());
            for line_idx in 0..self.line_starts.len() {
                let r = self.line_range(line_idx);
                self.line_inks.push(painter.line(&self.content[r]));
            }
        }
        // Reset horizontal extent so deleting long lines shrinks the scroll width.
        self.last_max_x = px(0.);
    }

    fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.line_starts[line];
        let end = self
            .line_starts
            .get(line + 1)
            .map_or(self.content.len(), |next| next.saturating_sub(1));
        start..end
    }

    fn line_of(&self, offset: usize) -> usize {
        self.line_starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1)
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content[..offset]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(idx, _)| idx)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content[offset..]
            .grapheme_indices(true)
            .nth(1)
            .map_or(self.content.len(), |(idx, _)| offset + idx)
    }

    fn record_edit(
        &mut self,
        step: EditStep,
        end: usize,
        typing: bool,
        in_marked: bool,
    ) {
        self.future.clear();
        if in_marked
            && let Some(last) = self.past.last_mut()
            && last.start == step.start
            && last.start + last.inserted.len() == end
        {
            self.past_bytes = self.past_bytes.saturating_sub(last.inserted.len());
            self.past_bytes += step.inserted.len();
            last.inserted = step.inserted;
            last.after_sel = step.after_sel;
            last.after_rev = step.after_rev;
        } else if typing
            && self.was_typing
            && step.removed.is_empty()
            && step.before_sel.is_empty()
            && let Some(last) = self.past.last_mut()
            && last.removed.is_empty()
            && last.start + last.inserted.len() == step.start
        {
            self.past_bytes += step.inserted.len();
            last.inserted.push_str(&step.inserted);
            last.after_sel = step.after_sel;
            last.after_rev = step.after_rev;
        } else {
            self.past_bytes += step.bytes();
            self.past.push(step);
        }
        while self.past.len() > REMEMBERED
            || (self.past.len() > 1 && self.past_bytes > MAX_UNDO_BYTES)
        {
            let old = self.past.remove(0);
            self.past_bytes = self.past_bytes.saturating_sub(old.bytes());
        }
        self.was_typing = typing;
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(step) = self.past.pop() {
            self.past_bytes = self.past_bytes.saturating_sub(step.bytes());
            let end = step.start.saturating_add(step.inserted.len());
            if end <= self.content.len()
                && self.content.is_char_boundary(step.start)
                && self.content.is_char_boundary(end)
            {
                self.content.replace_range(step.start..end, &step.removed);
                let (sel, rev) = (step.before_sel.clone(), step.before_rev);
                self.future.push(step);
                self.finish_restore(sel, rev, window, cx);
            }
        }
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(step) = self.future.pop() {
            let end = step.start.saturating_add(step.removed.len());
            if end <= self.content.len()
                && self.content.is_char_boundary(step.start)
                && self.content.is_char_boundary(end)
            {
                self.content.replace_range(step.start..end, &step.inserted);
                let (sel, rev) = (step.after_sel.clone(), step.after_rev);
                self.past_bytes += step.bytes();
                self.past.push(step);
                self.finish_restore(sel, rev, window, cx);
            }
        }
    }

    fn finish_restore(
        &mut self,
        range: Range<usize>,
        reversed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rebuild_index();
        let start = range.start.min(self.content.len());
        let end = range.end.min(self.content.len()).max(start);
        self.selected_range = start..end;
        self.selection_reversed = reversed;
        self.marked_range = None;
        self.was_typing = false;
        self.preferred_x = None;
        self.needs_reveal = true;
        self.error = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.was_typing = false;
        self.preferred_x = None;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let offset = offset.min(self.content.len());
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.marked_range = None;
        self.needs_reveal = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let offset = offset.min(self.content.len());
        self.marked_range = None;
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.needs_reveal = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn x_for_offset(&self, offset: usize) -> Option<Pixels> {
        let line = self.line_of(offset);
        let col = offset - self.line_starts[line];
        let shaped = self
            .last_shaped
            .iter()
            .find(|(idx, _)| *idx == line)
            .map(|(_, s)| s)?;
        Some(shaped.x_for_index(col))
    }

    fn offset_in_line(&self, line: usize, target_x: Pixels, col_chars: usize) -> usize {
        let range = self.line_range(line);
        if let Some((_, shaped)) = self.last_shaped.iter().find(|(idx, _)| *idx == line) {
            return range.start + shaped.closest_index_for_x(target_x);
        }
        let line_text = &self.content[range.clone()];
        let byte = line_text
            .grapheme_indices(true)
            .nth(col_chars)
            .map_or(line_text.len(), |(i, _)| i);
        range.start + byte
    }

    fn move_vertical(&mut self, delta: isize, select: bool, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.cursor_offset();
        let line = self.line_of(cursor);
        let col_chars = self.content[self.line_starts[line]..cursor]
            .graphemes(true)
            .count();
        let target_x = self
            .preferred_x
            .or_else(|| self.x_for_offset(cursor))
            .unwrap_or_else(|| px(col_chars as f32 * self.font_size * 0.602));
        self.preferred_x = Some(target_x);

        let next = if delta < 0 {
            let up = (-delta) as usize;
            if line < up {
                0
            } else {
                self.offset_in_line(line - up, target_x, col_chars)
            }
        } else {
            let down = delta as usize;
            if line + down >= self.line_count() {
                self.content.len()
            } else {
                self.offset_in_line(line + down, target_x, col_chars)
            }
        };
        if select {
            self.select_to(next, window, cx);
        } else {
            self.move_to(next, window, cx);
        }
    }

    fn go(&mut self, to: &Go, window: &mut Window, cx: &mut Context<Self>) {
        self.was_typing = false;
        let page_lines = self
            .last_bounds
            .map(|b| {
                (f32::from(b.size.height) / f32::from(self.last_line_height.max(px(1.))))
                    .max(1.) as isize
            })
            .unwrap_or(10);
        match to.dir {
            Move::Up => return self.move_vertical(-1, to.select, window, cx),
            Move::Down => return self.move_vertical(1, to.select, window, cx),
            Move::PageUp => return self.move_vertical(-page_lines, to.select, window, cx),
            Move::PageDown => return self.move_vertical(page_lines, to.select, window, cx),
            _ => self.preferred_x = None,
        }
        let selected = self.selected_range.clone();
        if !to.select && !selected.is_empty() && matches!(to.dir, Move::Left | Move::Right) {
            let at = if to.dir == Move::Left {
                selected.start
            } else {
                selected.end
            };
            return self.move_to(at, window, cx);
        }
        let cursor = self.cursor_offset();
        let line = self.line_of(cursor);
        let range = self.line_range(line);
        let at = match to.dir {
            Move::Left => self.previous_boundary(cursor),
            Move::Right => self.next_boundary(cursor),
            Move::WordLeft => word_boundary(&self.content, cursor, true),
            Move::WordRight => word_boundary(&self.content, cursor, false),
            Move::LineStart => range.start,
            Move::LineEnd => range.end,
            Move::DocStart => 0,
            Move::DocEnd => self.content.len(),
            Move::Up | Move::Down | Move::PageUp | Move::PageDown => unreachable!(),
        };
        if to.select {
            self.select_to(at, window, cx);
        } else {
            self.move_to(at, window, cx);
        }
    }

    fn erase(&mut self, what: &Erase, window: &mut Window, cx: &mut Context<Self>) {
        self.preferred_x = None;
        if self.selected_range.is_empty() {
            let cursor = self.cursor_offset();
            let line = self.line_of(cursor);
            let range = self.line_range(line);
            let at = match (what.reach, what.back) {
                (EraseReach::Letter, true) => self.previous_boundary(cursor),
                (EraseReach::Letter, false) => self.next_boundary(cursor),
                (EraseReach::Word, back) => word_boundary(&self.content, cursor, back),
                (EraseReach::Line, true) => {
                    if cursor == range.start && cursor > 0 {
                        cursor - 1
                    } else {
                        range.start
                    }
                }
                (EraseReach::Line, false) => {
                    if cursor == range.end && cursor < self.content.len() {
                        cursor + 1
                    } else {
                        range.end
                    }
                }
            };
            if at == cursor {
                return window.play_system_bell();
            }
            self.select_to(at, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn insert_newline(&mut self, _: &InsertNewline, window: &mut Window, cx: &mut Context<Self>) {
        self.preferred_x = None;
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn insert_tab(&mut self, _: &InsertTab, window: &mut Window, cx: &mut Context<Self>) {
        self.preferred_x = None;
        let tab = if self.use_tabs { "\t" } else { "    " };
        self.replace_text_in_range(None, tab, window, cx);
    }

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(EditorEvent::Save);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(EditorEvent::Cancel);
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
            let clean = text.replace("\r\n", "\n").replace('\r', "\n");
            self.was_typing = false;
            self.preferred_x = None;
            self.replace_text_in_range(None, &clean, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            platform::claim();
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            platform::claim();
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.marked_range = None;
            self.was_typing = false;
            self.preferred_x = None;
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        let Some(bounds) = self.last_bounds else {
            return 0;
        };
        let line_h = self.last_line_height.max(px(1.));
        let rel_y = position.y - bounds.top() - px(PAD_Y) + self.scroll.y;
        let line = if rel_y < px(0.) {
            0
        } else {
            ((f32::from(rel_y) / f32::from(line_h)).floor() as usize)
                .min(self.line_count().saturating_sub(1))
        };
        let text_left = bounds.left() + self.last_gutter + px(PAD_X) - self.scroll.x;
        let rel_x = (position.x - text_left).max(px(0.));
        let range = self.line_range(line);
        if let Some((_, shaped)) = self.last_shaped.iter().find(|(idx, _)| *idx == line) {
            return range.start + shaped.closest_index_for_x(rel_x);
        }
        if position.y < bounds.top() {
            range.start
        } else {
            range.end
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        self.is_selecting = true;
        self.was_typing = false;
        self.preferred_x = None;
        window.request_virtual_keyboard();

        let at = self.index_for_mouse_position(event.position);
        match event.click_count {
            2 => {
                self.is_selecting = false;
                let end = word_boundary(&self.content, at, false);
                let start = word_boundary(&self.content, end, true).min(at);
                self.move_to(start, window, cx);
                self.select_to(end, window, cx);
            }
            3.. => {
                self.is_selecting = false;
                let line = self.line_of(at);
                let range = self.line_range(line);
                let end = (range.end + 1).min(self.content.len());
                self.move_to(range.start, window, cx);
                self.select_to(end, window, cx);
            }
            _ if event.modifiers.shift => self.select_to(at, window, cx),
            _ => self.move_to(at, window, cx),
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let at = self.index_for_mouse_position(event.position);
            self.select_to(at, window, cx);
        }
    }

    fn on_right_down(
        &mut self,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        let has_selection = !self.selected_range.is_empty();
        let lines = vec![
            platform::Line::Pick {
                title: tr("Cut"),
                id: 0,
                enabled: has_selection,
                on: Some(false),
                mark: None,
            },
            platform::Line::Pick {
                title: tr("Copy"),
                id: 1,
                enabled: has_selection,
                on: Some(false),
                mark: None,
            },
            platform::Line::Pick {
                title: tr("Paste"),
                id: 2,
                enabled: true,
                on: Some(false),
                mark: None,
            },
            platform::Line::Rule,
            platform::Line::Pick {
                title: tr("Select All"),
                id: 3,
                enabled: true,
                on: Some(false),
                mark: None,
            },
        ];
        let answer = platform::popup(lines);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(id) = answer.recv().await {
                this.update_in(cx, |editor, w, cx| match id {
                    0 => editor.cut(&Cut, w, cx),
                    1 => editor.copy(&Copy, w, cx),
                    2 => editor.paste(&Paste, w, cx),
                    3 => editor.select_all(&SelectAll, w, cx),
                    _ => {}
                })
                .ok();
            }
        })
        .detach();
    }

    fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let delta = event.delta.pixel_delta(self.last_line_height);
        let (max_x, max_y) = self.max_scroll();
        self.scroll.x = (self.scroll.x - delta.x).clamp(px(0.), max_x);
        self.scroll.y = (self.scroll.y - delta.y).clamp(px(0.), max_y);
        self.needs_reveal = false;
        cx.notify();
    }

    fn max_scroll(&self) -> (Pixels, Pixels) {
        let Some(bounds) = self.last_bounds else {
            return (px(0.), px(0.));
        };
        let total_h =
            self.last_line_height * self.line_count() as f32 + px(PAD_Y * 2.);
        let max_y = (total_h - bounds.size.height).max(px(0.));
        let view_w =
            (bounds.size.width - self.last_gutter - px(PAD_X * 2. + SCROLLBAR_W)).max(px(0.));
        let max_x = (self.last_max_x - view_w).max(px(0.));
        (max_x, max_y)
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
}

impl EntityInputHandler for TextEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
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
        self.marked_range = None;
        self.was_typing = false;
        self.preferred_x = None;
        self.needs_reveal = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|r| self.range_to_utf16(r))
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
        let in_marked = range_utf16.is_none() && self.marked_range.is_some();
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let before_sel = self.selected_range.clone();
        let before_rev = self.selection_reversed;
        let removed = self.content[range.clone()].to_owned();
        let clean = new_text.replace("\r\n", "\n").replace('\r', "\n");
        let caret = range.start + clean.len();
        let after_sel = caret..caret;
        let typing = new_text.chars().count() == 1 && new_text != "\n";
        self.record_edit(
            EditStep {
                start: range.start,
                removed,
                inserted: clean.clone(),
                before_sel,
                before_rev,
                after_sel: after_sel.clone(),
                after_rev: false,
            },
            range.end,
            typing,
            in_marked,
        );
        self.content.replace_range(range, &clean);
        self.rebuild_index();
        self.selected_range = after_sel;
        self.selection_reversed = false;
        self.marked_range = None;
        self.preferred_x = None;
        self.needs_reveal = true;
        self.error = None;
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
        let in_marked = range_utf16.is_none() && self.marked_range.is_some();
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let before_sel = self.selected_range.clone();
        let before_rev = self.selection_reversed;
        let removed = self.content[range.clone()].to_owned();
        let clean = new_text.replace("\r\n", "\n").replace('\r', "\n");
        self.content.replace_range(range.clone(), &clean);
        self.rebuild_index();
        self.marked_range = (!clean.is_empty()).then_some(range.start..range.start + clean.len());
        let start_utf16 = self.offset_to_utf16(range.start);
        let len_utf16 = clean.encode_utf16().count();
        let after_sel = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(start_utf16 + selected.start.min(len_utf16)
                        ..start_utf16 + selected.end.min(len_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + clean.len()..range.start + clean.len());
        let typing = new_text.chars().count() == 1;
        self.record_edit(
            EditStep {
                start: range.start,
                removed,
                inserted: clean,
                before_sel,
                before_rev,
                after_sel: after_sel.clone(),
                after_rev: false,
            },
            range.end,
            typing,
            in_marked,
        );
        self.selected_range = after_sel;
        self.selection_reversed = false;
        self.preferred_x = None;
        self.needs_reveal = true;
        self.error = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let line = self.line_of(range.start);
        let line_start = self.line_starts[line];
        let shaped = self
            .last_shaped
            .iter()
            .find(|(idx, _)| *idx == line)
            .map(|(_, s)| s)?;
        let top = bounds.top() + px(PAD_Y) + self.last_line_height * line as f32 - self.scroll.y;
        let text_left = bounds.left() + self.last_gutter + px(PAD_X) - self.scroll.x;
        let x0 = text_left + shaped.x_for_index(range.start.saturating_sub(line_start));
        let end_col = range
            .end
            .min(self.line_range(line).end)
            .saturating_sub(line_start);
        let x1 = text_left + shaped.x_for_index(end_col);
        Some(Bounds::from_corners(
            point(x0, top),
            point(x1, top + self.last_line_height),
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
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let utf8 = self.index_for_mouse_position(point);
        Some(self.offset_to_utf16(utf8))
    }
}

struct EditorElement {
    editor: Entity<TextEditor>,
}

struct PaintedLine {
    number: Option<ShapedLine>,
    text: ShapedLine,
    top: Pixels,
    selection: Option<PaintQuad>,
}

struct EditorPrepaint {
    scroll: Point<Pixels>,
    gutter: Pixels,
    line_height: Pixels,
    max_x: Pixels,
    lines: Vec<PaintedLine>,
    current_line: Option<PaintQuad>,
    cursor: Option<PaintQuad>,
    scrollbar: Option<PaintQuad>,
    shaped_cache: Vec<(usize, ShapedLine)>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = EditorPrepaint;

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
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let t = look();
        let editor = self.editor.read(cx);
        let style = window.text_style();
        let font_size = px(editor.font_size);
        let line_height = px((editor.font_size * 1.5).round()).max(px(1.));
        let line_count = editor.line_count();
        let digits = line_count.to_string().len().max(2);
        let show_gutter = f32::from(bounds.size.width) >= 180.;
        let char_w = editor.font_size * 0.602;
        let gutter = if show_gutter {
            px((digits as f32 * char_w + 18.).round())
        } else {
            px(0.)
        };

        let cursor = editor.cursor_offset();
        let cursor_line = editor.line_of(cursor);
        let total_h = line_height * line_count as f32 + px(PAD_Y * 2.);
        let max_y = (total_h - bounds.size.height).max(px(0.));
        let mut scroll = editor.scroll;
        scroll.y = scroll.y.clamp(px(0.), max_y);

        if editor.needs_reveal {
            let cy = px(PAD_Y) + line_height * cursor_line as f32;
            let top_edge = scroll.y + px(PAD_Y);
            let bot_edge = scroll.y + bounds.size.height - px(PAD_Y);
            if cy < top_edge {
                scroll.y = (cy - px(PAD_Y)).clamp(px(0.), max_y);
            } else if cy + line_height > bot_edge {
                scroll.y = (cy + line_height - bounds.size.height + px(PAD_Y)).clamp(px(0.), max_y);
            }
        }

        let first = (((f32::from(scroll.y) - PAD_Y) / f32::from(line_height))
            .floor()
            .max(0.) as usize)
            .min(line_count);
        let visible_rows = (f32::from(bounds.size.height) / f32::from(line_height))
            .ceil()
            .max(0.) as usize
            + 2;
        let last = first.saturating_add(visible_rows).min(line_count);

        let back = if t.theme.modern { t.list } else { t.window };
        let surface = theme::over(t.button, theme::over(back, t.panel));
        let quote = quote_on(surface);

        let mut shaped_lines: Vec<(usize, ShapedLine)> =
            Vec::with_capacity(last.saturating_sub(first) + 1);
        let mut max_x = editor.last_max_x;
        let shape_one = |line_idx: usize, window: &mut Window| -> ShapedLine {
            let range = editor.line_range(line_idx);
            let line_str = &editor.content[range.clone()];
            let inks = editor
                .line_inks
                .get(line_idx)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let marked = editor.marked_range.as_ref().and_then(|m| {
                let s = m.start.max(range.start);
                let e = m.end.min(range.end);
                (s < e).then(|| s - range.start..e - range.start)
            });
            let runs = build_runs(line_str.len(), inks, marked, &style, t.soft, quote);
            window
                .text_system()
                .shape_line(SharedString::from(line_str.to_owned()), font_size, &runs, None)
        };

        let mut cursor_x = px(0.);
        let mut cursor_shaped_here = false;
        for (idx, &line_start) in editor
            .line_starts
            .iter()
            .enumerate()
            .take(last)
            .skip(first)
        {
            let shaped = shape_one(idx, window);
            if shaped.width > max_x {
                max_x = shaped.width;
            }
            if idx == cursor_line {
                let col = cursor - line_start;
                cursor_x = shaped.x_for_index(col);
                cursor_shaped_here = true;
            }
            shaped_lines.push((idx, shaped));
        }
        if !cursor_shaped_here && editor.needs_reveal {
            let shaped = shape_one(cursor_line, window);
            if shaped.width > max_x {
                max_x = shaped.width;
            }
            let col = cursor - editor.line_starts[cursor_line];
            cursor_x = shaped.x_for_index(col);
            shaped_lines.push((cursor_line, shaped));
        }

        let view_w = (bounds.size.width - gutter - px(PAD_X * 2. + SCROLLBAR_W)).max(px(0.));
        let max_x_scroll = (max_x - view_w).max(px(0.));
        if editor.needs_reveal {
            if cursor_x < scroll.x {
                scroll.x = cursor_x;
            } else if cursor_x > scroll.x + view_w {
                scroll.x = cursor_x - view_w;
            }
        }
        scroll.x = scroll.x.clamp(px(0.), max_x_scroll);

        let text_left = bounds.left() + gutter + px(PAD_X) - scroll.x;
        let sel = editor.selected_range.clone();
        let sel_bg = Rgba {
            a: 0.3,
            ..t.accent
        };

        let mut painted = Vec::with_capacity(last.saturating_sub(first));
        let mut current_line = None;
        let mut cursor_quad = None;

        for (idx, shaped) in &shaped_lines {
            if *idx < first || *idx >= last {
                continue;
            }
            let idx = *idx;
            let top = bounds.top() + px(PAD_Y) + line_height * idx as f32 - scroll.y;
            if idx == cursor_line && sel.is_empty() {
                current_line = Some(fill(
                    Bounds::new(
                        point(bounds.left(), top),
                        size(bounds.size.width, line_height),
                    ),
                    theme::part(t.ink, 0.04),
                ));
                cursor_quad = Some(fill(
                    Bounds::new(
                        point(text_left + cursor_x, top + px(1.)),
                        size(px(2.), (line_height - px(2.)).max(px(1.))),
                    ),
                    t.accent,
                ));
            }
            let range = editor.line_range(idx);
            let line_end_with_nl = editor
                .line_starts
                .get(idx + 1)
                .copied()
                .unwrap_or(editor.content.len());
            let selection = if !sel.is_empty() && sel.start < line_end_with_nl && sel.end > range.start {
                let s = sel.start.max(range.start) - range.start;
                let e = sel.end.min(range.end) - range.start;
                let x0 = text_left + shaped.x_for_index(s);
                let mut x1 = text_left + shaped.x_for_index(e);
                if sel.end > range.end {
                    x1 += px(char_w);
                }
                let x0 = x0.max(bounds.left() + gutter);
                let x1 = x1.min(bounds.right());
                (x1 > x0).then(|| {
                    fill(
                        Bounds::from_corners(point(x0, top), point(x1, top + line_height)),
                        sel_bg,
                    )
                })
            } else {
                None
            };
            let number = show_gutter.then(|| {
                let label = format!("{:>digits$}", idx + 1);
                let color: Hsla = if idx == cursor_line { t.soft } else { t.faint }.into();
                let run = TextRun {
                    len: label.len(),
                    font: style.font(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                window
                    .text_system()
                    .shape_line(SharedString::from(label), font_size, &[run], None)
            });
            painted.push(PaintedLine {
                number,
                text: shaped.clone(),
                top,
                selection,
            });
        }

        let scrollbar = (max_y > px(0.)).then(|| {
            let track_h = (bounds.size.height - px(8.)).max(px(1.));
            let thumb_h = (track_h * (bounds.size.height / total_h)).max(px(24.)).min(track_h);
            let ratio = f32::from(scroll.y) / f32::from(max_y);
            let thumb_y = bounds.top() + px(4.) + (track_h - thumb_h) * ratio;
            fill(
                Bounds::new(
                    point(bounds.right() - px(SCROLLBAR_W + 2.), thumb_y),
                    size(px(SCROLLBAR_W), thumb_h),
                ),
                theme::part(t.ink, if t.dark { 0.24 } else { 0.2 }),
            )
            .corner_radii(Corners::all(px(SCROLLBAR_W / 2.)))
        });

        EditorPrepaint {
            scroll,
            gutter,
            line_height,
            max_x,
            lines: painted,
            current_line,
            cursor: cursor_quad,
            scrollbar,
            shaped_cache: shaped_lines,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.editor.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );
        let t = look();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(bg) = prepaint.current_line.take() {
                window.paint_quad(bg);
            }
            let text_bounds = Bounds::new(
                point(bounds.left() + prepaint.gutter, bounds.top()),
                size((bounds.size.width - prepaint.gutter).max(px(0.)), bounds.size.height),
            );
            let text_left = bounds.left() + prepaint.gutter + px(PAD_X) - prepaint.scroll.x;
            window.with_content_mask(Some(ContentMask { bounds: text_bounds }), |window| {
                for line in &prepaint.lines {
                    if let Some(sel) = line.selection.clone() {
                        window.paint_quad(sel);
                    }
                    let _ = line.text.paint(
                        point(text_left, line.top),
                        prepaint.line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
                if focus_handle.is_focused(window)
                    && let Some(cursor) = prepaint.cursor.take()
                {
                    window.paint_quad(cursor);
                }
            });
            if prepaint.gutter > px(0.) {
                let divider_x = bounds.left() + prepaint.gutter - px(1.);
                window.paint_quad(fill(
                    Bounds::new(
                        point(divider_x, bounds.top()),
                        size(px(1.), bounds.size.height),
                    ),
                    theme::part(t.line, 0.7),
                ));
                for line in &prepaint.lines {
                    if let Some(num) = &line.number {
                        let _ = num.paint(
                            point(bounds.left() + px(8.), line.top),
                            prepaint.line_height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
            }
            if let Some(bar) = prepaint.scrollbar.take() {
                window.paint_quad(bar);
            }
        });

        let shaped = std::mem::take(&mut prepaint.shaped_cache);
        let scroll = prepaint.scroll;
        let gutter = prepaint.gutter;
        let line_height = prepaint.line_height;
        let max_x = prepaint.max_x;
        self.editor.update(cx, |editor, _| {
            editor.scroll = scroll;
            editor.needs_reveal = false;
            editor.last_bounds = Some(bounds);
            editor.last_gutter = gutter;
            editor.last_line_height = line_height;
            editor.last_max_x = max_x;
            editor.last_shaped = shaped;
        });
    }
}

impl Render for TextEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("file-editor")
            .key_context("TextEditor")
            .track_focus(&self.focus_handle)
            .role(Role::TextInput)
            .aria_label(tr("Edit File"))
            .size_full()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .font_family(theme::MONO)
            .text_size(px(self.font_size))
            .text_color(look().ink)
            .on_action(cx.listener(Self::go))
            .on_action(cx.listener(Self::erase))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::insert_newline))
            .on_action(cx.listener(Self::insert_tab))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::cancel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_down))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
            .child(EditorElement {
                editor: cx.entity(),
            })
    }
}

impl Focusable for TextEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn build_runs(
    len: usize,
    inks: &[(Range<usize>, Ink)],
    marked: Option<Range<usize>>,
    style: &TextStyle,
    soft: Rgba,
    quote: Rgba,
) -> Vec<TextRun> {
    if len == 0 {
        return vec![];
    }
    let mut cuts = Vec::with_capacity(inks.len() * 2 + 4);
    cuts.push(0);
    cuts.push(len);
    for (r, _) in inks {
        cuts.push(r.start.min(len));
        cuts.push(r.end.min(len));
    }
    if let Some(m) = &marked {
        cuts.push(m.start.min(len));
        cuts.push(m.end.min(len));
    }
    cuts.sort_unstable();
    cuts.dedup();
    let base_font = style.font();
    let mut runs = Vec::with_capacity(cuts.len());
    for pair in cuts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a >= b {
            continue;
        }
        let ink = inks
            .iter()
            .find(|(r, _)| r.start <= a && b <= r.end)
            .map(|(_, ink)| *ink);
        let mut font = base_font.clone();
        let color = match ink {
            Some(Ink::Comment) => soft.into(),
            Some(Ink::Quote) => quote.into(),
            Some(Ink::Word) => {
                font.weight = FontWeight::BOLD;
                style.color
            }
            None => style.color,
        };
        let is_marked = marked
            .as_ref()
            .is_some_and(|m| m.start <= a && b <= m.end);
        runs.push(TextRun {
            len: b - a,
            font,
            color,
            background_color: None,
            underline: is_marked.then_some(UnderlineStyle {
                color: Some(color),
                thickness: px(1.),
                wavy: false,
            }),
            strikethrough: None,
        });
    }
    runs
}

fn word_boundary(text: &str, from: usize, back: bool) -> usize {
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

pub fn dispatch_edit(cmd: &str, w: &mut Window, cx: &mut App) -> bool {
    let action: Box<dyn Action> = match cmd {
        "Undo" => Box::new(Undo),
        "Redo" => Box::new(Redo),
        "Cut" => Box::new(Cut),
        "Copy" => Box::new(Copy),
        "Paste" => Box::new(Paste),
        "Select All" => Box::new(SelectAll),
        _ => return false,
    };
    w.dispatch_action(action, cx);
    true
}

pub fn bind(cx: &mut App) {
    let context = Some("TextEditor");
    let go = |dir, select| Go { dir, select };
    for (key, shifted, dir) in [
        ("left", "shift-left", Move::Left),
        ("right", "shift-right", Move::Right),
        ("alt-left", "shift-alt-left", Move::WordLeft),
        ("alt-right", "shift-alt-right", Move::WordRight),
        ("cmd-left", "shift-cmd-left", Move::LineStart),
        ("cmd-right", "shift-cmd-right", Move::LineEnd),
        ("up", "shift-up", Move::Up),
        ("down", "shift-down", Move::Down),
        ("pageup", "shift-pageup", Move::PageUp),
        ("pagedown", "shift-pagedown", Move::PageDown),
        ("cmd-up", "shift-cmd-up", Move::DocStart),
        ("cmd-down", "shift-cmd-down", Move::DocEnd),
        ("home", "shift-home", Move::DocStart),
        ("end", "shift-end", Move::DocEnd),
        ("ctrl-b", "shift-ctrl-b", Move::Left),
        ("ctrl-f", "shift-ctrl-f", Move::Right),
        ("ctrl-p", "shift-ctrl-p", Move::Up),
        ("ctrl-n", "shift-ctrl-n", Move::Down),
        ("ctrl-a", "shift-ctrl-a", Move::LineStart),
        ("ctrl-e", "shift-ctrl-e", Move::LineEnd),
    ] {
        cx.bind_keys([
            KeyBinding::new(key, go(dir, false), context),
            KeyBinding::new(shifted, go(dir, true), context),
        ]);
    }
    for (key, reach, back) in [
        ("backspace", EraseReach::Letter, true),
        ("shift-backspace", EraseReach::Letter, true),
        ("alt-backspace", EraseReach::Word, true),
        ("cmd-backspace", EraseReach::Line, true),
        ("delete", EraseReach::Letter, false),
        ("alt-delete", EraseReach::Word, false),
        ("ctrl-h", EraseReach::Letter, true),
        ("ctrl-d", EraseReach::Letter, false),
        ("ctrl-k", EraseReach::Line, false),
    ] {
        cx.bind_keys([KeyBinding::new(key, Erase { reach, back }, context)]);
    }
    cx.bind_keys([
        KeyBinding::new("enter", InsertNewline, context),
        KeyBinding::new("shift-enter", InsertNewline, context),
        KeyBinding::new("tab", InsertTab, context),
        KeyBinding::new("cmd-s", Save, context),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("cmd-a", SelectAll, context),
        KeyBinding::new("cmd-z", Undo, context),
        KeyBinding::new("shift-cmd-z", Redo, context),
        KeyBinding::new("cmd-v", Paste, context),
        KeyBinding::new("cmd-c", Copy, context),
        KeyBinding::new("cmd-x", Cut, context),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, context),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn editable_decode_preserves_line_endings_and_bom() {
        let crlf = decode_editable(b"\xEF\xBB\xBFone\r\ntwo\r\n").unwrap();
        assert_eq!(crlf.content, "one\ntwo\n");
        assert_eq!(crlf.line_ending, "\r\n");
        assert_eq!(crlf.encoding, Encoding::Utf8 { bom: true });

        let empty = decode_editable(b"").unwrap();
        assert_eq!(empty.content, "");
        assert_eq!(empty.line_ending, "\n");
        assert_eq!(empty.encoding, Encoding::Utf8 { bom: false });

        let tabbed = decode_editable(b"\tindented\nplain\n").unwrap();
        assert!(tabbed.use_tabs);

        // UTF-16LE with BOM decodes strictly and preserves encoding; non-UTF-8
        // lossy encodings (like raw Windows-1252) are refused to avoid corrupting them.
        let mut utf16 = vec![0xFF, 0xFE];
        for u in "hola\r\n".encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        let wide = decode_editable(&utf16).unwrap();
        assert_eq!(wide.content, "hola\n");
        assert_eq!(wide.line_ending, "\r\n");
        assert_eq!(wide.encoding, Encoding::Utf16Le { bom: true });
        assert!(decode_editable(b"Caf\xE9").is_none());
        assert!(decode_editable(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").is_none());
    }

    #[::core::prelude::v1::test]
    fn runs_cover_the_whole_line_without_gaps() {
        let style = TextStyle::default();
        let inks = [(0..3, Ink::Word), (6..11, Ink::Quote)];
        let runs = build_runs(
            12,
            &inks,
            Some(2..7),
            &style,
            rgb(0x888888),
            rgb(0x0066CC),
        );
        let total: usize = runs.iter().map(|r| r.len).sum();
        assert_eq!(total, 12);
        assert!(runs.iter().all(|r| r.len > 0));
    }

    #[::core::prelude::v1::test]
    fn save_preserves_symlinks_and_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("found-editor-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.txt");
        let link = dir.join("link.txt");
        std::fs::write(&real, "before\n").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        save(&link, b"after\n").unwrap();
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert_eq!(std::fs::read(&real).unwrap(), b"after\n");
        assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o640);
        // No leftover temp file in directory.
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
