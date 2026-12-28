//! What a command says, as lines of text. It believes it talks to a terminal,
//! so what is meant for one, like colors and lines written over, is taken care
//! of here.
use gpui::SharedString;
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

/// As wide as terminals always were. The command is told, and breaks its lines
/// there itself.
pub const COLUMNS: usize = 80;
/// A server can go on for days; nobody reads further back than this.
const MOST: usize = 5000;

/// Shared between the background PTY reader thread and the UI thread.
#[derive(Default)]
pub struct Output {
    pub log: Mutex<Log>,
    version: AtomicU64,
    has_address: AtomicBool,
}
impl Output {
    pub fn read(&self, bytes: &[u8]) {
        let mut log = self.log.lock().unwrap();
        let had_addr = log.address.is_some();
        log.read(bytes);
        let got_addr = !had_addr && log.address.is_some();
        drop(log);
        if got_addr {
            self.has_address.store(true, Ordering::Release);
        }
        self.version.fetch_add(1, Ordering::Release);
    }
    pub fn close(&self) {
        let mut log = self.log.lock().unwrap();
        let had_addr = log.address.is_some();
        log.close();
        let got_addr = !had_addr && log.address.is_some();
        drop(log);
        if got_addr {
            self.has_address.store(true, Ordering::Release);
        }
        self.version.fetch_add(1, Ordering::Release);
    }
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }
    pub fn has_address(&self) -> bool {
        self.has_address.load(Ordering::Acquire)
    }
}

