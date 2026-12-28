//! Patterns for the names of files, such as `invoice-*.pdf`, and how to read
//! one from names that have something in common.
use found_core::{
    name::{fold, split_extension},
    search::FileKind,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Piece {
    Is(char),
    /// `?`
    One,
    /// `*`
    Any,
}
/// `*` is anything or nothing, `?` one letter, `{a,b}` one of several and `\`
/// takes the meaning from what comes after it. Capitals and accents don't
/// matter, as nowhere in Found.
#[derive(Clone, Debug, Default)]
pub struct Pattern(Vec<Vec<Piece>>);
/// More choices than this are a mistake, and take long to go through.
const MOST: usize = 64;

impl Pattern {
    pub fn new(text: &str) -> Self {
        let text: Vec<char> = plain(text.trim()).chars().collect();
        let mut all = vec![];
        spread(&text, &mut all);
        Self(all.iter().map(|text| pieces(text)).collect())
    }
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Vec::is_empty)
    }
    pub fn matches(&self, name: &str) -> bool {
        let name: Vec<char> = plain(name).chars().collect();
        self.0.iter().any(|p| !p.is_empty() && fits(p, &name))
    }
}
/// Names have a colon on the disk where macOS shows a slash.
fn plain(text: &str) -> String {
    fold(text).replace(':', "/")
}
/// What the choices in braces stand for, each written out.
fn spread(text: &[char], out: &mut Vec<Vec<char>>) {
    if out.len() >= MOST {
        return;
    }
    let (mut depth, mut open, mut cuts) = (0, 0, vec![]);
    let mut i = 0;
    while i < text.len() {
        match text[i] {
            '\\' => i += 1,
            '{' => {
                if depth == 0 {
                    (open, cuts) = (i, vec![])
                }
                depth += 1
            }
            ',' if depth == 1 => cuts.push(i),
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 && !cuts.is_empty() {
                    cuts.push(i);
                    let mut from = open + 1;
                    for cut in cuts {
                        let choice = [&text[..open], &text[from..cut], &text[i + 1..]];
                        spread(&choice.concat(), out);
                        from = cut + 1
                    }
                    return;
                }
            }
            _ => {}
        }
        i += 1
    }
    out.push(text.to_vec())
}
fn pieces(text: &[char]) -> Vec<Piece> {
    let mut out = vec![];
    let mut rest = text.iter().copied();
    while let Some(c) = rest.next() {
        out.push(match c {
            '\\' => Piece::Is(rest.next().unwrap_or('\\')),
            '?' => Piece::One,
            // Two of them say no more than one.
            '*' if out.last() == Some(&Piece::Any) => continue,
            '*' => Piece::Any,
            c => Piece::Is(c),
        })
    }
    out
}
/// Goes back to the last star only, so it can't take long whatever is typed.
fn fits(pattern: &[Piece], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pattern.get(p) {
            Some(Piece::Any) => {
                star = Some((p, n));
                p += 1
            }
            Some(Piece::One) => (p, n) = (p + 1, n + 1),
            Some(Piece::Is(c)) if *c == name[n] => (p, n) = (p + 1, n + 1),
            _ => {
                let Some((at, from)) = &mut star else {
                    return false;
                };
                *from += 1;
                (p, n) = (*at + 1, *from)
            }
        }
    }
    pattern[p..].iter().all(|p| *p == Piece::Any)
}
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.replace(':', "/").chars() {
        if matches!(c, '*' | '?' | '{' | '}' | '\\') {
            out.push('\\')
        }
        out.push(c)
    }
    out
}

