//! What a project is likely to be run and built with, from the files in it.
//! These are only offered: nothing runs that nobody has agreed to.
use super::Kind;
use serde::Deserialize;
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    path::Path,
};

#[derive(Default, Deserialize)]
struct Pkg {
    #[serde(default)]
    scripts: serde_json::Value,
}
#[derive(Default, Deserialize)]
struct Deno {
    #[serde(default)]
    tasks: serde_json::Value,
}

/// Files that say a folder is a project that can be run or built.
const MARKS: &[&str] = &[
    "package.json",
    "deno.json",
    "Cargo.toml",
    "go.mod",
    "Package.swift",
    "Makefile",
    "makefile",
    "justfile",
    "pyproject.toml",
    "manage.py",
    "artisan",
    "Gemfile",
    "compose.yaml",
    "compose.yml",
    "docker-compose.yml",
    "docker-compose.yaml",
    "gradlew",
    "pom.xml",
    "CMakeLists.txt",
];
pub fn marks(name: &str) -> bool {
    MARKS.contains(&name)
}

/// The best for each comes first. Reads the disk.
pub fn all(dir: &Path) -> Vec<(Kind, String)> {
    use Kind::*;
    let Ok(rd) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let entries: HashSet<OsString> = rd.filter_map(Result::ok).map(|e| e.file_name()).collect();
    let has = |name: &str| entries.contains(OsStr::new(name));
    let has_nested = |name: &str| dir.join(name).exists();
    let read = |name: &str| {
        if !has(name) {
            return None;
        }
        let path = dir.join(name);
        let about = path.metadata().ok()?;
        (about.is_file() && about.len() < 1 << 20)
            .then(|| std::fs::read_to_string(path).ok())
            .flatten()
    };
    let mut found: Vec<(Kind, String)> = vec![];
    let mut add = |kind, command: &str| {
        if !found.iter().any(|(k, c)| *k == kind && c == command) {
            found.push((kind, command.to_owned()))
        }
    };
    if let Some(text) = read("package.json") {
        let pkg: Pkg = serde_json::from_str(&text).unwrap_or_default();
        let tool = [
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
            ("bun.lock", "bun"),
            ("bun.lockb", "bun"),
        ];
        let tool = tool.iter().find(|(lock, _)| has(lock));
        let tool = tool.map_or("npm", |(_, tool)| tool);
        for (kind, script) in [
            (Run, "dev"),
            (Run, "start"),
            (Run, "serve"),
            (Build, "build"),
        ] {
            if pkg.scripts[script].is_string() {
                add(kind, &format!("{tool} run {script}"))
            }
        }
    }
    if let Some(text) = read("deno.json") {
        let deno: Deno = serde_json::from_str(&text).unwrap_or_default();
        for (kind, task) in [(Run, "dev"), (Run, "start"), (Build, "build")] {
            if deno.tasks[task].is_string() {
                add(kind, &format!("deno task {task}"))
            }
        }
    }
    if let Some(text) = read("Cargo.toml") {
        // A library has nothing to run.
        if text.contains("[[bin]]") || has_nested("src/main.rs") || has_nested("src/bin") {
            add(Run, "cargo run")
        }
        add(Build, "cargo build")
    }
    if has("go.mod") {
        if has("main.go") {
            add(Run, "go run .")
        }
        add(Build, "go build ./...")
    }
    if has("Package.swift") {
        add(Run, "swift run");
        add(Build, "swift build")
    }
    for (file, tool) in [
        ("justfile", "just"),
        ("Makefile", "make"),
        ("makefile", "make"),
    ] {
        let Some(text) = read(file) else { continue };
        let targets = targets(&text);
        let known = |name: &str| targets.contains(&name);
        for name in ["run", "dev", "start", "serve"] {
            if known(name) {
                add(Run, &format!("{tool} {name}"))
            }
        }
        if known("build") {
            add(Build, &format!("{tool} build"))
        } else if tool == "make" && !targets.is_empty() {
            add(Build, "make")
        }
    }
    if has("manage.py") {
        add(Run, "python3 manage.py runserver")
    } else if has("pyproject.toml") {
        let python = if has("uv.lock") { "uv run" } else { "python3" };
        for file in ["main.py", "app.py"] {
            if has(file) {
                add(Run, &format!("{python} {file}"))
            }
        }
        if has("uv.lock") {
            add(Build, "uv build")
        }
    }
    if has("artisan") {
        add(Run, "php artisan serve")
    }
    if has("Gemfile") && has_nested("bin/rails") {
        add(Run, "bin/rails server")
    }
    if has("gradlew") {
        add(Run, "./gradlew run");
        add(Build, "./gradlew build")
    }
    if has("pom.xml") {
        add(Build, "mvn package")
    }
    if has("CMakeLists.txt") {
        add(Build, "cmake -B build && cmake --build build")
    }
    let compose = [
        "compose.yaml",
        "compose.yml",
        "docker-compose.yml",
        "docker-compose.yaml",
    ];
    if compose.iter().any(|name| has(name)) {
        add(Run, "docker compose up");
        add(Build, "docker compose build")
    }
    found
}
/// The names a Makefile or a justfile has something to do for.
fn targets(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| !l.starts_with([' ', '\t', '#', '.']))
        .filter_map(|l| {
            let (names, rest) = l.split_once(':')?;
            // `a := b` gives a name to something.
            (!rest.starts_with('=') && !names.contains('=')).then_some(names)
        })
        .flat_map(str::split_whitespace)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn offered(files: &[(&str, &str)]) -> Vec<(Kind, String)> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("found-suggest-{}-{n}", std::process::id()));
        for (name, text) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap()
        }
        let found = all(&dir);
        let _ = std::fs::remove_dir_all(dir);
        found
    }
    fn first(files: &[(&str, &str)]) -> [Option<String>; 2] {
        let all = offered(files);
        [Kind::Run, Kind::Build]
            .map(|kind| all.iter().find(|(k, _)| *k == kind).map(|(_, c)| c.clone()))
    }
    fn some(run: &str, build: &str) -> [Option<String>; 2] {
        [run, build].map(|s| (!s.is_empty()).then(|| s.to_owned()))
    }
    #[::core::prelude::v1::test]
    fn each_project_is_offered_its_own_tools() {
        let scripts = r#"{"scripts": {"start": "a", "dev": "b", "build": "c"}}"#;
        let package = ("package.json", scripts);
        assert_eq!(first(&[package]), some("npm run dev", "npm run build"));
        assert_eq!(
            first(&[package, ("pnpm-lock.yaml", "")]),
            some("pnpm run dev", "pnpm run build")
        );
        let cargo = ("Cargo.toml", "[package]");
        assert_eq!(first(&[cargo]), some("", "cargo build"));
        assert_eq!(
            first(&[cargo, ("src/main.rs", "")]),
            some("cargo run", "cargo build")
        );
        assert_eq!(first(&[("notes.txt", "")]), some("", ""));
        // One that is broken offers nothing, and is no trouble.
        assert_eq!(first(&[("package.json", "{")]), some("", ""));
        assert_eq!(
            first(&[("package.json", r#"{"scripts": 3}"#)]),
            some("", "")
        );
        // Extra fields are skipped cleanly; deno.json and nested probes still work.
        let big_pkg = r#"{"name":"x","dependencies":{"a":"1","b":{"c":[1,2,3]}},"scripts":{"serve":"s","build":42}}"#;
        assert_eq!(first(&[("package.json", big_pkg)]), some("npm run serve", ""));
        assert_eq!(
            first(&[("deno.json", r#"{"imports":{"a":"b"},"tasks":{"dev":"d","build":"b"}}"#)]),
            some("deno task dev", "deno task build")
        );
        assert_eq!(
            first(&[("Cargo.toml", "[[bin]]\nname = \"a\"")]),
            some("cargo run", "cargo build")
        );
        assert_eq!(first(&[("Gemfile", "")]), some("", ""));
        assert_eq!(
            first(&[("Gemfile", ""), ("bin/rails", "")]),
            some("bin/rails server", "")
        );
        assert!(all(Path::new("/nonexistent-found-suggest-dir")).is_empty());
    }
    #[::core::prelude::v1::test]
    fn a_makefile_is_asked_for_its_targets() {
        let text = "CC := gcc\n.PHONY: run\n# build: no\nall: app\nrun test: app\n\t./app: x\n";
        assert_eq!(targets(text), ["all", "run", "test"]);
        assert_eq!(first(&[("Makefile", text)]), some("make run", "make"));
        assert_eq!(first(&[("Makefile", "A = 1\n")]), some("", ""));
        let just = "set shell := [\"zsh\"]\nserve:\n  a\nbuild:\n  b\n";
        assert_eq!(
            first(&[("justfile", just)]),
            some("just serve", "just build")
        );
    }
}
