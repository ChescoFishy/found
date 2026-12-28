//! The first lines of a file, if it is text. Only a small part is ever read,
//! and never one that is still in iCloud or waiting for someone to write it.
use super::code::{self, Ink};
use super::diff::Part;
use found_core::content::Needle;
use std::{
    io::Read,
    ops::Range,
    path::Path,
    sync::{Arc, Mutex},
};
use unicode_segmentation::UnicodeSegmentation;

/// How much is read, how many lines are kept and how long one may get. What
/// is beyond nobody reads in a preview.
const BYTES: usize = 64 << 10;
const LINES: usize = 400;
const WIDE: usize = 400;
/// Lines before the first one with what was looked for.
const ABOVE: usize = 8;
/// How much is looked through for what a search found.
const LOOKED: usize = 1 << 20;
/// A paragraph is one line to a file.
const PARAGRAPH: usize = 4000;

pub struct Line {
    pub text: gpui::SharedString,
    pub inks: Vec<(Range<usize>, Ink)>,
    /// Where what was looked for is.
    pub hits: Vec<Range<usize>>,
    /// Words that go on below when there is no more room, unlike code.
    flows: bool,
    /// What became of it, where a change is on show.
    pub part: Option<Part>,
}
impl Line {
    pub fn changed(text: String, inks: Vec<(Range<usize>, Ink)>, part: Part) -> Self {
        Self {
            text: text.into(),
            inks,
            hits: vec![],
            flows: false,
            part: Some(part),
        }
    }
}
/// What one row shows: a line, or as much of it as fits.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub line: usize,
    pub part: Range<usize>,
    /// How many letters further in it starts, below the words of a list.
    pub inset: usize,
}
#[derive(Default)]
pub struct Rows {
    pub all: Vec<Row>,
    /// The one that takes the most room, by its place.
    pub widest: usize,
}
#[derive(Default)]
pub struct Text {
    pub lines: Vec<Line>,
    /// The file goes on after these.
    pub more: bool,
    /// How many lines come before these.
    pub skipped: usize,
    /// The rows for the last width they were asked for, in letters.
    rows: Mutex<Option<(usize, Arc<Rows>)>>,
}
impl Text {
    fn new(text: &str, cut: bool, name: &str, wanted: &[Needle]) -> Option<Self> {
        // Files from before Mac OS X end their lines like this.
        let old = !text.contains('\n') && text.contains('\r');
        let mut all = text.split(if old { '\r' } else { '\n' }).peekable();
        let mut painter = code::Painter::new(name);
        let wide = if painter.is_prose() { PARAGRAPH } else { WIDE };
        let mut lines = vec![];
        let mut more = cut;
        while let Some(line) = all.next() {
            let last = all.peek().is_none();
            // Where reading stopped, the last line is only a part of one.
            if cut && last && !lines.is_empty() {
                break;
            }
            lines.push(tidy(line, wide))
        }
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        if lines.is_empty() {
            return None;
        }
        // What was found is among the first lines, or a little below the top.
        let hit = |line: &String| wanted.iter().any(|w| w.find(line.as_bytes()).is_some());
        let first = lines.iter().position(hit).unwrap_or(0);
        let skipped = if first + ABOVE < LINES {
            0
        } else {
            first - ABOVE
        };
        more |= lines.len() - skipped > LINES;
        lines.truncate(skipped + LINES);
        let lines = lines.into_iter().map(|line| Line {
            inks: painter.line(&line),
            hits: hits(&line, wanted),
            flows: painter.flows(&line),
            text: line.into(),
            part: None,
        });
        Some(Self {
            // Those before are gone through for their open quotes and comments.
            lines: lines.collect::<Vec<_>>().split_off(skipped),
            more,
            skipped,
            rows: Mutex::default(),
        })
    }
    pub fn of(lines: Vec<Line>, more: bool) -> Self {
        Self {
            lines,
            more,
            ..Default::default()
        }
    }
    /// The first line with what was looked for.
    pub fn hit(&self) -> Option<usize> {
        self.lines.iter().position(|l| !l.hits.is_empty())
    }
    /// The rows for a room that is so many letters wide.
    pub fn rows(&self, letters: usize) -> Arc<Rows> {
        let mut last = self.rows.lock().unwrap();
        if let Some((_, rows)) = last.as_ref().filter(|(l, _)| *l == letters) {
            return rows.clone();
        }
        let mut all = vec![];
        for (n, line) in self.lines.iter().enumerate() {
            let room = if line.flows { letters } else { usize::MAX };
            flow(&line.text, room, |part, inset| {
                all.push(Row {
                    line: n,
                    part,
                    inset,
                })
            })
        }
        let long = |row: &Row| {
            let text = &self.lines[row.line].text[row.part.clone()];
            row.inset + text.chars().count()
        };
        let widest = (0..all.len()).max_by_key(|i| long(&all[*i])).unwrap_or(0);
        let rows = Arc::new(Rows { all, widest });
        *last = Some((letters, rows.clone()));
        rows
    }
}
/// Everywhere these are in a line, from left to right and none over another.
fn hits(line: &str, wanted: &[Needle]) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = vec![];
    for w in wanted {
        let mut at = 0;
        while let Some(n) = w.find(&line.as_bytes()[at..]) {
            all.push(at + n..at + n + w.len());
            at += n + w.len()
        }
    }
    all.sort_unstable_by_key(|r| (r.start, r.end));
    all.dedup_by(|next, kept| {
        let joins = next.start < kept.end;
        if joins {
            kept.end = kept.end.max(next.end)
        }
        joins
    });
    all
}
/// Breaks a line between words, or inside one that is longer than the room.
fn flow(text: &str, room: usize, mut row: impl FnMut(Range<usize>, usize)) {
    let room = room.max(8);
    if text.len() <= room {
        return row(0..text.len(), 0);
    }
    let ascii = text.is_ascii();
    let hanging = hang(text).min(room / 2);
    let mut start = 0;
    let mut inset = 0;
    loop {
        let rest = &text[start..];
        let width = room - inset;
        let end = if ascii {
            width
        } else {
            // A combining mark belongs to the letter on the preceding row.
            rest.grapheme_indices(true)
                .nth(width)
                .map_or(rest.len(), |(i, _)| i)
        };
        if end >= rest.len() {
            return row(start..text.len(), inset);
        }
        // The gap may be right after the last letter that fits.
        let begins = rest.len() - rest.trim_start().len();
        let gap = rest[begins..]
            .char_indices()
            .take_while(|(at, _)| begins + at <= end)
            .filter(|(_, c)| *c == ' ')
            .last()
            .map(|(at, _)| begins + at);
        let end = gap.unwrap_or(end);
        row(start..start + rest[..end].trim_end().len(), inset);
        start += end;
        start += text[start..].len() - text[start..].trim_start().len();
        if start == text.len() {
            return;
        }
        inset = hanging;
    }
}
/// How far in the words of a line start, after the mark of a list or a quote.
fn hang(text: &str) -> usize {
    let words = text.trim_start();
    let before = text.chars().count() - words.chars().count();
    let mark = words.split(' ').next().unwrap_or_default();
    let digits = mark.trim_end_matches(['.', ')']);
    let numbered = digits.len() + 1 == mark.len()
        && digits.len() <= 3
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit());
    let marked = matches!(mark, "-" | "*" | "+" | ">" | "•") || numbered;
    before + if marked { mark.chars().count() + 1 } else { 0 }
}

