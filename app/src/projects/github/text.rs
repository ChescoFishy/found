//! What people write on GitHub, as far as it helps to read it: headings, lists,
//! quotes and code. No pictures and nothing to click, so that a text from
//! anywhere can neither load something nor lead somewhere.
use super::*;
use std::ops::Range;
use theme::look;
use view::*;

/// More of one text is read on GitHub.
const LETTERS: usize = 20_000;
const BLOCKS: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Strong,
    Code,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub text: SharedString,
    pub styles: Vec<(Range<usize>, Style)>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(Words),
    Words(Words),
    /// How deep it is, and what is before it.
    Item(usize, String, Words),
    Quote(Words),
    Code(SharedString),
    Rule,
    /// The rest is not here.
    More,
}

pub fn read(raw: &str) -> Vec<Block> {
    let long = raw.chars().nth(LETTERS).is_some();
    let raw = data::clean(raw, LETTERS);
    let raw = without_notes(&raw);
    let mut all: Vec<Block> = vec![];
    let mut words = String::new();
    let mut lines = raw.lines();
    fn end(words: &mut String, all: &mut Vec<Block>) {
        let text = std::mem::take(words);
        if !text.trim().is_empty() {
            all.push(Block::Words(inline(text.trim())))
        }
    }
    while let Some(line) = lines.next() {
        if all.len() >= BLOCKS {
            all.push(Block::More);
            return all;
        }
        let text = line.trim();
        let deep = (line.len() - line.trim_start().len()) / 2;
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| text.starts_with(f)) {
            end(&mut words, &mut all);
            let code: Vec<_> = lines
                .by_ref()
                .take_while(|l| !l.trim_start().starts_with(fence))
                .collect();
            all.push(Block::Code(code.join("\n").trim_end().to_owned().into()));
        } else if text.is_empty() {
            end(&mut words, &mut all)
        } else if text.starts_with('#')
            && let Some(title) = text.trim_start_matches('#').strip_prefix(' ')
        {
            end(&mut words, &mut all);
            all.push(Block::Heading(inline(title.trim())))
        } else if text.len() >= 3 && ["-", "*", "_"].iter().any(|c| text.replace(c, "").is_empty())
        {
            end(&mut words, &mut all);
            all.push(Block::Rule)
        } else if let Some(quote) = text.strip_prefix('>') {
            end(&mut words, &mut all);
            all.push(Block::Quote(inline(quote.trim())))
        } else if let Some((mark, rest)) = bullet(text) {
            end(&mut words, &mut all);
            all.push(Block::Item(deep.min(4), mark, inline(rest)))
        } else {
            if !words.is_empty() {
                words.push('\n')
            }
            words.push_str(text)
        }
    }
    end(&mut words, &mut all);
    if long {
        all.push(Block::More)
    }
    all
}
/// What is only for who writes the text: comments, and the tags of HTML.
fn without_notes(raw: &str) -> String {
    let mut all = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find("<!--") {
        all.push_str(&rest[..at]);
        rest = rest[at..].split_once("-->").map_or("", |(_, after)| after);
    }
    all.push_str(rest);
    for tag in [
        "<details>", "</details>", "<summary>", "</summary>", "<br>", "<br/>", "<br />", "<p>", "</p>",
        "<sub>", "</sub>", "<sup>", "</sup>", "<kbd>", "</kbd>",
    ] {
        if all.contains(tag) {
            all = all.replace(tag, "")
        }
    }
    all
}
fn bullet(text: &str) -> Option<(String, &str)> {
    let rest = ["- ", "* ", "+ "]
        .iter()
        .find_map(|m| text.strip_prefix(m));
    if let Some(rest) = rest {
        for (mark, sign) in [("[ ] ", "☐"), ("[x] ", "☑"), ("[X] ", "☑")] {
            if let Some(rest) = rest.strip_prefix(mark) {
                return Some((sign.into(), rest));
            }
        }
        return Some(("•".into(), rest));
    }
    let (n, rest) = text.split_once(". ")?;
    (n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty())
        .then(|| (format!("{n}."), rest))
}
/// Bold and code are shown as such. Of a link the words stay, and of a picture
/// what it is said to show.
fn inline(raw: &str) -> Words {
    let mut text = String::with_capacity(raw.len());
    let mut styles = vec![];
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        if c == '`'
            && let Some((code, after)) = rest[1..].split_once('`')
            && !code.is_empty()
        {
            let from = text.len();
            text.push_str(code);
            styles.push((from..text.len(), Style::Code));
            rest = after;
            continue;
        }
        if let Some(inside) = rest.strip_prefix("**")
            && let Some((bold, after)) = inside.split_once("**")
            && !bold.is_empty()
            && !bold.contains('\n')
        {
            let from = text.len();
            text.push_str(&bold.replace('`', ""));
            styles.push((from..text.len(), Style::Strong));
            rest = after;
            continue;
        }
        let (picture, inside) = match rest.strip_prefix("![") {
            Some(inside) => (true, Some(inside)),
            None => (false, rest.strip_prefix('[')),
        };
        if let Some((label, after)) = inside.and_then(|s| s.split_once("]("))
            && !label.contains(['\n', ']'])
            && let Some((_, after)) = after.split_once(')')
        {
            if picture {
                let label = if label.is_empty() { "…" } else { label };
                text.push_str(&trf("[Image: %@]", &[&label]))
            } else {
                text.push_str(&label.replace("**", ""))
            }
            rest = after;
            continue;
        }
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    Words {
        text: text.into(),
        styles,
    }
}