#[derive(Clone, Copy, Default)]
enum Escape {
    #[default]
    None,
    /// After the escape itself.
    Begun,
    /// Up to a letter, which says what it is about.
    Control {
        num: Option<usize>,
        in_first: bool,
        invalid: bool,
        len: u8,
    },
    /// A title or a link, up to a bell or another escape.
    Words,
}
pub struct Line {
    pub text: SharedString,
    /// It goes on in the next one.
    broken: bool,
}
pub struct Log {
    pub lines: VecDeque<Line>,
    now: Vec<char>,
    at: usize,
    escape: Escape,
    /// The beginning of a letter whose rest has not come yet.
    rest: [u8; 4],
    rest_len: u8,
    /// Where a server says it can be reached on this Mac.
    pub address: Option<String>,
}
impl Default for Log {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            now: Vec::with_capacity(COLUMNS),
            at: 0,
            escape: Escape::None,
            rest: [0; 4],
            rest_len: 0,
            address: None,
        }
    }
}
impl Log {
    pub fn read(&mut self, mut bytes: &[u8]) {
        while self.rest_len > 0 && !bytes.is_empty() {
            let n = self.rest_len as usize;
            let take = (4 - n).min(bytes.len());
            let mut buf = self.rest;
            buf[n..n + take].copy_from_slice(&bytes[..take]);
            let total = n + take;
            match std::str::from_utf8(&buf[..total]) {
                Ok(text) => {
                    self.rest_len = 0;
                    text.chars().for_each(|c| self.letter(c));
                    bytes = &bytes[take..];
                    break;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    if valid > 0 {
                        self.rest_len = 0;
                        std::str::from_utf8(&buf[..valid])
                            .unwrap_or_default()
                            .chars()
                            .for_each(|c| self.letter(c));
                        debug_assert!(valid >= n);
                        bytes = &bytes[valid - n..];
                        break;
                    }
                    let Some(skip) = e.error_len() else {
                        self.rest = buf;
                        self.rest_len = total as u8;
                        return;
                    };
                    self.letter('\u{FFFD}');
                    if skip >= n {
                        self.rest_len = 0;
                        bytes = &bytes[skip - n..];
                        break;
                    } else {
                        let left = n - skip;
                        self.rest.copy_within(skip..n, 0);
                        self.rest_len = left as u8;
                    }
                }
            }
        }
        let mut left = bytes;
        while !left.is_empty() {
            match std::str::from_utf8(left) {
                Ok(text) => {
                    text.chars().for_each(|c| self.letter(c));
                    break;
                }
                Err(e) => {
                    let (good, bad) = left.split_at(e.valid_up_to());
                    std::str::from_utf8(good)
                        .unwrap_or_default()
                        .chars()
                        .for_each(|c| self.letter(c));
                    let Some(skip) = e.error_len() else {
                        debug_assert!(bad.len() < 4);
                        self.rest[..bad.len()].copy_from_slice(bad);
                        self.rest_len = bad.len() as u8;
                        break;
                    };
                    self.letter('\u{FFFD}');
                    left = &bad[skip..]
                }
            }
        }
    }
    fn letter(&mut self, c: char) {
        match &mut self.escape {
            Escape::None => {}
            Escape::Begun => {
                self.escape = match c {
                    '[' => Escape::Control {
                        num: None,
                        in_first: true,
                        invalid: false,
                        len: 0,
                    },
                    ']' | 'P' | '_' | '^' => Escape::Words,
                    // One more letter follows these.
                    '(' | ')' | '#' | ' ' | '%' => Escape::Begun,
                    _ => Escape::None,
                };
                return;
            }
            Escape::Control {
                num,
                in_first,
                invalid,
                len,
            } => {
                if ('\u{40}'..='\u{7E}').contains(&c) {
                    let number = *num;
                    self.escape = Escape::None;
                    self.control(c, number)
                } else if *len < 64 {
                    *len += c.len_utf8() as u8;
                    if *in_first {
                        if c == ';' {
                            *in_first = false;
                        } else if !*invalid {
                            if c.is_ascii_digit() {
                                let digit = (c as u8 - b'0') as usize;
                                match num
                                    .unwrap_or(0)
                                    .checked_mul(10)
                                    .and_then(|n| n.checked_add(digit))
                                {
                                    Some(n) => *num = Some(n),
                                    None => {
                                        *num = None;
                                        *invalid = true;
                                    }
                                }
                            } else {
                                *num = None;
                                *invalid = true;
                            }
                        }
                    }
                } else {
                    self.escape = Escape::None
                }
                return;
            }
            Escape::Words => {
                match c {
                    '\u{7}' => self.escape = Escape::None,
                    '\u{1B}' => self.escape = Escape::Begun,
                    _ => {}
                }
                return;
            }
        }
        match c {
            '\u{1B}' => self.escape = Escape::Begun,
            '\n' => self.end(false),
            '\r' => self.at = 0,
            '\u{8}' => self.at = self.at.saturating_sub(1),
            '\t' => {
                let to = ((self.at / 8 + 1) * 8).min(COLUMNS);
                while self.at < to {
                    self.put(' ')
                }
            }
            // These can make a line say something else than it does.
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => self.put('\u{FFFD}'),
            c if c.is_control() => {}
            c => self.put(c),
        }
    }
    fn put(&mut self, c: char) {
        if self.at == COLUMNS {
            self.end(true)
        }
        while self.now.len() < self.at {
            self.now.push(' ')
        }
        match self.now.get_mut(self.at) {
            Some(old) => *old = c,
            None => self.now.push(c),
        }
        self.at += 1
    }
    fn control(&mut self, what: char, number: Option<usize>) {
        let by = number.unwrap_or(1).max(1);
        match what {
            // The rest of the line, or all of it.
            'K' if number.unwrap_or(0) == 0 => self.now.truncate(self.at),
            'K' if number == Some(2) => self.now.clear(),
            'G' => self.at = (by - 1).min(COLUMNS - 1),
            'C' => self.at = self.at.saturating_add(by).min(COLUMNS - 1),
            'D' => self.at = self.at.saturating_sub(by),
            _ => {}
        }
    }
    fn end(&mut self, broken: bool) {
        let mut text = String::with_capacity(self.now.len());
        text.extend(self.now.drain(..));
        self.at = 0;
        if self.address.is_none() {
            self.address = address(&text)
        }
        if !broken {
            text.truncate(text.trim_end().len());
        }
        let text = if text.is_empty() {
            SharedString::default()
        } else {
            SharedString::from(text)
        };
        self.lines.push_back(Line { text, broken });
        if self.lines.len() > MOST {
            self.lines.pop_front();
        }
    }
    /// The command is over: what is left is a line too.
    pub fn close(&mut self) {
        if self.rest_len > 0 {
            self.rest_len = 0;
            self.letter('\u{FFFD}')
        }
        self.escape = Escape::None;
        if !self.now.is_empty() {
            self.end(false)
        }
    }
    /// With the line that is still being written.
    pub fn count(&self) -> usize {
        self.lines.len() + usize::from(!self.now.is_empty())
    }
    pub fn line(&self, i: usize) -> SharedString {
        match self.lines.get(i) {
            Some(line) => line.text.clone(),
            None => self.now.iter().collect::<String>().into(),
        }
    }
    /// All of it, with long lines as they were.
    pub fn text(&self) -> String {
        let cap: usize = self
            .lines
            .iter()
            .map(|l| l.text.len() + usize::from(!l.broken))
            .sum::<usize>()
            + self.now.len();
        let mut out = String::with_capacity(cap);
        for line in &self.lines {
            out.push_str(&line.text);
            if !line.broken {
                out.push('\n')
            }
        }
        out.extend(&self.now);
        out
    }
}
/// The first web address in a line that leads to this Mac.
fn address(line: &str) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.');
    let mut from = 0;
    while let Some(at) = line[from..].find("http").map(|at| from + at) {
        from = at + 4;
        let all = line[at..]
            .split(|c: char| c.is_whitespace() || "\"'`<>()[]{},|".contains(c))
            .next()?
            .trim_end_matches(['.', ':', ';', '!']);
        let Some((scheme, rest)) = all.split_once("://") else {
            continue;
        };
        // Browsers take a \ for a /, and what is before an @ for a name, so the
        // whole of it has to be a host and a port and nothing else.
        let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
        let (host, rest) = rest.split_at(end);
        let (host, port) = match host.split_once(':') {
            None => (host, String::new()),
            Some((host, port)) => match port.parse::<u16>() {
                Ok(port) => (host, format!(":{port}")),
                Err(_) => continue,
            },
        };
        let near = matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0")
            || host
                .strip_suffix(".localhost")
                .is_some_and(|h| !h.is_empty() && h.chars().all(plain));
        if near && matches!(scheme, "http" | "https") {
            // Every address of this Mac is not one a browser can go to.
            let host = if host == "0.0.0.0" { "localhost" } else { host };
            return Some(format!("{scheme}://{host}{port}{rest}"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn said(parts: &[&[u8]]) -> Vec<String> {
        let mut log = Log::default();
        parts.iter().for_each(|p| log.read(p));
        log.close();
        log.lines.iter().map(|l| l.text.to_string()).collect()
    }
    #[::core::prelude::v1::test]
    fn colors_and_titles_leave_no_trace() {
        assert_eq!(
            said(&[b"\x1b[1;32mCompiling\x1b[0m orbit\r\n"]),
            ["Compiling orbit"]
        );
        assert_eq!(said(&[b"\x1b]0;npm run dev\x07ready\n"]), ["ready"]);
        assert_eq!(
            said(&[b"\x1b]8;;http://a\x1b\\link\x1b]8;;\x1b\\\n"]),
            ["link"]
        );
        assert_eq!(said(&[b"\x1b(Bplain\n"]), ["plain"]);
        // Cut in the middle of one.
        assert_eq!(said(&[b"a\x1b[3", b"1mb\n"]), ["ab"]);
    }
    #[::core::prelude::v1::test]
    fn a_line_can_be_written_over() {
        assert_eq!(said(&[b"10%\r50%\r100%\ndone\n"]), ["100%", "done"]);
        assert_eq!(said(&[b"a long one\rshort\x1b[K\n"]), ["short"]);
        assert_eq!(said(&[b"gone\x1b[2K\rhere\n"]), ["here"]);
        assert_eq!(said(&[b"ab\x08c\n"]), ["ac"]);
        assert_eq!(said(&[b"a\tb\n"]), ["a       b"]);
    }
    #[::core::prelude::v1::test]
    fn letters_can_come_in_halves() {
        let text = "año ✓\n".as_bytes();
        for at in 0..text.len() {
            assert_eq!(said(&[&text[..at], &text[at..]]), ["año ✓"], "{at}");
        }
        assert_eq!(said(&[b"a\xFFb\n"]), ["a\u{FFFD}b"]);
        assert_eq!(said(&[b"end\xC3"]), ["end\u{FFFD}"]);
    }
    #[::core::prelude::v1::test]
    fn long_lines_break_and_are_copied_whole() {
        let long = "x".repeat(COLUMNS * 2 + 5);
        let mut log = Log::default();
        log.read(long.as_bytes());
        log.read(b"\nnext\n");
        assert_eq!(log.count(), 4);
        assert_eq!(log.text(), format!("{long}\nnext\n"));
        // One that fills the line exactly is not followed by an empty one.
        assert_eq!(said(&["y".repeat(COLUMNS).as_bytes(), b"\n"]).len(), 1);
    }
    #[::core::prelude::v1::test]
    fn only_the_last_lines_are_kept() {
        let mut log = Log::default();
        for n in 0..MOST + 10 {
            log.read(format!("{n}\n").as_bytes())
        }
        assert_eq!(log.count(), MOST);
        assert_eq!(log.line(0), "10");
    }
    #[::core::prelude::v1::test]
    fn a_server_says_where_it_is() {
        let at = |line: &str| address(line);
        assert_eq!(
            at("  ➜  Local:   http://localhost:5173/").as_deref(),
            Some("http://localhost:5173/")
        );
        assert_eq!(
            at("Running on http://0.0.0.0:8000 (Press CTRL+C)").as_deref(),
            Some("http://localhost:8000")
        );
        assert_eq!(
            at("see https://vite.dev, then http://127.0.0.1:3000.").as_deref(),
            Some("http://127.0.0.1:3000")
        );
        assert_eq!(at("Network: http://192.168.1.4:5173/"), None);
        assert_eq!(at("http://localhost.example.com/ is not here"), None);
        assert_eq!(at("http://localhost@example.com/"), None);
        assert_eq!(at("http://localhost:5173@example.com/"), None);
        assert_eq!(at("http://localhost:@example.com/"), None);
        assert_eq!(at("http://example.com\\.localhost/"), None);
        assert_eq!(at("http://a@example.com:80\\.localhost/"), None);
        assert_eq!(at("http://localhost:99999/"), None);
        assert_eq!(
            at("http://shop.localhost:3000/a?b=c@d").as_deref(),
            Some("http://shop.localhost:3000/a?b=c@d")
        );
        assert_eq!(at("https"), None);
        let mut log = Log::default();
        log.read(b"http://localhost:\x1b[1m5173\x1b[22m/\n");
        assert_eq!(log.address.as_deref(), Some("http://localhost:5173/"));
    }
    #[::core::prelude::v1::test]
    fn control_sequences_and_utf8_chunks_handle_edge_cases() {
        // Private prefix '?' and overflow both yield None (not a bogus number).
        assert_eq!(said(&[b"\x1b[?25lhi\n"]), ["hi"]);
        assert_eq!(
            said(&[b"abcde\rxy\x1b[999999999999999999999999999999K\n"]),
            ["xy"]
        );
        assert_eq!(said(&[b"abcde\rxy\x1b[;2K\n"]), ["xy"]);
        // Cursor positioning: G (1-based column), C (right), D (left).
        assert_eq!(said(&[b"abcdef\x1b[3GX\x1b[2CY\x1b[1DZ\n"]), ["abXdeZ"]);
        // Huge cursor-forward count must saturate to COLUMNS - 1 instead of overflowing.
        let huge_c = said(&[b"a\x1b[18446744073709551615CZ\n"]);
        assert_eq!(huge_c.len(), 1);
        assert!(huge_c[0].ends_with('Z'));
        // Overlong CSI (>64 bytes) aborts escape without panicking.
        let mut overlong = b"\x1b[".to_vec();
        overlong.extend(std::iter::repeat_n(b'1', 70));
        overlong.extend(b"ok\n");
        assert!(said(&[&overlong])[0].ends_with("ok"));
        // 4-byte UTF-8 character split byte-by-byte across chunks.
        let emoji = "🎉\n".as_bytes();
        assert_eq!(
            said(&[&emoji[0..1], &emoji[1..2], &emoji[2..3], &emoji[3..4], &emoji[4..5]]),
            ["🎉"]
        );
        // Split invalid continuation matches combined read.
        assert_eq!(
            said(&[&[0xF0, 0x9F], &[0x98, b'a', b'\n']]),
            ["\u{FFFD}a"]
        );
        // Multi-byte char completing and immediately starting another incomplete char.
        assert_eq!(
            said(&[&[0xE2, 0x9C], &[0x93, 0xC3], &[0xB1, b'\n']]),
            ["✓ñ"]
        );
        // Whitespace-only line trims to empty.
        assert_eq!(said(&[b"   \nnext\n"]), ["", "next"]);
    }
    #[::core::prelude::v1::test]
    fn output_tracks_version_and_address_across_reads_and_close() {
        let out = Output::default();
        assert_eq!(out.version(), 0);
        assert!(!out.has_address());
        out.read(b"starting...\n");
        assert_eq!(out.version(), 1);
        assert!(!out.has_address());
        // Address on final line without trailing newline is discovered on close().
        out.read(b"ready at http://localhost:4000/");
        assert_eq!(out.version(), 2);
        assert!(!out.has_address());
        out.close();
        assert_eq!(out.version(), 3);
        assert!(out.has_address());
        assert_eq!(
            out.log.lock().unwrap().address.as_deref(),
            Some("http://localhost:4000/")
        );
    }
}
