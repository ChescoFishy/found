//! What macOS calls each type of file. Asked once per extension: the answers
//! come from a database in another process and never change while running.
use super::*;
use locale::trf;
use objc2_uniform_type_identifiers::{
    UTType, UTTypeApplication, UTTypeExecutable, UTTypeInternetLocation, UTTypeScript,
};
use std::sync::{LazyLock, RwLock};

#[derive(Clone)]
struct Known {
    kind: Arc<str>,
    /// A type macOS knows, not one made up for an unknown extension.
    known: bool,
    /// Opening it runs something.
    runs: bool,
}
static KINDS: LazyLock<RwLock<HashMap<String, Known>>> = LazyLock::new(Default::default);
/// These have types that don't say that they run.
const RUN: [&str; 14] = [
    "command", "tool", "terminal", "workflow", "action", "pkg", "mpkg", "jar", "scpt", "scptd",
    "webloc", "inetloc", "fileloc", "url",
];

fn about(ext: &str) -> Known {
    if let Some(known) = KINDS.read().unwrap().get(ext) {
        return known.clone();
    }
    let key = ext.to_lowercase();
    let known = KINDS.read().unwrap().get(&key).cloned();
    let answer = known.unwrap_or_else(|| {
        objc2::rc::autoreleasepool(|_| {
            let kind = UTType::typeWithFilenameExtension(&NSString::from_str(&key));
            let words = kind.as_ref().and_then(|t| t.localizedDescription());
            let words = words.map_or_else(
                || trf("%@ file", &[&ext.to_uppercase()]),
                |w| capitalized(&w.to_string()),
            );
            // Type constants from the system, valid for the whole run.
            let runners = unsafe {
                [
                    UTTypeExecutable,
                    UTTypeScript,
                    UTTypeApplication,
                    UTTypeInternetLocation,
                ]
            };
            Known {
                kind: words.into(),
                known: kind.as_ref().is_some_and(|t| !t.isDynamic()),
                runs: RUN.contains(&key.as_str())
                    || kind.is_some_and(|t| runners.iter().any(|r| t.conformsToType(r))),
            }
        })
    });
    let mut all = KINDS.write().unwrap();
    all.insert(key, answer.clone());
    all.insert(ext.to_owned(), answer.clone());
    answer
}
/// Some of the system's own descriptions start in lowercase.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}
/// The part after the last dot, unless the dot only marks a hidden file.
pub fn extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(at) if at > 0 => &name[at + 1..],
        _ => "",
    }
}
pub fn kind(e: &Entry) -> Arc<str> {
    static WORDS: LazyLock<[Arc<str>; 3]> =
        LazyLock::new(|| ["Alias", "Folder", "Document"].map(|w| tr(w).into()));
    if e.is_symlink {
        WORDS[0].clone()
    } else if e.is_folder() {
        WORDS[1].clone()
    } else {
        match extension(&e.name) {
            "" => WORDS[2].clone(),
            ext => about(ext).kind,
        }
    }
}
/// What Unicode calls ignorable when drawing, and what changes the direction.
fn is_unseen(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}'..='\u{1160}' | '\u{17B4}'..='\u{17B5}'
        | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
        | '\u{FFA0}' | '\u{FFF0}'..='\u{FFF8}' | '\u{1BCA0}'..='\u{1BCA3}'
        | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}')
}
/// Letters of a few scripts that are drawn as a dot.
const DOT_LETTERS: [char; 9] = [
    '\u{1427}', '\u{318D}', '\u{A4F8}', '\u{A4F9}', '\u{A4FA}', '\u{A4FB}', '\u{A4FC}', '\u{A4FD}',
    '\u{A78F}',
];
/// Only an extension that adds nothing to the icon can go. In "Notes 2.0" the
/// end is part of the name, "invoice.pdf.app" must not pass for a PDF, and
/// what runs something when opened should say so.
pub fn can_hide_extension(name: &str) -> bool {
    let ext = extension(name);
    if ext.is_empty() {
        return false;
    }
    // Characters that turn the text around or can't be seen are no accident.
    if name.chars().any(is_unseen) {
        return false;
    }
    let stem = &name[..name.len() - ext.len() - 1];
    let mut after_dots = stem.split('.').skip(1);
    if ext.eq_ignore_ascii_case("app") {
        // Any sign that isn't known here could pass for a dot, so only the
        // plain ones will do, and dots only as in "Python 3.12".
        let plain = |c: char| {
            c.is_ascii_digit()
                || " .-_&+'’(),!".contains(c)
                || c.is_alphabetic() && !DOT_LETTERS.contains(&c)
        };
        return stem.chars().all(plain)
            && after_dots.all(|part| {
                let number = part.split(' ').next().unwrap_or_default();
                !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
            });
    }
    // Nothing else that is hidden runs, so another ending is only confusing.
    if after_dots.any(|part| part.split(' ').any(|word| about(word).known)) {
        return false;
    }
    let about = about(ext);
    about.known && !about.runs
}

#[::core::prelude::v1::test]
fn only_harmless_extensions_can_go() {
    assert!(can_hide_extension("photo.jpg"));
    assert!(can_hide_extension("Safari.app"));
    assert!(!can_hide_extension("Notes 2.0"));
    assert!(!can_hide_extension("invoice.pdf.app"));
    assert!(can_hide_extension("Python 3.12.app"));
    assert!(can_hide_extension("Xcode 26.1 beta.app"));
    assert!(!can_hide_extension("invoice.pdf copy.jpg"));
    for trick in [
        "invoice\u{2024}pdf.app",
        "invoice\u{22C5}pdf.app",
        "invoice\u{2E33}pdf.app",
        "invoice\u{A4F8}pdf.app",
        "invoice\u{660}pdf.app",
        "invoice\u{6F0}pdf.app",
        "invoice.pdf (1).app",
        "invoice.p d f.app",
        "invoice.pdf .app",
        "invoice.7z.app",
        "invoice\u{202E}fdp.app",
        "invoice.p\u{AD}df.app",
        "invoice.\u{440}df.app",
    ] {
        assert!(!can_hide_extension(trick), "{trick:?}");
    }
    assert!(!can_hide_extension("run.command"));
    assert!(!can_hide_extension(".zshrc"));
    assert_eq!(extension("a.tar.gz"), "gz");
}
