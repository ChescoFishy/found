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
    let expanded = expand(s, |name| std::env::var(name).ok());
    let s = expanded.as_str();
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
    // "main.rs:42:7", as compilers say where something is.
    let files: Vec<_> = parts.iter().filter_map(|s| without_line(s)).collect();
    parts.extend(files.into_iter().map(str::to_owned).collect::<Vec<_>>());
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
/// The file of a place in it, if that is what it says.
fn without_line(text: &str) -> Option<&str> {
    let mut left = text.trim_end_matches(':');
    for _ in 0..2 {
        match left.rsplit_once(':') {
            Some((file, n)) if !file.is_empty() && n.parse::<u32>().is_ok() => left = file,
            _ => break,
        }
    }
    (left != text).then_some(left)
}
/// `$HOME/x` and `${HOME}/x`, wherever a step of the path begins. What is not
/// set stays as it is: a folder can be called that.
fn expand(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    if !text.contains('$') {
        return text.to_owned();
    }
    let step = |step: &str| {
        let name = step.strip_prefix('$')?;
        let name = name
            .strip_prefix('{')
            .map_or(Some(name), |n| n.strip_suffix('}'))?;
        value(name).filter(|v| !v.is_empty())
    };
    let steps: Vec<_> = text
        .split('/')
        .map(|s| step(s).unwrap_or_else(|| s.to_owned()))
        .collect();
    steps.join("/")
}
/// A folder that goes on from what is typed, and which letters of its name were.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub path: PathBuf,
    pub marks: Vec<u32>,
}
impl From<PathBuf> for Place {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            marks: vec![],
        }
    }
}
#[derive(Default)]
pub struct Completion {
    pub places: Vec<Place>,
    /// There is something at exactly this path.
    pub exact: bool,
    /// Without either: the first step that is missing, and where it is missing.
    pub gone: Option<(String, PathBuf)>,
}
/// More ways than these are not followed at once.
const WAYS: usize = 12;