fn styled(words: &Words) -> AnyElement {
    if words.styles.is_empty() {
        return words.text.clone().into_any_element();
    }
    let back = look().button;
    let styles = words.styles.iter().map(|(range, style)| {
        let how = match style {
            Style::Strong => FontWeight::SEMIBOLD.into(),
            Style::Code => HighlightStyle {
                background_color: Some(back.into()),
                ..Default::default()
            },
        };
        (range.clone(), how)
    });
    StyledText::new(words.text.clone())
        .with_highlights(styles)
        .into_any_element()
}
/// A text of somebody, as wide as there is room.
pub fn show(blocks: &[Block], size: f32) -> Div {
    let t = look();
    let words = |w: &Words| div().min_w_0().w_full().child(styled(w));
    let mut all = col()
        .w_full()
        .min_w_0()
        .gap(px(8.))
        .text_size(px(size))
        .line_height(px((size * 1.45).round()));
    for block in blocks {
        all = all.child(match block {
            Block::Heading(w) => words(w).font_weight(FontWeight::SEMIBOLD).pt(px(2.)),
            Block::Words(w) => words(w),
            Block::Item(deep, mark, w) => row()
                .items_start()
                .gap(px(6.))
                .mt(px(-4.))
                .pl(px(4. + *deep as f32 * 14.))
                .child(
                    div()
                        .flex_shrink_0()
                        .min_w(px(10.))
                        .text_color(t.soft)
                        .child(mark.clone()),
                )
                .child(words(w)),
            Block::Quote(w) => words(w)
                .pl(px(9.))
                .border_l_2()
                .border_color(t.line)
                .text_color(t.soft),
            Block::Code(code) => div()
                .w_full()
                .overflow_hidden()
                .px(px(9.))
                .py(px(7.))
                .rounded(theme::round(6.))
                .bg(t.button)
                .font_family(theme::MONO)
                .text_size(px(size - 1.5))
                .line_height(px((size * 1.4).round()))
                .child(code.clone()),
            Block::Rule => div().h(px(1.)).w_full().bg(t.line),
            Block::More => div()
                .text_color(t.soft)
                .child(tr("The rest of this text is on GitHub.")),
        })
    }
    all
}
