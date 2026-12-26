//! The Swift app's Spanish table is the only copy of those translations.
//! Text that exists only here has its own small table beside this file.
use super::*;
use std::sync::OnceLock;

static SPANISH: OnceLock<Option<HashMap<String, String>>> = OnceLock::new();

/// Parse both tables away from the main thread, before the first window.
pub fn init() {
    table();
}
fn table() -> Option<&'static HashMap<String, String>> {
    SPANISH
        .get_or_init(|| {
            platform::language().starts_with("es").then(|| {
                parse(include_str!(
                    "../../macos/Resources/es.lproj/Localizable.strings"
                ))
                .chain(parse(include_str!("es.strings")))
                .collect()
            })
        })
        .as_ref()
}
fn parse(text: &str) -> impl Iterator<Item = (String, String)> {
    text.lines().filter_map(|line| {
        let (key, value) = line
            .trim()
            .strip_prefix('"')?
            .strip_suffix("\";")?
            .split_once("\" = \"")?;
        Some((key.replace("\\\"", "\""), value.replace("\\\"", "\"")))
    })
}
pub fn tr(key: &str) -> String {
    table()
        .and_then(|t| t.get(key))
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}
/// Fill the placeholders Apple's string tables use: %@ and %d in order of
/// appearance, or %1$@ and %2$d where a translation changes that order.
pub fn trf(key: &str, values: &[&dyn std::fmt::Display]) -> String {
    fill(&tr(key), values)
}
fn fill(text: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(text.len() + 24);
    let mut rest = text;
    let mut next = 0;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let (index, tail) = match tail.as_bytes() {
            [n @ b'1'..=b'9', b'$', ..] => ((n - b'1') as usize, &tail[2..]),
            _ => (next, tail),
        };
        if tail.starts_with(['@', 'd'])
            && let Some(value) = values.get(index)
        {
            out.push_str(&value.to_string());
            next = index + 1;
            rest = &tail[1..];
        } else {
            out.push('%');
            rest = &rest[at + 1..];
        }
    }
    out.push_str(rest);
    out
}
/// "1 item", "12 items".
pub fn count(n: usize) -> String {
    if n == 1 {
        tr("1 item")
    } else {
        trf("%d items", &[&n])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn placeholders_follow_apples_order() {
        assert_eq!(fill("%d of %@", &[&3, &"ten"]), "3 of ten");
        assert_eq!(fill("“%2$@”: %1$@", &[&"a", &"b"]), "“b”: a");
        assert_eq!(fill("100% sure %@", &[&"a%d"]), "100% sure a%d");
    }
    #[::core::prelude::v1::test]
    fn both_tables_parse_completely() {
        for text in [
            include_str!("../../macos/Resources/es.lproj/Localizable.strings"),
            include_str!("es.strings"),
        ] {
            let lines = text.lines().filter(|l| l.starts_with('"')).count();
            assert_eq!(parse(text).count(), lines);
        }
    }
    /// What is written in the code, against what is translated.
    #[::core::prelude::v1::test]
    fn everything_said_can_be_said_in_spanish() {
        let table: HashMap<_, _> = parse(include_str!(
            "../../macos/Resources/es.lproj/Localizable.strings"
        ))
        .chain(parse(include_str!("es.strings")))
        .collect();
        let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut missing = vec![];
        while let Some(folder) = folders.pop() {
            for path in std::fs::read_dir(folder)
                .unwrap()
                .map(|e| e.unwrap().path())
            {
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let code = std::fs::read_to_string(&path).unwrap();
                let calls = ["tr", "trf"].map(|name| format!("{name}("));
                for (at, call) in calls.iter().flat_map(|c| code.match_indices(c.as_str())) {
                    // The end of a longer name, like from_str, is another thing.
                    if code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let said = code[at + call.len()..].trim_start().strip_prefix('"');
                    if let Some((key, _)) = said.and_then(|s| s.split_once('"'))
                        && !table.contains_key(key)
                    {
                        missing.push(key.to_owned())
                    }
                }
            }
        }
        assert!(missing.is_empty(), "{missing:#?}");
    }
}
