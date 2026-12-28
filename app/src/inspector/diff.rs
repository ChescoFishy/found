//! What changed in the chosen file, in the place where its contents are read.
use super::code::Painter;
use super::text::{Line, Text, tidy};
use super::*;

/// More than this nobody reads beside a list.
const LINES: usize = 3000;
const WIDE: usize = 400;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Same,
    Added,
    Removed,
    /// Says where the lines after it are.
    Place,
}
/// What a line of a file is to the change it is shown with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Part {
    pub tone: Tone,
    /// Its place in the file as it is now.
    pub number: Option<usize>,
}
/// The numbers after a sign, as in "-12,3": where it starts and how long it is.
fn span(word: &str) -> Option<(usize, usize)> {
    let mut numbers = word.get(1..)?.split(',').map(str::parse);
    let start = numbers.next()?.ok()?;
    Some((start, numbers.next().and_then(Result::ok).unwrap_or(1)))
}
/// Parsed diff text along with precomputed summary counts and max line number
/// so rendering `diff_switch` and `text_view` stays O(1) per frame.
#[derive(Clone)]
pub struct Diff {
    pub text: Arc<Text>,
    pub added: usize,
    pub removed: usize,
    pub max_line: Option<usize>,
}
/// Whether `raw` contains more than one `diff --` section header.
fn has_multiple_diffs(raw: &str) -> bool {
    let mut count = usize::from(raw.starts_with("diff --"));
    let mut rest = raw;
    while let Some(pos) = rest.find("\ndiff --") {
        count += 1;
        if count > 1 {
            return true;
        }
        rest = &rest[pos + 8..];
    }
    false
}
/// Parse a hunk header `@@ ... @@` into `(marks, signs, left, at)`.
fn hunk_header(line: &str) -> Option<(usize, usize, (i64, i64), usize)> {
    let marks = line.bytes().take_while(|b| *b == b'@').count();
    let mut words = line.split(' ').skip(1);
    let was = words.next().and_then(span)?;
    let is = words.nth(marks - 2).and_then(span)?;
    let signs = marks - 1;
    // One with two sides, after a merge, ends where the next begins.
    let left = if signs == 1 {
        (was.1 as i64, is.1 as i64)
    } else {
        (i64::MAX, i64::MAX)
    };
    // An empty file has no first line.
    let at = is.0.max(1);
    Some((marks, signs, left, at))
}
/// Scan only remaining hunk line prefixes (without tidying or highlighting) to
/// detect whether any removed or context line exists beyond `LINES`.
fn remaining_has_compare<'a>(
    mut all: std::iter::Peekable<std::str::Lines<'a>>,
    mut signs: usize,
    mut left: (i64, i64),
    mut at: usize,
) -> bool {
    while let Some(line) = all.next() {
        if line.starts_with('\\') {
            continue;
        }
        if all.peek().is_none() && line == tr("Preview truncated") {
            break;
        }
        if at > 0 && lines_full(left, signs) && !line.starts_with("diff --") {
            let sign = line.get(..signs).unwrap_or(line);
            if !sign.contains('+') {
                return true;
            }
            left.1 -= 1;
            continue;
        }
        if line.starts_with("diff --") {
            at = 0;
        } else if line.starts_with("@@")
            && let Some((_, next_signs, next_left, next_at)) = hunk_header(line)
        {
            signs = next_signs;
            left = next_left;
            at = next_at;
        }
    }
    false
}
/// Reads what `git diff` says about one file, once for what is staged and once
/// for the rest. Nothing if there is no text to compare, or nothing but new
/// lines, which are the contents.
pub fn parse_diff(raw: &str, name: &str) -> Option<Diff> {
    parse_patch(raw, name, false)
}
/// A new file in an older commit has no working copy to show instead.
pub fn parse_commit(raw: &str, name: &str) -> Option<Diff> {
    parse_patch(raw, name, true)
}
fn parse_patch(raw: &str, name: &str, include_new: bool) -> Option<Diff> {
    let both = has_multiple_diffs(raw);
    let mut lines: Vec<Line> = vec![];
    // The old lines and the new ones are two texts, each with its own quotes
    // and comments that go on.
    let (mut old, mut new) = (Painter::new(name), Painter::new(name));
    let (mut signs, mut left, mut at) = (0, (0, 0), 0);
    let mut heading = "";
    let mut more = false;
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut same = 0usize;
    let mut max_line: Option<usize> = None;
    let mut has_compare = false;
    let mut all = raw.lines().peekable();
    while let Some(line) = all.next() {
        // That the last line has no end is nothing to read.
        if line.starts_with('\\') {
            continue;
        }
        if all.peek().is_none() && line == tr("Preview truncated") {
            more = true;
            break;
        }
        if at > 0 && lines_full(left, signs) && !line.starts_with("diff --") {
            let sign = line.get(..signs).unwrap_or(line);
            let tone = if sign.contains('+') {
                Tone::Added
            } else if sign.contains('-') {
                Tone::Removed
            } else {
                Tone::Same
            };
            if lines.len() == LINES {
                more = true;
                if tone != Tone::Added {
                    has_compare = true;
                } else if !has_compare {
                    left.1 -= 1;
                    has_compare = remaining_has_compare(all, signs, left, at);
                }
                break;
            }
            let words = tidy(line.get(signs..).unwrap_or_default(), WIDE);
            let inks = match tone {
                Tone::Removed => old.line(&words),
                Tone::Added => new.line(&words),
                _ => {
                    if old.same_state(&new) {
                        let inks = new.line(&words);
                        old.sync_state_from(&new);
                        inks
                    } else {
                        old.line(&words);
                        new.line(&words)
                    }
                }
            };
            let prefix = format!("{sign:signs$}");
            let shift = prefix.len();
            let inks = inks
                .into_iter()
                .map(|(r, ink)| (r.start + shift..r.end + shift, ink));
            let number = (tone != Tone::Removed).then_some(at);
            match tone {
                Tone::Added => added += 1,
                Tone::Removed => {
                    removed += 1;
                    has_compare = true;
                }
                Tone::Same => {
                    same += 1;
                    has_compare = true;
                }
                Tone::Place => {}
            }
            if let Some(n) = number {
                max_line = Some(max_line.map_or(n, |m| m.max(n)));
            }
            lines.push(Line::changed(
                format!("{prefix}{words}"),
                inks.collect(),
                Part { tone, number },
            ));
            at += usize::from(tone != Tone::Removed);
            left.0 -= i64::from(tone != Tone::Added);
            left.1 -= i64::from(tone != Tone::Removed);
            continue;
        }
        if line.starts_with("diff --") {
            (old, new) = (Painter::new(name), Painter::new(name));
            at = 0;
            if both && !heading.is_empty() {
                if lines.len() == LINES {
                    more = true;
                    if !has_compare {
                        has_compare = remaining_has_compare(all, signs, left, at);
                    }
                    break;
                }
                lines.push(Line::changed(
                    heading.to_owned(),
                    vec![],
                    Part {
                        tone: Tone::Place,
                        number: None,
                    },
                ));
            }
        } else if line.starts_with("@@")
            && let Some((marks, next_signs, next_left, next_at)) = hunk_header(line)
        {
            signs = next_signs;
            left = next_left;
            at = next_at;
            if lines.len() == LINES {
                more = true;
                if !has_compare {
                    has_compare = remaining_has_compare(all, signs, left, at);
                }
                break;
            }
            let inside = line.splitn(3, &"@@@@"[..marks.min(4)]).nth(2);
            let inside = tidy(inside.unwrap_or_default().trim(), WIDE);
            let place = locale::trf("Line %@", &[&at]);
            let text = if inside.is_empty() {
                place
            } else {
                format!("{place}  {inside}")
            };
            lines.push(Line::changed(
                text,
                vec![],
                Part {
                    tone: Tone::Place,
                    number: None,
                },
            ));
        } else if all.peek().is_some_and(|next| next.starts_with("diff --")) {
            heading = line
        }
    }
    if !has_compare && removed + same == 0 && !(include_new && added > 0) {
        return None;
    }
    Some(Diff {
        text: Arc::new(Text::of(lines, more)),
        added,
        removed,
        max_line,
    })
}
#[cfg(test)]
pub fn parse(raw: &str, name: &str) -> Option<Text> {
    let diff = parse_diff(raw, name)?;
    Arc::try_unwrap(diff.text).ok()
}
/// Whether a part that began goes on.
fn lines_full(left: (i64, i64), signs: usize) -> bool {
    signs > 0 && (left.0 > 0 || left.1 > 0)
}
/// How many lines came and went.
#[allow(dead_code)]
pub fn sums(text: &Text) -> (usize, usize) {
    let of = |tone| {
        let parts = text.lines.iter().filter_map(|l| l.part);
        parts.filter(|p| p.tone == tone).count()
    };
    (of(Tone::Added), of(Tone::Removed))
}

