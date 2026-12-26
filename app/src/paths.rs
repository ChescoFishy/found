use super::*;
pub fn candidates(raw: &str, base: Option<&Path>) -> Vec<PathBuf> {
    let text: String = raw.chars().take(4096).collect();
    let mut s = text
        .lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("");
    for (l, r) in [
        ('\'', '\''),
        ('"', '"'),
        ('`', '`'),
        ('‘', '’'),
        ('“', '”'),
        ('<', '>'),
    ] {
        if let Some(inner) = s.strip_prefix(l).and_then(|s| s.strip_suffix(r)) {
            s = inner;
            break;
        }
    }
    if s.is_empty() {
        return vec![];
    }
    if s.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:")) {
        return url::Url::parse(s)
            .ok()
            .and_then(|u| u.to_file_path().ok())
            .into_iter()
            .collect();
    }
    let mut parts = vec![s.to_owned()];
    if s.contains('\\') {
        let mut chars = s.chars();
        let mut out = String::new();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next)
                }
            } else {
                out.push(c)
            }
        }
        parts.push(out);
    }
    parts
        .into_iter()
        .filter_map(|s| {
            let path = Path::new(&s);
            let path = if let Ok(rest) = path.strip_prefix("~") {
                home().join(rest)
            } else if path.is_absolute() {
                path.into()
            } else {
                base?.join(path)
            };
            let mut clean = PathBuf::new();
            for c in path.components() {
                if c == std::path::Component::ParentDir {
                    clean.pop();
                } else {
                    clean.push(c)
                }
            }
            Some(clean)
        })
        .collect()
}
pub fn complete(text: &str, base: &Path) -> Vec<PathBuf> {
    let Some(path) = candidates(text, Some(base)).pop() else {
        return vec![];
    };
    let (dir, prefix) = if text.ends_with('/') {
        (path.as_path(), String::new())
    } else {
        (
            path.parent().unwrap_or(base),
            found_core::name::fold(&name(&path)),
        )
    };
    listing::list(
        dir,
        prefix.starts_with('.'),
        settings::Options::default().order(),
    )
    .unwrap_or_default()
    .into_iter()
    .filter(|e| e.is_dir && found_core::name::fold(&e.name).starts_with(&prefix))
    .map(|e| e.path)
    .collect()
}
/// With `~` for the home folder.
pub fn short(path: &Path) -> String {
    match path.strip_prefix(home()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}
/// The name of a folder as macOS shows it, in the language of the system.
pub fn shown(path: &Path) -> String {
    let title = name(path);
    let known = path == Path::new("/Applications")
        || path.parent() == Some(home().as_path())
            && matches!(
                title.as_str(),
                "Desktop" | "Documents" | "Downloads" | "Pictures" | "Movies" | "Music"
            );
    if path == home().join(".Trash") {
        tr("Trash")
    } else if known {
        tr(&title)
    } else {
        title
    }
}
/// What all names start with, whatever the case it is written in.
pub fn common(names: impl IntoIterator<Item = String>) -> String {
    let mut names = names.into_iter();
    let first = names.next().unwrap_or_default();
    let same = |a: char, b: char| a.to_lowercase().eq(b.to_lowercase());
    let length = names.fold(first.chars().count(), |most, name| {
        let pairs = first.chars().zip(name.chars());
        pairs.take(most).take_while(|(a, b)| same(*a, *b)).count()
    });
    first.chars().take(length).collect()
}
#[::core::prelude::v1::test]
fn common_beginning_ignores_case() {
    let all = |names: &[&str]| common(names.iter().map(|s| s.to_string()));
    assert_eq!(all(&["Photos", "photo booth", "Phone"]), "Pho");
    assert_eq!(all(&["año 1", "Año 2"]), "año ");
    assert_eq!(all(&["one"]), "one");
    assert_eq!(all(&[]), "");
}
#[::core::prelude::v1::test]
fn home_is_a_tilde() {
    assert_eq!(short(&home()), "~");
    assert_eq!(short(&home().join("a/b")), "~/a/b");
    assert_eq!(short(Path::new("/a")), "/a");
}
#[::core::prelude::v1::test]
fn quoted_urls_and_shell() {
    assert_eq!(
        candidates(" ‘file:///a%20b’\nignored", None),
        vec![PathBuf::from("/a b")]
    );
    assert_eq!(
        candidates(r"../a\ b", Some(Path::new("/x/y"))),
        vec![PathBuf::from(r"/x/a\ b"), PathBuf::from("/x/a b")]
    );
    assert!(candidates("relative", None).is_empty());
}
