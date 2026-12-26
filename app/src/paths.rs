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