/// The first few lines as one piece, for a small sheet among the icons.
#[derive(Clone)]
pub struct Start {
    pub text: gpui::SharedString,
    pub inks: Vec<(Range<usize>, Ink)>,
}
pub fn start(path: &Path) -> Option<Start> {
    Some(shorten(&read(path, &[])?))
}
fn shorten(text: &Text) -> Start {
    let (most, wide) = (20, 40);
    let mut out = String::new();
    let mut inks = vec![];
    for line in text.lines.iter().take(most) {
        let from = out.len();
        let end = line.text.char_indices().nth(wide).map(|(at, _)| at);
        let end = end.unwrap_or(line.text.len());
        let kept = line.inks.iter().filter(|(range, _)| range.start < end);
        inks.extend(kept.map(|(r, ink)| (from + r.start..from + r.end.min(end), *ink)));
        out.push_str(&line.text[..end]);
        out.push('\n')
    }
    out.pop();
    Start {
        text: out.into(),
        inks,
    }
}

/// Tabs become spaces, and what would hide or turn the text around is shown.
pub fn tidy(line: &str, most: usize) -> String {
    let mut out = String::with_capacity(line.len().min(most * 2));
    let mut wide = 0;
    for c in line.trim_end().chars() {
        if wide >= most {
            out.push('…');
            break;
        }
        match c {
            '\t' => {
                let step = 4 - wide % 4;
                out.extend(std::iter::repeat_n(' ', step));
                wide += step;
                continue;
            }
            // Source with these in it can do something else than it seems to.
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => out.push('\u{FFFD}'),
            '\u{FEFF}' => continue,
            c if c.is_control() => continue,
            c => out.push(c),
        }
        wide += 1
    }
    out
}

