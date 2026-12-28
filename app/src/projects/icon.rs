//! The picture a project has of itself: the icon of its app, or else the one
//! of its site. Only names and places that are meant for one count, since any
//! project can have pictures called "icon" that say nothing about it.
use super::*;

const MOST: usize = 1500;
const DEEPEST: usize = 4;
const LARGEST: u64 = 12 * 1024 * 1024;
/// Where projects keep what belongs to them as a whole.
const PLACES: [&str; 32] = [
    "app",
    "assets",
    "asset",
    "brand",
    "branding",
    "client",
    "desktop",
    "frontend",
    "icon",
    "icons",
    "image",
    "images",
    "imagenes",
    "img",
    "logo",
    "media",
    "packaging",
    "public",
    "publico",
    "público",
    "recursos",
    "res",
    "resources",
    "site",
    "src",
    "src-tauri",
    "static",
    "ui",
    "web",
    "website",
    "www",
    "docs",
];
/// Made, borrowed, or about something else than the project.
const ELSEWHERE: [&str; 17] = [
    "build",
    "coverage",
    "demo",
    "demos",
    "DerivedData",
    "dist",
    "example",
    "examples",
    "fixtures",
    "node_modules",
    "out",
    "Pods",
    "target",
    "test",
    "tests",
    "vendor",
    "venv",
];
const ANDROID: &str = "android/app/src/main/res/mipmap-xxxhdpi/ic_launcher.png";

/// The lower, the more likely it is the one: what it is called, then how it is
/// drawn.
fn rank(name: &str, usual: bool) -> Option<(u8, u8)> {
    let name = name.to_lowercase();
    let (stem, ending) = name.rsplit_once('.')?;
    let drawn = ["icns", "svg", "png", "webp", "ico"];
    let drawn = drawn.iter().position(|e| *e == ending)? as u8;
    // As in icon-512x512 and icon@2x.
    let sized = |c: char| c.is_ascii_digit() || matches!(c, 'x' | '-' | '_' | '@');
    let kind = match stem.trim_end_matches(sized) {
        "appicon" | "app-icon" | "app_icon" => 0,
        _ if !usual => return None,
        "icon" | "icono" => 1,
        "apple-touch-icon" | "android-chrome" => 2,
        "logo" => 3,
        "favicon" => 4,
        _ => return None,
    };
    Some((kind, drawn))
}
pub fn find(root: &Path) -> Option<PathBuf> {
    let mut queue = VecDeque::from([(root.to_owned(), 0, true)]);
    let mut left = MOST;
    let mut best = None;
    'walk: while let Some((dir, depth, usual)) = queue.pop_front() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        // Its files are sizes of one icon, with names of all kinds.
        let set = dir.file_name().is_some_and(|n| n == "AppIcon.appiconset");
        for entry in entries.flatten() {
            if left == 0 {
                break 'walk;
            }
            left -= 1;
            let (Ok(kind), name) = (entry.file_type(), entry.file_name()) else {
                continue;
            };
            let name = name.to_string_lossy();
            if kind.is_dir() {
                let skip = name.starts_with('.') || ELSEWHERE.contains(&&*name);
                if depth < DEEPEST && !skip {
                    let named = name.to_lowercase();
                    let usual = usual && PLACES.contains(&&*named);
                    queue.push_back((entry.path(), depth + 1, usual))
                }
            } else if kind.is_file() {
                let rank = if set {
                    name.ends_with(".png").then_some((0, 2))
                } else {
                    rank(&name, usual)
                };
                let Some((kind, drawn)) = rank else { continue };
                let size = entry.metadata().map_or(0, |m| m.len());
                if size == 0 || size > LARGEST {
                    continue;
                }
                let this = (kind, depth, drawn, std::cmp::Reverse(size), entry.path());
                if best.as_ref().is_none_or(|best| this < *best) {
                    best = Some(this)
                }
            }
        }
    }
    let android = || {
        let icon = Some(root.join(ANDROID));
        icon.filter(|p| {
            let known = p.symlink_metadata();
            known.is_ok_and(|m| m.is_file() && (1..=LARGEST).contains(&m.len()))
        })
    };
    best.map(|(.., path)| path).or_else(android)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn the_icon_of_a_project_is_one_that_is_meant_for_it() {
        let f = crate::projects::tests::Fixture::new();
        let root = &f.0;
        let put = |file: &str, size: usize| {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, vec![1; size]).unwrap()
        };
        let found = || find(root).map(|p| p.strip_prefix(root).unwrap().to_owned());
        // Not about the project: a part of its interface, a demo, a library.
        put("src/components/icon.svg", 9);
        put("demos/img/icono.svg", 9);
        put("node_modules/thing/icon.png", 9);
        put("assets/icons/arrow.svg", 9);
        put("assets/icon.png", 0);
        assert_eq!(found(), None);
        for better in [
            "public/favicon.ico",
            "public/logo.svg",
            "public/apple-touch-icon.png",
            "web/publico/img/icono.svg",
            "assets/icon-512x512.png",
            "assets/icon.svg",
            "Orbit/Assets.xcassets/AppIcon.appiconset/16.png",
        ] {
            put(better, 9);
            assert_eq!(found(), Some(better.into()));
        }
        let large = "Orbit/Assets.xcassets/AppIcon.appiconset/mac 512.png";
        put(large, 90);
        assert_eq!(found(), Some(large.into()));
    }
}