/// The folders in `dir` that fit a step someone typed, best first: those that
/// begin with it, and only if there are none, those with its letters in order.
fn fitting(dir: &Path, typed: &str) -> Vec<(i32, Place)> {
    let order = settings::Options::default().order();
    let hidden = if typed.starts_with('.') {
        listing::Hidden::All
    } else {
        listing::Hidden::None
    };
    let inside = archive::peek(dir, hidden, order, &Default::default()).unwrap_or_default();
    let place = |e: &Entry| e.is_dir && !e.is_package || archive::enters(e);
    let folders = inside.into_iter().filter(place);
    let folders: Vec<_> = folders.map(|e| (name(&e.path), e.path)).collect();
    let typed = found_core::name::fold(typed);
    let begins = |name: &str| found_core::name::fold(name).starts_with(&typed);
    let some = folders.iter().any(|(name, _)| begins(name));
    let mut fitting: Vec<_> = folders
        .into_iter()
        .filter(|(name, _)| !some || begins(name))
        .filter_map(|(name, path)| {
            let (score, marks) = found_core::fuzzy::score_one(&typed, &name)?;
            Some((score, Place { path, marks }))
        })
        .collect();
    // Those that begin with it stay in the order of their names.
    if !some {
        fitting.sort_by_key(|(score, _)| std::cmp::Reverse(*score))
    }
    fitting
}
/// What a path that is still being typed can become. Each step can be only a
/// few letters: `~/p/or/s` finds `~/Projects/orbit/src`.
pub fn complete(text: &str, base: &Path) -> Completion {
    let Some(path) = candidates(text, Some(base)).pop() else {
        return Completion::default();
    };
    // `.` and `..` are steps no more in `path`; a dot begins a hidden name.
    let trimmed = text.trim();
    let tail = trimmed.rsplit('/').next().unwrap_or_default();
    let hidden = tail == ".";
    let open =
        hidden || tail.is_empty() || tail == ".." || trimmed == "~" || path.parent().is_none();
    let (above, last) = if open {
        (
            path.as_path(),
            if hidden { ".".into() } else { String::new() },
        )
    } else {
        (path.parent().unwrap_or(base), name(&path))
    };
    let known = above.ancestors().find(|p| archive::is_place(p));
    let known = known.unwrap_or(Path::new("/")).to_owned();
    let rest = above.strip_prefix(&known).unwrap_or(Path::new(""));
    let mut ways = vec![(0, known.clone())];
    for step in rest.components() {
        let step = step.as_os_str().to_string_lossy();
        let mut next: Vec<_> = ways
            .iter()
            .flat_map(|(before, dir)| {
                let exact = dir.join(&*step);
                if archive::is_place(&exact) {
                    return vec![(before + 200, exact)];
                }
                let fits = fitting(dir, &step).into_iter();
                fits.map(|(score, p)| (before + score, p.path)).collect()
            })
            .collect();
        next.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        next.truncate(WAYS);
        ways = next
    }
    let one = ways.len() == 1;
    let mut found: Vec<_> = ways
        .iter()
        .flat_map(|(before, dir)| {
            let fits = fitting(dir, &last).into_iter();
            fits.map(move |(score, place)| (before + score, place))
        })
        .collect();
    if !one {
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score))
    }
    let places: Vec<_> = found.into_iter().map(|(_, place)| place).take(60).collect();
    let exact = path.symlink_metadata().is_ok() || archive::is_place(&path) || {
        let packed = known != Path::new("/") && archive::is_within(&path);
        packed && archive::is_place(&known) && archive::entry(&path).is_some()
    };
    let gone = (!exact && places.is_empty()).then(|| {
        let left = path.strip_prefix(&known).ok();
        let first = left.and_then(|rest| rest.components().next());
        let first = first.map_or_else(|| last.clone(), |c| name(Path::new(c.as_os_str())));
        (first, known)
    });
    Completion {
        places,
        exact,
        gone,
    }
}
/// With `~` for the home folder.
pub fn short(path: &Path) -> String {
    match path.strip_prefix(home_dir()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}
/// From one folder to a file, as in `../src/main.rs`.
pub fn between(from: &Path, to: &Path) -> String {
    let same = from.components().zip(to.components());
    let same = same.take_while(|(a, b)| a == b).count();
    let up = from.components().skip(same).map(|_| "..".as_ref());
    let down = to.components().skip(same).map(|c| c.as_os_str());
    let path: PathBuf = up.chain(down).collect();
    if path.as_os_str().is_empty() {
        ".".into()
    } else {
        path.display().to_string()
    }
}
/// The project a file is in: the nearest folder around it with a repository,
/// or else with what a language keeps at the top of one. Asks the disk.
pub fn project(path: &Path) -> Option<PathBuf> {
    const TOPS: [&str; 8] = [
        "Cargo.toml",
        "package.json",
        "go.mod",
        "pyproject.toml",
        "Package.swift",
        "Gemfile",
        "pom.xml",
        "CMakeLists.txt",
    ];
    let around = || {
        let outer = path.ancestors().skip(1).chain([path]);
        outer.filter(|p| *p != home() && p.parent().is_some())
    };
    let found = around().find(|p| p.join(".git").exists());
    let found = found.or_else(|| around().find(|p| TOPS.iter().any(|t| p.join(t).exists())));
    found.map(Path::to_owned)
}
/// The names of these folders, and for those called the same the nearest folder
/// around them that is not the same too.
pub fn told_apart(all: &[&Path]) -> Vec<(String, Option<String>)> {
    let names: Vec<_> = all.iter().map(|p| shown(p)).collect();
    let mut known: HashMap<&str, Vec<&Path>> = HashMap::new();
    for (name, path) in names.iter().zip(all) {
        let same = known.entry(name).or_default();
        if !same.contains(path) {
            same.push(path)
        }
    }
    let inside = |name: &str, path: &Path| {
        let others = &known[name];
        if others.len() < 2 {
            return None;
        }
        let mut around = path.ancestors().enumerate().skip(1);
        let apart = around.find(|(n, folder)| {
            let mut others = others.iter().filter(|p| **p != path);
            others.all(|p| p.ancestors().nth(*n).and_then(Path::file_name) != folder.file_name())
        });
        Some(shown(apart.map_or(path.parent()?, |(_, folder)| folder)))
    };
    let each = names.iter().zip(all);
    each.map(|(name, path)| (name.clone(), inside(name, path)))
        .collect()
}
pub fn titled(name: String, inside: Option<String>) -> String {
    match inside {
        Some(inside) => format!("{name} — {inside}"),
        None => name,
    }
}
/// The name of a folder as macOS shows it, in the language of the system.
pub fn shown(path: &Path) -> String {
    let title = name(path);
    let home = home_dir();
    if path.parent() == Some(home) {
        if title == ".Trash" {
            return tr("Trash");
        }
        if matches!(
            title.as_str(),
            "Desktop" | "Documents" | "Downloads" | "Pictures" | "Movies" | "Music"
        ) {
            return tr(&title);
        }
    } else if path == Path::new("/Applications") {
        return tr(&title);
    }
    title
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
    // The name as it is comes first: a file can be called that.
    let said = |text| candidates(text, None).pop().unwrap();
    assert_eq!(candidates("/a/b.rs:42:7", None).len(), 2);
    assert_eq!(said("/a/b.rs:42:7"), Path::new("/a/b.rs"));
    assert_eq!(said("/a/b.rs:42:"), Path::new("/a/b.rs"));
    assert_eq!(said("/a/12:30.txt"), Path::new("/a/12:30.txt"));
}
#[::core::prelude::v1::test]
fn variables_stand_for_steps() {
    let value = |name: &str| (name == "WORK").then(|| "/w".to_owned());
    assert_eq!(expand("$WORK/a", value), "/w/a");
    assert_eq!(expand("${WORK}", value), "/w");
    assert_eq!(expand("/a/$OTHER/b$WORK", value), "/a/$OTHER/b$WORK");
    let home = home();
    assert_eq!(candidates("$HOME/a", None), [home.join("a")]);
}
#[::core::prelude::v1::test]
fn a_few_letters_of_each_step_are_enough() {
    let root = std::env::temp_dir().join(format!("found-complete-{}", std::process::id()));
    for folder in [
        "Projects/orbit/src",
        "Projects/orbit/.git",
        "Projects/lantern/src",
        "Pictures/Oregon",
        "Public",
    ] {
        std::fs::create_dir_all(root.join(folder)).unwrap()
    }
    std::fs::write(root.join("Projects/orbit/notes.txt"), "").unwrap();
    let all = |text: &str| {
        let found = complete(text, &root);
        let below = |p: &Place| p.path.strip_prefix(&root).unwrap().display().to_string();
        found.places.iter().map(below).collect::<Vec<_>>()
    };
    assert_eq!(all("p/or/s"), ["Projects/orbit/src"]);
    assert_eq!(all("P"), ["Pictures", "Projects", "Public"]);
    assert_eq!(all("p/o"), ["Pictures/Oregon", "Projects/orbit"]);
    // Without one that begins like this, the letters in order.
    assert_eq!(all("pjs"), ["Projects"]);
    assert_eq!(all("Projects/orbit/"), ["Projects/orbit/src"]);
    assert_eq!(all("Projects/orbit/."), ["Projects/orbit/.git"]);
    assert_eq!(complete("P", &root).places[0].marks, [0]);
    assert!(complete("Projects/orbit/notes.txt", &root).exact);
    let lost = complete("Projects/orbit/zzz/more", &root);
    assert!(!lost.exact && lost.places.is_empty());
    assert_eq!(lost.gone, Some(("zzz".into(), root.join("Projects/orbit"))));
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn same_names_are_told_apart_by_what_is_around() {
        let all = ["/w/orbit/src", "/w/tide/src", "/w/docs"].map(Path::new);
        let told = |all: &[&Path]| -> Vec<String> {
            let told = told_apart(all).into_iter();
            told.map(|(name, inside)| titled(name, inside)).collect()
        };
        assert_eq!(told(&all), ["src — orbit", "src — tide", "docs"]);
        let all = ["/w/a/app/src", "/w/b/app/src", "/w/b/app/src"].map(Path::new);
        assert_eq!(told(&all), ["src — a", "src — b", "src — b"]);
        // Twice the same one is nothing to tell apart.
        assert_eq!(told(&[Path::new("/w/x"); 2]), ["x", "x"]);
    }
    #[::core::prelude::v1::test]
    fn a_path_from_another_folder_climbs_only_as_far_as_needed() {
        let from = |a: &str, b: &str| between(a.as_ref(), b.as_ref());
        assert_eq!(from("/w/orbit", "/w/orbit/src/main.rs"), "src/main.rs");
        assert_eq!(from("/w/orbit/docs", "/w/orbit/src"), "../src");
        assert_eq!(from("/w/orbit", "/w/orbit"), ".");
        assert_eq!(from("/w/orbit", "/w"), "..");
    }
    #[::core::prelude::v1::test]
    fn a_project_is_the_repository_around() {
        let top = std::env::temp_dir().join(format!("found-project-{}", std::process::id()));
        let inner = top.join("repo/crates/one/src");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::create_dir_all(top.join("repo/.git")).unwrap();
        std::fs::write(top.join("repo/crates/one/Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(top.join("plain/src")).unwrap();
        std::fs::write(top.join("plain/package.json"), "").unwrap();
        let of = |p: PathBuf| project(&p);
        let found = [
            of(inner.join("lib.rs")),
            of(top.join("plain/src")),
            of(top.join("repo")),
        ];
        std::fs::remove_dir_all(&top).unwrap();
        assert_eq!(found[0], Some(top.join("repo")));
        assert_eq!(found[1], Some(top.join("plain")));
        assert_eq!(found[2], Some(top.join("repo")));
    }
}
#[::core::prelude::v1::test]
fn completion_handles_root_and_tilde() {
    let root_entries = complete("/", Path::new("/tmp")).places;
    assert!(!root_entries.is_empty());
    assert!(
        root_entries
            .iter()
            .all(|p| p.path.parent() == Some(Path::new("/")))
    );

    let home_entries = complete("~", Path::new("/tmp")).places;
    assert!(
        home_entries
            .iter()
            .all(|p| p.path.parent() == Some(home_dir()))
    );
}