/// Bytes as text, or nothing if they don't look like any. `cut` says that the
/// file goes on, so its last letter may be incomplete.
pub fn decode(bytes: &[u8], cut: bool) -> Option<String> {
    let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let units = bytes.as_chunks::<2>().0.iter().map(|pair| read(*pair));
        let text: String = char::decode_utf16(units)
            .map(|c| c.unwrap_or('\u{FFFD}'))
            .collect();
        // Any two bytes make a letter of some script, so guessing has to show.
        let odd = text.chars().filter(|c| *c == '\u{FFFD}').count();
        (odd * 50 <= text.len()).then_some(text)
    };
    let text = match bytes {
        [] => return None,
        // Four bytes to a letter, which nothing writes by itself.
        [0xFF, 0xFE, 0, 0, ..] => return None,
        [0xEF, 0xBB, 0xBF, rest @ ..] => utf8(rest, cut)?,
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes)?,
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes)?,
        // Text to a program, but not to anyone reading it.
        _ if [&b"%PDF"[..], b"%!PS", b"{\\rtf"]
            .iter()
            .any(|start| bytes.starts_with(start)) =>
        {
            return None;
        }
        _ if bytes.contains(&0) => {
            // Without a mark, Latin text in two bytes has every other one empty.
            let empty = |from: usize| {
                let all = bytes.iter().skip(from).step_by(2);
                let none = all.clone().filter(|b| **b == 0).count();
                none * 10 / all.count().max(1)
            };
            match (empty(0), empty(1)) {
                (0, 7..) => wide(bytes, u16::from_le_bytes)?,
                (7.., 0) => wide(bytes, u16::from_be_bytes)?,
                _ => return None,
            }
        }
        _ => utf8(bytes, cut).or_else(|| western(bytes))?,
    };
    let strange = |c: &char| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x0C' | '\x1B');
    let odd = text.chars().filter(strange).count();
    (odd * 50 <= text.len() && !text.trim().is_empty()).then_some(text)
}
fn utf8(bytes: &[u8], cut: bool) -> Option<String> {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) if cut && e.error_len().is_none() => {
            std::str::from_utf8(&bytes[..e.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    Some(text.to_owned())
}
/// What Windows wrote before Unicode, and most of what other systems did.
fn western(bytes: &[u8]) -> Option<String> {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž',
        '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}',
        'ž', 'Ÿ',
    ];
    let high = bytes.iter().filter(|b| **b >= 0x80).count();
    (high * 4 <= bytes.len()).then(|| {
        bytes
            .iter()
            .map(|b| match b {
                0x80..=0x9F => HIGH[usize::from(b - 0x80)],
                b => char::from(*b),
            })
            .collect()
    })
}

/// The contents are still somewhere else, and reading would bring them here.
pub fn is_away(path: &Path) -> bool {
    use std::os::macos::fs::MetadataExt;
    const DATALESS: u32 = 0x4000_0000;
    path.metadata().is_ok_and(|m| m.st_flags() & DATALESS != 0)
}
/// Reads the disk: never call it on the main thread.
pub fn read(path: &Path, wanted: &[Needle]) -> Option<Text> {
    use std::os::unix::fs::OpenOptionsExt;
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    // A drawing made of text is still a drawing.
    if name.ends_with(".svg") || is_away(path) {
        return None;
    }
    let _unnoticed = found_core::sys::Unnoticed::new();
    let file = std::fs::OpenOptions::new()
        .read(true)
        // Opening a pipe would wait for its other end.
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let about = file.metadata().ok()?;
    if !about.is_file() {
        return None;
    }
    let most = if wanted.is_empty() { BYTES } else { LOOKED };
    let mut bytes = Vec::with_capacity(most.min(about.len() as usize) + 1);
    file.take(most as u64 + 1).read_to_end(&mut bytes).ok()?;
    let cut = bytes.len() > most;
    bytes.truncate(most);
    Text::new(&decode(&bytes, cut)?, cut, &name, wanted)
}
/// Decodes already-read bytes as a text preview, trimming to the preview cap.
pub fn from_bytes(bytes: &[u8], cut: bool, path: &Path, wanted: &[Needle]) -> Option<Text> {
    let name = crate::name(path).to_lowercase();
    if name.ends_with(".svg") {
        return None;
    }
    let most = if wanted.is_empty() { BYTES } else { LOOKED };
    let cut = cut || bytes.len() > most;
    let bytes = &bytes[..bytes.len().min(most)];
    Text::new(&decode(bytes, cut)?, cut, &name, wanted)
}
/// The same for a file in an archive, or why it can't be read there.
pub fn read_packed(
    path: &Path,
    wanted: &[Needle],
    stop: &crate::archive::Stop,
) -> std::io::Result<Option<Text>> {
    let name = crate::name(path).to_lowercase();
    if name.ends_with(".svg") {
        return Ok(None);
    }
    let most = if wanted.is_empty() { BYTES } else { LOOKED };
    let (bytes, cut) = crate::archive::head(path, most, stop)?;
    let text = decode(&bytes, cut);
    Ok(text.and_then(|text| Text::new(&text, cut, &name, wanted)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lines(text: &str) -> Vec<String> {
        let text = Text::new(text, false, "a.txt", &[]).unwrap();
        text.lines.iter().map(|l| l.text.to_string()).collect()
    }
    #[::core::prelude::v1::test]
    fn text_is_read_however_it_was_written() {
        let said = "Año “uno”\n";
        assert_eq!(decode(said.as_bytes(), false).as_deref(), Some(said));
        let mut marked = vec![0xEF, 0xBB, 0xBF];
        marked.extend(said.as_bytes());
        assert_eq!(decode(&marked, false).as_deref(), Some(said));
        let little: Vec<u8> = said.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let big: Vec<u8> = said.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let with = |mark: [u8; 2], rest: &[u8]| [&mark[..], rest].concat();
        assert_eq!(decode(&with([0xFF, 0xFE], &little), false).unwrap(), said);
        assert_eq!(decode(&with([0xFE, 0xFF], &big), false).unwrap(), said);
        // Without a mark, as some Windows programs leave it.
        let plain = "plain words\r\n";
        let little: Vec<u8> = plain.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&little, false).unwrap(), plain);
        assert_eq!(
            decode(b"Caf\xE9 \x93quoted\x94", false).unwrap(),
            "Café “quoted”"
        );
    }
    #[::core::prelude::v1::test]
    fn what_is_not_text_is_left_alone() {
        assert!(decode(b"", false).is_none());
        assert!(decode(b" \n\n", false).is_none());
        assert!(decode(&[0; 4096], false).is_none());
        assert!(decode(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", false).is_none());
        assert!(decode(b"%PDF-1.7\n1 0 obj", false).is_none());
        assert!(decode(b"\xCF\xFA\xED\xFE\x0C\0\0\x01\0\0\0\0", false).is_none());
        // Packed bytes that happen to have no zero among them.
        let packed: Vec<u8> = (0..600u32).map(|i| (i * 7919 % 255 + 1) as u8).collect();
        assert!(decode(&packed, false).is_none());
    }
    #[::core::prelude::v1::test]
    fn a_letter_cut_in_half_does_not_spoil_the_rest() {
        let bytes = "todo está".as_bytes();
        let part = &bytes[..bytes.len() - 1];
        assert_eq!(decode(part, true).unwrap(), "todo est");
        // At the end of a whole file it is another way of writing.
        assert_ne!(decode(part, false).unwrap(), "todo est");
    }
    #[::core::prelude::v1::test]
    fn lines_are_short_and_say_what_they_hide() {
        assert_eq!(lines("a\r\n\tb\n\n\n"), ["a", "    b"]);
        assert_eq!(lines("one\rtwo"), ["one", "two"]);
        assert_eq!(lines("ab\tc"), ["ab  c"]);
        assert_eq!(lines("if \u{202E}x"), ["if \u{FFFD}x"]);
        let long = lines(&"x".repeat(5000));
        assert_eq!(long[0].chars().count(), PARAGRAPH + 1);
        let long = Text::new(&"x".repeat(5000), false, "a.rs", &[]).unwrap();
        assert_eq!(long.lines[0].text.chars().count(), WIDE + 1);
        let many = Text::new(&"x\n".repeat(LINES + 5), false, "a", &[]).unwrap();
        assert!(many.more && many.lines.len() == LINES);
        let whole = Text::new(&"x\n".repeat(LINES), false, "a", &[]).unwrap();
        assert!(!whole.more && whole.lines.len() == LINES);
        let cut = Text::new("whole\npar", true, "a", &[]).unwrap();
        assert!(cut.more && cut.lines.len() == 1);
    }
    #[::core::prelude::v1::test]
    fn what_was_looked_for_is_on_show() {
        let wanted = [Needle::new("orbit").unwrap(), Needle::new("bits").unwrap()];
        let text = "/* a\n".to_owned() + &"x\n".repeat(1000) + "an Orbit, Orbits\n*/\nend\n";
        let text = Text::new(&text, false, "a.rs", &wanted).unwrap();
        assert_eq!((text.skipped, text.hit()), (1001 - ABOVE, Some(ABOVE)));
        let line = &text.lines[ABOVE];
        assert_eq!(line.hits, [3..8, 10..16]);
        // Still inside the comment that began far above.
        assert_eq!(line.inks, [(0..16, Ink::Comment)]);
        assert!(!text.more && text.lines.len() == ABOVE + 3);
        let near = Text::new("a\nb orbit", false, "a.rs", &wanted).unwrap();
        assert_eq!((near.skipped, near.hit()), (0, Some(1)));
        let none = Text::new("a", false, "a.rs", &wanted).unwrap();
        assert_eq!((none.skipped, none.hit()), (0, None));
    }
    fn rows(text: &str, name: &str, letters: usize) -> Vec<String> {
        let text = Text::new(text, false, name, &[]).unwrap();
        let rows = text.rows(letters);
        let shown = |r: &Row| " ".repeat(r.inset) + &text.lines[r.line].text[r.part.clone()];
        rows.all.iter().map(shown).collect()
    }
    #[::core::prelude::v1::test]
    fn words_go_on_below_and_code_does_not() {
        let said = "one two three four";
        assert_eq!(rows(said, "a.md", 9), ["one two", "three", "four"]);
        assert_eq!(rows(said, "readme", 8), ["one two", "three", "four"]);
        assert_eq!(rows(said, "a.rs", 9), [said]);
        assert_eq!(rows(said, "a.csv", 9), [said]);
        // Exactly as much as there is room for.
        assert_eq!(rows("12345678", "a.txt", 8), ["12345678"]);
        assert_eq!(rows("12345678 9", "a.txt", 8), ["12345678", "9"]);
        // Longer than the room, and letters of more than one byte.
        assert_eq!(rows("ñandúñandú é", "a.txt", 8), ["ñandúñan", "dú é"]);
        // Below the words of a list, not below its mark.
        assert_eq!(rows("- one two three", "a.md", 9), ["- one two", "  three"]);
        assert_eq!(rows("12. one two", "a.md", 9), ["12. one", "    two"]);
        assert_eq!(rows("a\n\nb", "a.md", 9), ["a", "", "b"]);
        // Code and tables in Markdown stay as they are.
        let code = "```\nlet a = 1 + 2;\n```\n| a | b | c |";
        assert_eq!(rows(code, "a.md", 9), code.split('\n').collect::<Vec<_>>());
    }
    #[::core::prelude::v1::test]
    fn a_wrap_keeps_accents_and_joined_emoji_together() {
        for letter in ["e\u{301}", "👩‍💻"] {
            let line = format!("1234567{letter}abc");
            assert_eq!(
                rows(&line, "a.txt", 8),
                [format!("1234567{letter}"), "abc".into()]
            );
        }
    }
    #[::core::prelude::v1::test]
    fn no_width_loses_a_word() {
        let said =
            "  - Año nuevo, vida nueva:   https://example.com/a/long/one 日本語のテキスト fin.";
        for letters in 0..90 {
            let text = Text::new(said, false, "a.md", &[]).unwrap();
            let rows = text.rows(letters);
            let all: String = rows.all.iter().map(|r| &said[r.part.clone()]).collect();
            let bare = |s: &str| s.replace(' ', "");
            assert_eq!(bare(&all), bare(said), "{letters}");
            for r in &rows.all {
                let long = r.inset + said[r.part.clone()].chars().count();
                assert!(long <= letters.max(8), "{letters}: {long}")
            }
        }
    }
    #[::core::prelude::v1::test]
    fn a_small_sheet_keeps_colors_on_their_words() {
        let long = format!("let a = \"{}\";\n// é", "ü".repeat(60));
        let start = shorten(&Text::new(&long, false, "a.rs", &[]).unwrap());
        let words: Vec<_> = start
            .inks
            .iter()
            .map(|(r, _)| &start.text[r.clone()])
            .collect();
        assert_eq!(words[0], "let");
        assert_eq!(words[1], format!("\"{}", "ü".repeat(31)));
        assert_eq!(words[2], "// é");
    }
    #[::core::prelude::v1::test]
    fn only_files_are_read_and_never_waited_for() {
        let dir = std::env::temp_dir().join(format!("found-text-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pipe = dir.join("pipe");
        let c = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        assert!(read(&pipe, &[]).is_none() && read(&dir, &[]).is_none());
        let big = dir.join("big.log");
        std::fs::write(&big, "a line of it\n".repeat(200_000)).unwrap();
        let text = read(&big, &[]).unwrap();
        assert!(text.more && text.lines.len() == LINES);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
