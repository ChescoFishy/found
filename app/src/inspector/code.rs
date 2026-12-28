//! Just enough color to find one's way in source: comments step back, strings
//! have the accent, keywords are stronger. It knows families of languages and
//! not their grammar, so when in doubt it leaves the text plain.
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ink {
    Comment,
    Quote,
    Word,
}
impl Ink {
    pub fn style(self, soft: gpui::Rgba, accent: gpui::Rgba) -> gpui::HighlightStyle {
        let color = match self {
            Self::Comment => Some(soft.into()),
            Self::Quote => Some(accent.into()),
            Self::Word => None,
        };
        gpui::HighlightStyle {
            color,
            font_weight: (self == Self::Word).then_some(gpui::FontWeight::BOLD),
            ..Default::default()
        }
    }
}
#[derive(Clone, Copy)]
struct Family {
    /// What begins a comment that ends with the line.
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    /// Quotes that go on over many lines.
    long: &'static [&'static str],
    /// A single quote holds one letter, or names a lifetime.
    letters: bool,
    /// What is reserved, sorted for binary search.
    words: &'static [&'static str],
}
const WORDS: &[&str] = &[
    "False",
    "None",
    "Self",
    "True",
    "abstract",
    "and",
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "def",
    "default",
    "defer",
    "del",
    "do",
    "elif",
    "else",
    "end",
    "enum",
    "except",
    "export",
    "extends",
    "extension",
    "extern",
    "false",
    "final",
    "finally",
    "fn",
    "for",
    "foreach",
    "from",
    "func",
    "function",
    "global",
    "guard",
    "if",
    "impl",
    "implements",
    "import",
    "in",
    "include",
    "interface",
    "is",
    "lambda",
    "let",
    "loop",
    "match",
    "mod",
    "module",
    "move",
    "mut",
    "namespace",
    "new",
    "nil",
    "not",
    "null",
    "or",
    "override",
    "package",
    "pass",
    "private",
    "protocol",
    "pub",
    "public",
    "raise",
    "range",
    "ref",
    "require",
    "return",
    "self",
    "static",
    "struct",
    "super",
    "switch",
    "this",
    "throw",
    "trait",
    "true",
    "try",
    "type",
    "undefined",
    "unsafe",
    "use",
    "using",
    "val",
    "var",
    "void",
    "where",
    "while",
    "with",
    "yield",
];
const SHELL: &[&str] = &[
    "case", "do", "done", "elif", "else", "esac", "exit", "export", "fi", "for", "function", "if",
    "in", "local", "return", "set", "then", "while",
];
const SQL: &[&str] = &[
    "ALTER",
    "AND",
    "AS",
    "BY",
    "CREATE",
    "DEFAULT",
    "DELETE",
    "DROP",
    "FROM",
    "GROUP",
    "INDEX",
    "INSERT",
    "INTO",
    "JOIN",
    "KEY",
    "LIMIT",
    "NOT",
    "NULL",
    "ON",
    "OR",
    "ORDER",
    "PRIMARY",
    "REFERENCES",
    "SELECT",
    "SET",
    "TABLE",
    "UNIQUE",
    "UPDATE",
    "VALUES",
    "WHERE",
    "alter",
    "and",
    "as",
    "by",
    "create",
    "default",
    "delete",
    "drop",
    "from",
    "group",
    "index",
    "insert",
    "into",
    "join",
    "key",
    "limit",
    "not",
    "null",
    "on",
    "or",
    "order",
    "primary",
    "references",
    "select",
    "set",
    "table",
    "unique",
    "update",
    "values",
    "where",
];
const DATA: &[&str] = &["false", "null", "true"];

