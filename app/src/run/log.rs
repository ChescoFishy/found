//! What a command says, as lines of text. It believes it talks to a terminal,
//! so what is meant for one, like colors and lines written over, is taken care
//! of here.
use gpui::SharedString;
use std::collections::VecDeque;

/// As wide as terminals always were. The command is told, and breaks its lines
/// there itself.
pub const COLUMNS: usize = 80;
/// A server can go on for days; nobody reads further back than this.
const MOST: usize = 5000;

#[derive(Default)]
enum Escape {
    #[default]
    None,
    /// After the escape itself.
    Begun,
    /// Up to a letter, which says what it is about.
    Control(String),
    /// A title or a link, up to a bell or another escape.
    Words,
}
pub struct Line {
    pub text: SharedString,
    /// It goes on in the next one.
    broken: bool,
}
#[derive(Default)]
pub struct Log {
    pub lines: VecDeque<Line>,
    now: Vec<char>,
    at: usize,
    escape: Escape,
    /// The beginning of a letter whose rest has not come yet.
    rest: Vec<u8>,
    /// Where a server says it can be reached on this Mac.
    pub address: Option<String>,
}
impl Log {
    pub fn read(&mut self, bytes: &[u8]) {
        self.rest.extend(bytes);
        let bytes = std::mem::take(&mut self.rest);
        let mut left = &bytes[..];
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
                        self.rest = bad.to_vec();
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
                    '[' => Escape::Control(String::new()),
                    ']' | 'P' | '_' | '^' => Escape::Words,
                    // One more letter follows these.
                    '(' | ')' | '#' | ' ' | '%' => Escape::Begun,
                    _ => Escape::None,
                };
                return;
            }
            Escape::Control(so_far) => {
                if ('\u{40}'..='\u{7E}').contains(&c) {
                    let number = so_far.split(';').next().and_then(|n| n.parse().ok());
                    self.escape = Escape::None;
                    self.control(c, number)
                } else if so_far.len() < 64 {
                    so_far.push(c)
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
            'C' => self.at = (self.at + by).min(COLUMNS - 1),
            'D' => self.at = self.at.saturating_sub(by),
            _ => {}
        }
    }
    fn end(&mut self, broken: bool) {
        let text: String = std::mem::take(&mut self.now).into_iter().collect();
        self.at = 0;
        if self.address.is_none() {
            self.address = address(&text)
        }
        let text = if broken { &text } else { text.trim_end() };
        self.lines.push_back(Line {
            text: text.to_owned().into(),
            broken,
        });
        if self.lines.len() > MOST {
            self.lines.pop_front();
        }
    }
    /// The command is over: what is left is a line too.
    pub fn close(&mut self) {
        if !std::mem::take(&mut self.rest).is_empty() {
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
        let mut out = String::new();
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
}