impl Browser {
    /// Whether the change is on show and not the file as it is. After a search
    /// inside files the file is, with what was found.
    pub(super) fn reads_diff(&self, i: usize) -> bool {
        self.details[i].editor.is_none()
            && self.details[i].diff.is_some()
            && !self.projects.index.reads_contents()
            && self.panes[i].find.texts.is_empty()
    }
    /// What changed or all of it, and how much came and went.
    pub(super) fn diff_switch(&self, i: usize, cx: &mut Cx) -> Option<Div> {
        let diff = self.details[i].diff.as_ref()?;
        if !self.panes[i].find.texts.is_empty() {
            return None;
        }
        let t = look();
        let (added, removed) = (diff.added, diff.removed);
        let on = self.reads_diff(i);
        let choice = |id: &'static str, label: &str, on: bool, contents: bool, cx: &mut Cx| {
            row()
                .id((id, i))
                .role(Role::RadioButton)
                .aria_label(tr(label))
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .h(px(20.))
                .px(px(9.))
                .rounded(theme::round(5.))
                .text_color(if on { t.ink } else { t.soft })
                .when(on, |d| d.bg(t.pressed))
                .child(tr(label))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    if !contents
                        && let Some(ed) = app.details[i].editor.as_ref()
                    {
                        if ed.read(cx).is_dirty() {
                            return;
                        }
                        app.stop_editing(i, EditSlot::Main, w, cx);
                    }
                    app.details[i].scroll = Default::default();
                    app.read_contents(contents, cx)
                }))
        };
        let sum = |sign: &str, n: usize, ink: Rgba| {
            (n > 0).then(|| div().text_color(ink).child(format!("{sign}{n}")))
        };
        Some(
            row()
                .flex_shrink_0()
                .justify_between()
                .text_size(px(11.5))
                .child(
                    row()
                        .p(px(2.))
                        .gap(px(2.))
                        .rounded(theme::round(7.))
                        .bg(t.button)
                        .child(choice("read-diff", "Changes", on, false, cx))
                        .child(choice("read-file", "Contents", !on, true, cx)),
                )
                .child(
                    row()
                        .gap(px(7.))
                        .children(sum("+", added, t.added))
                        .children(sum("−", removed, t.danger)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEAD: &str = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n";
    fn shown(text: &Text) -> Vec<(Tone, Option<usize>, String)> {
        let line = |l: &Line| {
            let part = l.part.unwrap();
            (part.tone, part.number, l.text.to_string())
        };
        text.lines.iter().map(line).collect()
    }
    #[::core::prelude::v1::test]
    fn lines_say_what_became_of_them_and_where_they_are() {
        let raw = format!(
            "Unstaged\n{HEAD}@@ -3,4 +3,4 @@ fn main() {{\n let a = 1;\n-\tlet b = \"x\";\n+\tlet b = \"y\";\n--- not a header\n+++ nor this\n }}\n\\ No newline at end of file\n"
        );
        let text = parse(&raw, "a.rs").unwrap();
        let line = |tone, number, text: &str| (tone, number, text.to_owned());
        assert_eq!(
            shown(&text),
            [
                line(Tone::Place, None, "Line 3  fn main() {"),
                line(Tone::Same, Some(3), " let a = 1;"),
                line(Tone::Removed, None, "-    let b = \"x\";"),
                line(Tone::Added, Some(4), "+    let b = \"y\";"),
                line(Tone::Removed, None, "--- not a header"),
                line(Tone::Added, Some(5), "+++ nor this"),
                line(Tone::Same, Some(6), " }"),
            ]
        );
        assert_eq!(sums(&text), (2, 2));
        assert!(!text.more);
        // The colors are where the words are, after the sign.
        let quote = text.lines[2]
            .inks
            .iter()
            .find(|(_, ink)| *ink == code::Ink::Quote);
        assert_eq!(&text.lines[2].text[quote.unwrap().0.clone()], "\"x\"");
    }
    #[::core::prelude::v1::test]
    fn staged_and_not_are_told_apart_only_if_there_are_both() {
        let part = format!("{HEAD}@@ -1 +1 @@\n-a\n+b\n");
        let raw = format!("Staged\n{part}Unstaged\n{part}");
        let text = parse(&raw, "a.rs").unwrap();
        let places: Vec<_> = shown(&text)
            .into_iter()
            .filter(|l| l.0 == Tone::Place)
            .map(|l| l.2)
            .collect();
        assert_eq!(places, ["Staged", "Line 1", "Unstaged", "Line 1"]);
        assert_eq!(
            parse(&format!("Staged\n{part}"), "a.rs")
                .unwrap()
                .lines
                .len(),
            3
        );
    }
    #[::core::prelude::v1::test]
    fn what_has_no_lines_to_compare_is_no_diff() {
        assert!(parse("", "a").is_none());
        let binary = "Unstaged\ndiff --git a/a b/a\nindex 1..2\nBinary files a/a and b/a differ\n";
        assert!(parse(binary, "a").is_none());
        let moved =
            "Staged\ndiff --git a/a b/b\nsimilarity index 100%\nrename from a\nrename to b\n";
        assert!(parse(moved, "b").is_none());
        // All of it is new: these are the contents.
        let new = "Staged\ndiff --git a/a b/a\nnew file mode 100644\n--- /dev/null\n+++ b/a\n@@ -0,0 +1,2 @@\n+a\n+b\n";
        assert!(parse(new, "a").is_none());
        let emptied = format!("Unstaged\n{HEAD}@@ -1,2 +0,0 @@\n-a\n-b\n");
        assert_eq!(sums(&parse(&emptied, "a").unwrap()), (0, 2));
    }
    #[::core::prelude::v1::test]
    fn conflicts_and_cut_ones_can_be_read() {
        let raw = "Unstaged\ndiff --cc a\nindex 1,2..0\n--- a/a\n+++ b/a\n@@@ -1,1 -1,1 +1,5 @@@\n++<<<<<<< HEAD\n +mine\n++=======\n+ theirs\n++>>>>>>> other\n";
        let text = parse(raw, "a").unwrap_or_default();
        assert_eq!(sums(&text), (0, 0));
        let raw = raw.replace("@@@\n", "@@@\n  same\n- old\n");
        let text = parse(&raw, "a").unwrap();
        assert_eq!(sums(&text), (5, 1));
        assert_eq!(shown(&text)[1], (Tone::Same, Some(1), "  same".into()));
        let cut = format!("Unstaged\n{HEAD}@@ -1,900 +1,900 @@\n a\n-b\n+c\nPreview truncated");
        let cut = parse(&cut, "a").unwrap();
        assert!(cut.more && cut.lines.len() == 4 && sums(&cut) == (1, 1));
        let long = "+x\n".repeat(LINES + 10);
        let long = format!("Unstaged\n{HEAD}@@ -1 +1,{} @@\n a\n{long}", LINES + 11);
        let text = parse(&long, "a").unwrap();
        assert!(text.more && text.lines.len() == LINES);
    }
    #[::core::prelude::v1::test]
    fn pure_addition_beyond_limit_is_none_and_late_context_is_kept() {
        let pure_new = format!(
            "Staged\ndiff --git a/a b/a\nnew file mode 100644\n--- /dev/null\n+++ b/a\n@@ -0,0 +1,{} @@\n{}",
            LINES + 20,
            "+new\n".repeat(LINES + 20)
        );
        assert!(parse_diff(&pure_new, "a").is_none());

        let late_compare = format!(
            "Unstaged\n{HEAD}@@ -1,1 +1,{} @@\n{}-old\n",
            LINES + 5,
            "+new\n".repeat(LINES + 5)
        );
        let diff = parse_diff(&late_compare, "a.rs").unwrap();
        assert!(diff.text.more);
        assert_eq!(diff.text.lines.len(), LINES);
        assert_eq!((diff.added, diff.removed), (LINES - 1, 0));
        assert_eq!(diff.max_line, Some(LINES - 1));
    }
    #[::core::prelude::v1::test]
    fn context_highlighting_matches_diverged_multiline_state() {
        // Opening a block comment only in the removed side diverges old vs new painter state.
        let raw = format!(
            "Unstaged\n{HEAD}@@ -1,3 +1,2 @@\n-/* old comment\n let x = 1;\n */"
        );
        let diff = parse_diff(&raw, "a.rs").unwrap();
        assert_eq!((diff.added, diff.removed), (0, 1));
        let same_line = &diff.text.lines[2];
        assert_eq!(same_line.part.unwrap().tone, Tone::Same);
        // `new` did not open a comment, so `let` is highlighted as a keyword.
        assert!(
            same_line
                .inks
                .iter()
                .any(|(r, ink)| *ink == code::Ink::Word && &same_line.text[r.clone()] == "let")
        );
    }
    #[::core::prelude::v1::test]
    fn stray_at_lines_and_multibyte_prefixes_do_not_abort_or_misalign() {
        let raw = format!("Unstaged\n{HEAD}@@ not a hunk header\n@@ -1,1 +1,1 @@\n-old\n+new\n");
        let diff = parse_diff(&raw, "a.rs").unwrap();
        assert_eq!((diff.added, diff.removed), (1, 1));
        // Combined diff line starting with a 2-byte UTF-8 char pads by chars, not bytes.
        let weird = "Unstaged\ndiff --cc a.rs\n@@@ -1,1 -1,1 +1,1 @@@\nélet fn = \"é\";\n";
        let diff = parse_diff(weird, "a.rs").unwrap();
        let line = &diff.text.lines[1];
        for (r, _) in &line.inks {
            assert!(line.text.is_char_boundary(r.start) && line.text.is_char_boundary(r.end));
        }
    }
}