const C: Family = Family {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: "\"'",
    long: &[],
    letters: true,
    words: WORDS,
};
const SCRIPT: Family = Family {
    long: &["`"],
    letters: false,
    ..C
};
const HASH: Family = Family {
    line: &["#"],
    block: None,
    letters: false,
    ..C
};
/// By the name of the file, in lowercase. Nothing for words meant for people.
fn family(name: &str) -> Option<Family> {
    let end = name.rsplit('.').next().unwrap_or_default();
    Some(match end {
        "rs" | "c" | "h" | "cc" | "cpp" | "hpp" | "m" | "mm" | "java" | "kt" | "kts" | "swift"
        | "cs" | "scala" | "zig" | "wgsl" | "glsl" | "hlsl" | "metal" | "proto" | "gradle" => C,
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "go" | "dart" | "php" => SCRIPT,
        "css" | "scss" | "less" => Family {
            line: if end == "css" { &[] } else { &["//"] },
            words: &[],
            ..SCRIPT
        },
        "json" | "jsonc" | "json5" | "ipynb" | "geojson" | "webmanifest" => Family {
            words: DATA,
            ..SCRIPT
        },
        "py" | "pyi" => Family {
            long: &["\"\"\"", "'''"],
            ..HASH
        },
        "rb" | "ex" | "exs" | "jl" | "r" | "pl" | "nix" => HASH,
        "sh" | "bash" | "zsh" | "fish" | "zshrc" | "bashrc" | "zprofile" | "bash_profile"
        | "command" | "mk" | "cmake" | "makefile" | "dockerfile" | "justfile" => Family {
            words: SHELL,
            ..HASH
        },
        "toml" | "yaml" | "yml" | "ini" | "conf" | "cfg" | "env" | "tf" | "gitignore"
        | "gitattributes" | "editorconfig" => Family {
            words: DATA,
            ..HASH
        },
        "lock" if name == "cargo.lock" => Family {
            words: DATA,
            ..HASH
        },
        "sql" => Family {
            line: &["--"],
            words: SQL,
            letters: false,
            ..C
        },
        "lua" | "hs" | "elm" => Family {
            line: &["--"],
            ..HASH
        },
        "html" | "htm" | "xml" | "plist" | "vue" | "svelte" => Family {
            line: &[],
            block: Some(("<!--", "-->")),
            quotes: "\"",
            words: &[],
            ..HASH
        },
        _ => return None,
    })
}
/// Goes through a file line by line and remembers what is still open.
pub struct Painter {
    family: Option<Family>,
    /// Headings are all there is to see in Markdown.
    headings: bool,
    prose: bool,
    fenced: bool,
    open: Option<(&'static str, Ink)>,
}
impl Painter {
    pub fn new(name: &str) -> Self {
        let family = family(name);
        Self {
            family,
            headings: [".md", ".markdown", ".mdx"]
                .iter()
                .any(|end| name.ends_with(end)),
            // README and LICENSE have no ending.
            prose: family.is_none()
                && (!name.trim_start_matches('.').contains('.')
                    || [".txt", ".text", ".rst", ".adoc", ".org"]
                        .iter()
                        .any(|end| name.ends_with(end))),
            fenced: false,
            open: None,
        }
    }
    /// Whether two painters have the same multiline state entering the next line.
    pub fn same_state(&self, other: &Self) -> bool {
        self.fenced == other.fenced && self.open == other.open
    }
    /// Copy multiline state after painting a shared context line once.
    pub fn sync_state_from(&mut self, other: &Self) {
        self.fenced = other.fenced;
        self.open = other.open;
    }
    /// Words meant for people, where a line is a paragraph.
    pub fn is_prose(&self) -> bool {
        self.headings || self.prose
    }
    /// Whether the line that was just painted may go on below.
    pub fn flows(&self, text: &str) -> bool {
        let text = text.trim_start();
        self.is_prose() && !(self.headings && (self.fenced || text.starts_with(['|', '`'])))
    }
    pub fn line(&mut self, text: &str) -> Vec<(Range<usize>, Ink)> {
        if self.headings {
            if text.trim_start().starts_with("```") {
                self.fenced = !self.fenced
            }
            let marks = text.bytes().take_while(|b| *b == b'#').count();
            let heads = (1..=6).contains(&marks) && text[marks..].starts_with(' ');
            return if heads && !self.fenced {
                vec![(0..text.len(), Ink::Word)]
            } else {
                vec![]
            };
        }
        let Some(f) = self.family else { return vec![] };
        let mut inks = vec![];
        let mut at = 0;
        if let Some((end, ink)) = self.open {
            let Some(found) = text.find(end) else {
                return if text.is_empty() {
                    inks
                } else {
                    vec![(0..text.len(), ink)]
                };
            };
            at = found + end.len();
            self.open = None;
            inks.push((0..at, ink))
        }
        // The letter before, as far as words are concerned.
        let mut before = ' ';
        while let Some(c) = text[at..].chars().next() {
            let rest = &text[at..];
            let starts = |mark: &&&str| {
                rest.starts_with(**mark)
                    // "https://", "$#" and "a#b" are no comments.
                    && !(**mark == "//" && before == ':')
                    && !(**mark == "#" && !before.is_whitespace())
            };
            if f.line.iter().find(starts).is_some() {
                inks.push((at..text.len(), Ink::Comment));
                break;
            }
            let long = f.long.iter().find(|q| rest.starts_with(**q));
            let block = f.block.filter(|(start, _)| rest.starts_with(start));
            let spans = block
                .map(|(start, end)| (start, end, Ink::Comment))
                .or(long.map(|q| (*q, *q, Ink::Quote)));
            if let Some((start, end, ink)) = spans {
                let from = at;
                match rest[start.len()..].find(end) {
                    Some(found) => at += start.len() + found + end.len(),
                    None => {
                        self.open = Some((end, ink));
                        at = text.len()
                    }
                }
                inks.push((from..at, ink));
                before = ' ';
                continue;
            }
            if f.quotes.contains(c)
                && let Some(length) = quoted(rest, c, f.letters && c == '\'')
            {
                inks.push((at..at + length, Ink::Quote));
                at += length;
                before = c;
                continue;
            }
            if c.is_alphabetic() || c == '_' {
                let part = |c: char| c.is_alphanumeric() || c == '_';
                let length = rest.find(|c| !part(c)).unwrap_or(rest.len());
                let word = &rest[..length];
                // `self.type` and `$for` are names, `#if` is not.
                if !part(before)
                    && !matches!(before, '.' | '$' | '-' | '@')
                    && !rest[length..].starts_with('-')
                    && f.words.binary_search(&word).is_ok()
                {
                    inks.push((at..at + length, Ink::Word))
                }
                before = word.chars().next_back().unwrap_or(' ');
                at += length;
                continue;
            }
            before = c;
            at += c.len_utf8()
        }
        inks
    }
}
/// How long the string at the start is, with its quotes. One that does not end
/// in its line was an apostrophe, or something this does not understand.
fn quoted(text: &str, quote: char, letter: bool) -> Option<usize> {
    let mut escaped = false;
    for (inside, (at, c)) in text.char_indices().skip(1).enumerate() {
        if c == quote && !escaped {
            let fits = !letter || inside == 1 || text[1..].starts_with('\\') && inside <= 10;
            return fits.then_some(at + 1);
        }
        escaped = c == '\\' && !escaped
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The parts with a color, as "ink:text".
    fn painted(name: &str, text: &str) -> Vec<String> {
        let mut painter = Painter::new(name);
        let mut out = vec![];
        for line in text.lines() {
            let mut end = 0;
            for (range, ink) in painter.line(line) {
                assert!(range.start >= end && range.end <= line.len(), "{line:?}");
                end = range.end;
                out.push(format!("{ink:?}:{}", &line[range]))
            }
        }
        out
    }
    #[::core::prelude::v1::test]
    fn the_parts_of_a_line_are_told_apart() {
        assert_eq!(
            painted("a.rs", "let x = \"a // b\"; // é \"no\""),
            ["Word:let", "Quote:\"a // b\"", "Comment:// é \"no\""]
        );
        assert_eq!(
            painted("a.rs", "fn f<'a>(c: &'a str) { '\\n'; 'x' }"),
            ["Word:fn", "Quote:'\\n'", "Quote:'x'"]
        );
        assert_eq!(painted("a.ts", "see https://x.y/z"), Vec::<String>::new());
        assert_eq!(painted("a.sh", "echo $# a#b # c"), ["Comment:# c"]);
        assert_eq!(painted("a.js", "a.type = \"\\\"\""), ["Quote:\"\\\"\""]);
        assert_eq!(
            painted("a.yaml", "on: don't # yes"),
            ["Comment:# yes"],
            "an apostrophe is no string"
        );
    }
    #[::core::prelude::v1::test]
    fn what_is_open_goes_on_in_the_next_line() {
        assert_eq!(
            painted("a.c", "a /* b\nc\nd */ if"),
            ["Comment:/* b", "Comment:c", "Comment:d */", "Word:if"]
        );
        assert_eq!(
            painted("a.py", "\"\"\"One\ntwo\"\"\" + 1"),
            ["Quote:\"\"\"One", "Quote:two\"\"\""]
        );
    }
    #[::core::prelude::v1::test]
    fn prose_stays_plain() {
        assert!(painted("notes.txt", "if \"this\" # that").is_empty());
        assert_eq!(
            painted("a.md", "# One\n#no\n```\n# not\n```\n## Two"),
            ["Word:# One", "Word:## Two"]
        );
    }
    #[::core::prelude::v1::test]
    fn keyword_tables_are_sorted() {
        for table in [WORDS, SHELL, SQL, DATA] {
            assert!(table.windows(2).all(|w| w[0] < w[1]));
        }
    }
    #[::core::prelude::v1::test]
    fn anything_can_be_painted() {
        for name in [
            "a.rs", "a.js", "a.py", "a.html", "a.sql", "a.md", "makefile",
        ] {
            painted(
                name,
                "'\"\"\"é'\\\n\\\"`${ü}`/*😀\n*/ --é '''\n<!-- ß\n-->'\\",
            );
        }
    }
}