/// A pattern that was read from names.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub text: String,
    /// How many letters and digits of the name itself it asks for. Without any
    /// only the extension counts.
    pub weight: usize,
}
#[derive(Clone, Copy, PartialEq)]
enum Class {
    Letters,
    Digits,
    Other,
}
fn class(c: char) -> Class {
    // An accent that stands on its own belongs to its letter.
    if c.is_alphabetic() || ('\u{300}'..='\u{36f}').contains(&c) {
        Class::Letters
    } else if c.is_numeric() {
        Class::Digits
    } else {
        Class::Other
    }
}
/// Words, numbers and what is between them. `InvoiceMay` is two words.
fn words(stem: &str) -> Vec<&str> {
    let mut out = vec![];
    let (mut from, mut before) = (0, None);
    for (i, c) in stem.char_indices() {
        let turned = before
            .is_some_and(|b: char| class(b) != class(c) || b.is_lowercase() && c.is_uppercase());
        if turned {
            out.push(&stem[from..i]);
            from = i
        }
        before = Some(c)
    }
    if from < stem.len() {
        out.push(&stem[from..])
    }
    out
}
fn is_number(word: &str) -> bool {
    word.starts_with(char::is_numeric)
}
/// `2026`, or a day written without anything between, such as `20261228`.
fn is_date(word: &str) -> bool {
    is_number(word)
        && matches!(word.len(), 4 | 8)
        && (word.starts_with("19") || word.starts_with("20"))
}
fn weight(words: &[&str]) -> usize {
    let all = words.iter().flat_map(|w| w.chars());
    all.filter(|c| c.is_alphanumeric()).count()
}
/// The narrowest pattern that has all of these names, the first of which says
/// how it is written. A narrower one can follow for when the first turns out
/// to be too wide. None if they have nothing in common.
pub fn read(names: &[&str]) -> Vec<Read> {
    let parts: Vec<_> = names.iter().map(|n| split_extension(n)).collect();
    let Some(&(stem, _)) = parts.first() else {
        return vec![];
    };
    let mut ends: Vec<String> = vec![];
    for (_, end) in &parts {
        let end = fold(end.trim_start_matches('.'));
        if !ends.contains(&end) {
            ends.push(end)
        }
    }
    // Some with an extension and some without are not of a kind.
    if ends.len() > 4 || ends.len() > 1 && ends.iter().any(String::is_empty) {
        return vec![];
    }
    let end = match &ends[..] {
        [one] if one.is_empty() => String::new(),
        [one] => format!(".{}", escape(one)),
        several => {
            let several: Vec<_> = several
                .iter()
                .map(|e| escape(e).replace(',', "\\,"))
                .collect();
            format!(".{{{}}}", several.join(","))
        }
    };
    let found = stems(&parts.iter().map(|(stem, _)| *stem).collect::<Vec<_>>());
    let mut out: Vec<_> = found
        .into_iter()
        .map(|(text, weight)| Read {
            text: format!("{text}{end}"),
            weight,
        })
        .collect();
    if out.is_empty() && !end.is_empty() && (ends.len() == 1 || of_a_kind(&ends)) {
        out.push(Read {
            text: format!("*{end}"),
            weight: 0,
        })
    }
    out.retain(|r| {
        let pattern = Pattern::new(&r.text);
        // What the first name was made of has to lead back to all of them.
        !stem.is_empty() && names.iter().all(|n| pattern.matches(n))
    });
    out
}
fn of_a_kind(ends: &[String]) -> bool {
    use FileKind::*;
    [Image, Video, Audio, Document, Archive, Code]
        .iter()
        .any(|kind| {
            ends.iter()
                .all(|e| kind.matches(false, &format!("a.{e}"), e))
        })
}
fn stems(stems: &[&str]) -> Vec<(String, usize)> {
    let first = stems[0];
    if stems.iter().all(|s| fold(s) == fold(first)) {
        // Always the same file, such as a report that is made anew every week.
        return vec![(escape(first), 1000 + first.len())];
    }
    let all: Vec<Vec<&str>> = stems.iter().map(|s| words(s)).collect();
    let mine = &all[0];
    let same = |a: &str, b: &str| fold(a) == fold(b);
    let shortest = all.iter().map(Vec::len).min().unwrap_or(0);
    let start = (0..shortest)
        .take_while(|&i| all.iter().all(|w| same(w[i], mine[i])))
        .count();
    let end = (1..=shortest - start)
        .take_while(|&i| {
            all.iter()
                .all(|w| same(w[w.len() - i], mine[mine.len() - i]))
        })
        .count();
    let (head, tail) = (&mine[..start], &mine[mine.len() - end..]);
    let build = |head: &[&str], tail: &[&str]| {
        let text = format!("{}*{}", escape(&head.concat()), escape(&tail.concat()));
        (text, weight(head) + weight(tail))
    };
    let mut out = vec![];
    // The year says when it was and not what it is: with it the routine would
    // end in January. A number that belongs to a name stays.
    let undated = head.iter().position(|w| is_date(w)).unwrap_or(start);
    let undated_tail = if tail.iter().any(|w| is_date(w)) {
        let after = tail.iter().rposition(|w| is_number(w));
        after.map_or(0, |i| i + 1)
    } else {
        0
    };
    let plain = build(&head[..undated], &tail[undated_tail..]);
    let letters = |text: &str| text.chars().filter(|c| c.is_alphabetic()).count();
    if letters(&plain.0) >= 3 {
        out.push(plain)
    }
    let full = build(head, tail);
    if full.1 > 0 && !out.contains(&full) {
        out.push(full)
    }
    if out.is_empty() {
        // A word all of them have somewhere.
        let common = mine.iter().filter(|w| {
            letters(w) >= 4 && all.iter().all(|words| words.iter().any(|o| same(o, w)))
        });
        // The first of the longest.
        let longest = common.rev().max_by_key(|w| w.chars().count());
        out.extend(longest.map(|w| (format!("*{}*", escape(w)), weight(&[w]))))
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn has(pattern: &str, name: &str) -> bool {
        Pattern::new(pattern).matches(name)
    }
    fn first(names: &[&str]) -> Option<String> {
        read(names).into_iter().next().map(|r| r.text)
    }
    #[::core::prelude::v1::test]
    fn patterns_are_like_those_of_a_shell() {
        assert!(has("invoice-*.pdf", "Invoice-0093.PDF"));
        assert!(has("invoice-*.pdf", "invoice-.pdf"));
        assert!(!has("invoice-*.pdf", "invoice.pdf") && !has("invoice-*.pdf", "my invoice-1.pdf"));
        assert!(!has("*.pdf", "a.pdf.crdownload") && !has("*.pdf", "pdf"));
        assert!(has("scan ??.png", "scan 07.png") && !has("scan ??.png", "scan 7.png"));
        assert!(has("*.{jpg,png}", "a.png") && !has("*.{jpg,png}", "a.gif"));
        assert!(has("{a,b{1,2}}*", "b2x") && !has("{a,b{1,2}}*", "b3"));
        assert!(has("résumé*", "Resume 2.pdf") && has("resume*", "Re\u{301}sume\u{301}.pdf"));
        assert!(has(r"5\* \{a,b\}.txt", "5* {a,b}.txt") && !has(r"5\*", "55"));
        // What makes no sense stands for itself.
        assert!(has("{a", "{a") && has("a}", "a}") && has("{a}", "{a}"));
        // As macOS shows it, and as it is on the disk.
        assert!(has("a/b*", "a:b.txt"));
        assert!(Pattern::new("  ").is_empty() && !has("", "") && !has("", "a"));
        assert!(has("*", "anything"));
    }
    #[::core::prelude::v1::test]
    fn no_pattern_takes_long() {
        let name = "a".repeat(250);
        assert!(!has(&"*a".repeat(60), &format!("{name}b")));
        assert!(Pattern::new(&"{a,b}".repeat(40)).0.len() <= MOST);
    }
    #[::core::prelude::v1::test]
    fn the_narrowest_pattern_is_read_from_names() {
        let read = |a, b, c| first(&[a, b, c]).unwrap_or_default();
        assert_eq!(
            read("invoice-0095.pdf", "invoice-0094.pdf", "invoice-0093.pdf"),
            "invoice-*.pdf"
        );
        assert_eq!(
            read("Invoice 3.pdf", "invoice.pdf", "invoice (1).PDF"),
            "Invoice*.pdf"
        );
        assert_eq!(
            read("IMG_2041.HEIC", "IMG_2042.HEIC", "IMG_2050.heic"),
            "IMG_*.heic"
        );
        // A number in the name of something is no date.
        assert_eq!(
            read("tide2-a.csv", "tide2-b.csv", "tide2-c.csv"),
            "tide2-*.csv"
        );
        assert_eq!(
            read("march report.pdf", "april report.pdf", "may report.pdf"),
            "* report.pdf"
        );
        assert_eq!(
            read("ab invoice 1.pdf", "x-invoice-7 b.pdf", "Invoice.pdf"),
            "*invoice*.pdf"
        );
        assert_eq!(
            read("InvoiceMay.pdf", "InvoiceJune.pdf", "InvoiceJuly.pdf"),
            "Invoice*.pdf"
        );
        assert_eq!(read("a.tar.gz", "bc.tar.gz", "d.tar.gz"), "*.tar.gz");
        assert_eq!(read("weekly.csv", "weekly.csv", "Weekly.csv"), "weekly.csv");
        assert_eq!(read("50*a.txt", "50*b.txt", "50*c.txt"), r"50\**.txt");
    }
    #[::core::prelude::v1::test]
    fn the_year_is_left_out_but_kept_in_reserve() {
        let all = read(&[
            "Screenshot 2026-12-01 at 10.00.png",
            "Screenshot 2026-12-02 at 11.31.png",
            "Screenshot 2026-12-09 at 09.12.png",
        ]);
        let all: Vec<_> = all.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(all, ["Screenshot *.png", "Screenshot 2026-12-*.png"]);
        // If there is nothing but the date, it is better than all of a kind.
        let days = ["2026-10.pdf", "2026-11.pdf", "2026-12.pdf"];
        assert_eq!(first(&days).as_deref(), Some("2026-*.pdf"));
    }
    #[::core::prelude::v1::test]
    fn kinds_go_together_and_other_things_don_t() {
        let photos = ["beach.jpg", "sun.png", "dog.jpg"];
        assert_eq!(first(&photos).as_deref(), Some("*.{jpg,png}"));
        assert_eq!(read(&photos)[0].weight, 0);
        assert_eq!(first(&["a.pdf", "b.mp3", "c.pdf"]), None);
        assert_eq!(first(&["a.pdf", "b", "c.pdf"]), None);
        assert_eq!(first(&["alpha", "beta", "gamma"]), None);
        // With a name in common they can be of any kind.
        let bill = ["bill-1.pdf", "bill-1.xml", "bill-2.pdf"];
        assert_eq!(first(&bill).as_deref(), Some("bill-*.{pdf,xml}"));
    }
}
