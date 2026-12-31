use super::{extract::inner, *};
use found_core::ops::{Action, Conflict};
use operations::{Outcome, Work, execute};
use std::fs;
use std::io::Write;

/// A folder of its own for each test, gone when it ends.
struct Folder(PathBuf);
impl Folder {
    fn new(label: &str) -> Self {
        let name = format!("found-archive-{label}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("out")).unwrap();
        Self(path.canonicalize().unwrap())
    }
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }
    fn out(&self) -> PathBuf {
        self.0.join("out")
    }
    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap_or_default()
    }
    /// Everything under a folder, for nothing to be there that isn't meant to.
    fn all(&self) -> Vec<String> {
        fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
            for e in fs::read_dir(dir).unwrap().flatten() {
                let path = e.path();
                out.push(path.strip_prefix(root).unwrap().display().to_string());
                if e.file_type().unwrap().is_dir() {
                    walk(&path, root, out)
                }
            }
        }
        let mut out = vec![];
        walk(&self.0, &self.0, &mut out);
        out.sort();
        out
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One file of a zip written by hand, to be able to lie about it.
#[derive(Clone)]
struct Zipped {
    name: Vec<u8>,
    bytes: Vec<u8>,
    size: Option<u32>,
    flags: u16,
    mode: u32,
    packed: bool,
}
fn file(name: impl AsRef<[u8]>, text: &str) -> Zipped {
    Zipped {
        name: name.as_ref().to_vec(),
        bytes: text.into(),
        size: None,
        flags: 0,
        mode: 0o100644,
        packed: false,
    }
}
fn zip(files: &[Zipped]) -> Vec<u8> {
    let (mut out, mut list) = (vec![], vec![]);
    for f in files {
        let at = out.len() as u32;
        let mut crc = flate2::Crc::new();
        crc.update(&f.bytes);
        let body = if f.packed {
            let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
            z.write_all(&f.bytes).unwrap();
            z.finish().unwrap()
        } else {
            f.bytes.clone()
        };
        let mut facts = vec![];
        facts.extend(f.flags.to_le_bytes());
        facts.extend(if f.packed { [8, 0] } else { [0, 0] });
        // Noon on the first day of 2024.
        facts.extend((12u16 << 11).to_le_bytes());
        facts.extend((44u16 << 9 | 1 << 5 | 1).to_le_bytes());
        facts.extend(crc.sum().to_le_bytes());
        facts.extend((body.len() as u32).to_le_bytes());
        facts.extend(f.size.unwrap_or(f.bytes.len() as u32).to_le_bytes());
        facts.extend((f.name.len() as u16).to_le_bytes());
        facts.extend([0, 0]);
        out.extend(b"PK\x03\x04\x14\0");
        out.extend(&facts);
        out.extend(&f.name);
        out.extend(&body);
        list.extend(b"PK\x01\x02\x14\x03\x14\0");
        list.extend(&facts);
        list.extend([0; 6]);
        list.extend((f.mode << 16).to_le_bytes());
        list.extend(at.to_le_bytes());
        list.extend(&f.name);
    }
    let at = out.len() as u32;
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([(files.len() as u16).to_le_bytes(); 2].concat());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}
/// One page of a tar with its file, if it has one.
fn page(name: &[u8], kind: u8, link: &str, bytes: &[u8]) -> Vec<u8> {
    let mut page = vec![0; 512];
    page[..name.len()].copy_from_slice(name);
    page[100..108].copy_from_slice(b"0000644\0");
    page[124..136].copy_from_slice(format!("{:011o}\0", bytes.len()).as_bytes());
    page[136..148].copy_from_slice(b"14544000000\0");
    page[156] = kind;
    page[157..157 + link.len()].copy_from_slice(link.as_bytes());
    page[257..265].copy_from_slice(b"ustar\x0000");
    seal(&mut page);
    page.extend(bytes);
    page.resize(page.len().next_multiple_of(512), 0);
    page
}
fn seal(page: &mut [u8]) {
    page[148..156].fill(b' ');
    let sum: u32 = page[..512].iter().map(|b| u32::from(*b)).sum();
    page[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
}
fn tar(pages: &[Vec<u8>]) -> Vec<u8> {
    let mut all = pages.concat();
    all.extend([0; 1024]);
    all
}
fn gz(bytes: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    z.write_all(bytes).unwrap();
    z.finish().unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let order = settings::Options::default().order();
    let all = list(dir, listing::Hidden::All, order, &Stop::default()).unwrap();
    all.into_iter().map(|e| e.name).collect()
}
fn fails(dir: &Path) -> Option<Trouble> {
    let order = settings::Options::default().order();
    trouble(&list(dir, listing::Hidden::All, order, &Stop::default()).err()?)
}
fn run(work: Work) -> Outcome {
    execute(work, false, &async_channel::bounded(1).0)
}
fn copy(items: Vec<(PathBuf, PathBuf)>, policy: Option<Conflict>) -> Outcome {
    run(Work::Transfer(Action::Copy, items, policy))
}
fn unpack(file: &Path, into: &Path) -> Outcome {
    run(Work::Extract(vec![file.to_owned()], into.to_owned()))
}
fn whys(out: &Outcome) -> Vec<(String, &str)> {
    let all = out.errors.iter();
    all.map(|(p, why)| (name(p), why.as_str())).collect()
}

#[::core::prelude::v1::test]
fn archives_go_by_their_names() {
    let is = |name: &str| is_name(name.as_bytes());
    for name in [
        "a.zip",
        "A.ZIP",
        "a.tar",
        "a.b.tar.gz",
        "x.tgz",
        "x.tar.xz",
        "lib.jar",
    ] {
        assert!(is(name), "{name}")
    }
    for name in [
        "a.docx",
        "a.gz",
        ".zip",
        ".tar.gz",
        "zip",
        "a.zip.txt",
        "a.app",
        "a.xz",
        "",
    ] {
        assert!(!is(name), "{name}")
    }
    assert_eq!(stem("a.b.tar.gz"), "a.b");
    assert_eq!(stem("Site 2.zip"), "Site 2");
}
#[::core::prelude::v1::test]
fn a_folder_called_like_an_archive_is_a_folder() {
    let f = Folder::new("named");
    f.write("old.zip/in.txt", b"1");
    f.write("new.zip", &zip(&[file("in.zip", "2")]));
    let (folder, archive) = (f.0.join("old.zip"), f.0.join("new.zip"));
    // Until someone looked, nothing may be written there.
    assert!(covers(&folder.join("in.txt")));
    assert_eq!(names(&folder), ["in.txt"]);
    assert!(!covers(&folder.join("in.txt")));
    assert_eq!(names(&archive), ["in.zip"]);
    assert!(covers(&archive) && !is_inside(&archive));
    assert!(is_inside(&archive.join("in.zip")));
    assert!(!covers(&f.0));
}
#[::core::prelude::v1::test]
fn what_macos_packs_is_the_same_inside() {
    let f = Folder::new("real");
    f.write("site/src/main.rs", b"fn main() {}\n");
    f.write("site/readme.md", "año\n".repeat(9000).as_bytes());
    fs::create_dir(f.0.join("site/empty")).unwrap();
    std::os::unix::fs::symlink("src/main.rs", f.0.join("site/link")).unwrap();
    fs::hard_link(f.0.join("site/readme.md"), f.0.join("site/same.md")).unwrap();
    let pack = |app: &str, args: &[&str]| {
        let done = std::process::Command::new(app)
            .args(args)
            .current_dir(&f.0)
            .status();
        assert!(done.unwrap().success(), "{args:?}")
    };
    pack("/usr/bin/zip", &["-qry", "a.zip", "site"]);
    pack("/usr/bin/tar", &["-cf", "a.tar", "site"]);
    pack("/usr/bin/tar", &["-czf", "a.tar.gz", "site"]);
    pack("/usr/bin/tar", &["-cjf", "a.tar.bz2", "site"]);
    pack("/usr/bin/tar", &["-cJf", "a.tar.xz", "site"]);
    pack("/usr/bin/tar", &["--format", "zip", "-cf", "b.zip", "site"]);
    pack(
        "/usr/bin/ditto",
        &["-ck", "--sequesterRsrc", "--keepParent", "site", "c.zip"],
    );
    for name in [
        "a.zip",
        "a.tar",
        "a.tar.gz",
        "a.tar.bz2",
        "a.tar.xz",
        "b.zip",
        "c.zip",
    ] {
        let file = f.0.join(name);
        let site = file.join("site");
        let mut inside = names(&site);
        inside.sort();
        assert_eq!(
            inside,
            ["empty", "link", "readme.md", "same.md", "src"],
            "{name}"
        );
        assert_eq!(names(&site.join("src")), ["main.rs"], "{name}");
        let e = entry(&site.join("readme.md")).unwrap();
        assert_eq!((e.size, e.is_dir), (Some(9000 * 5), false), "{name}");
        let real = Entry::read(f.0.join("site/readme.md")).unwrap();
        assert!((e.modified - real.modified).abs() <= 2000, "{name}");
        assert!(entry(&site.join("link")).unwrap().is_symlink, "{name}");
        assert_eq!(original(&site.join("link")), Some(site.join("src/main.rs")));
        let (text, cut) = head(&site.join("link"), 5, &Stop::default()).unwrap();
        assert_eq!((&*text, cut), (&b"fn ma"[..], true), "{name}");
        // And all of it comes out again.
        let to = f.out().join(name);
        fs::create_dir(&to).unwrap();
        let out = unpack(&file, &to);
        assert!(out.errors.is_empty(), "{name}: {:?}", out.errors);
        assert_eq!(out.made, [to.join("site")], "{name}");
        let same = std::process::Command::new("/usr/bin/diff")
            .arg("-r")
            .args([f.0.join("site"), to.join("site")])
            .output();
        let same = same.unwrap();
        assert!(
            same.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&same.stdout)
        );
        let link = fs::read_link(to.join("site/link")).unwrap();
        assert_eq!(link, Path::new("src/main.rs"));
        assert_eq!(
            fs::read_dir(&to).unwrap().count(),
            1,
            "nothing is left behind"
        );
    }
}
#[::core::prelude::v1::test]
fn names_that_lead_out_stay_out() {
    let f = Folder::new("dots");
    let bad = [
        file("../up.txt", "x"),
        file("in/../../up.txt", "x"),
        file("/top.txt", "x"),
        file("in/ok.txt", "x"),
        file("..", "x"),
        file("a\\..\\..\\up.txt", "x"),
        file("nul\0.txt", "x"),
    ];
    let archive = f.write("a.zip", &zip(&bad));
    // A slash in front is just the top; the backslashes are part of a name.
    let mut inside = names(&archive);
    inside.sort();
    assert_eq!(inside, ["a\\..\\..\\up.txt", "in", "top.txt"]);
    let out = unpack(&archive, &f.out());
    assert_eq!(out.errors.len(), 4);
    assert!(
        out.errors
            .iter()
            .all(|(_, why)| *why == Trouble::Outside.words())
    );
    let all = f.all();
    assert_eq!(
        all,
        [
            "a.zip",
            "out",
            "out/a",
            "out/a/a\\..\\..\\up.txt",
            "out/a/in",
            "out/a/in/ok.txt",
            "out/a/top.txt"
        ]
    );
    // The same from a tar, and with names as Windows writes them.
    let pages = [b"../up.txt", b"/top1.txt"].map(|n| page(n, b'0', "", b"x"));
    let archive = f.write("b.tar", &tar(&pages));
    assert_eq!(names(&archive), ["top1.txt"]);
    let mut windows = zip(&[file("a\\..\\..\\up.txt", "x"), file("b\\c.txt", "x")]);
    for at in 0..windows.len() - 6 {
        if windows[at..].starts_with(b"PK\x01\x02") {
            windows[at + 5] = 0
        }
    }
    let archive = f.write("c.zip", &windows);
    assert_eq!(names(&archive), ["b"]);
}
#[::core::prelude::v1::test]
fn links_never_lead_out_or_are_written_through() {
    let f = Folder::new("links");
    let secret = f.write("secret", b"mine");
    let link = |name: &str, to: &str| Zipped {
        mode: 0o120777,
        ..file(name, to)
    };
    let all = [
        link("all/etc", "/etc"),
        link("all/up", "../../secret"),
        // Next to the folder it is in, which is where yours are.
        link("all/beside", "../secret"),
        link("all/deep/ok", "../fine.txt"),
        link("all/round", "deep/../../../secret"),
        // A link, and then a file that would go through it.
        link("all/dir", "../.."),
        file("all/dir/secret", "changed"),
        file("all/fine.txt", "fine"),
    ];
    let archive = f.write("a.zip", &zip(&all));
    let out = unpack(&archive, &f.out());
    let mut failed = whys(&out);
    failed.sort();
    let outside = Trouble::Outside.words();
    assert_eq!(
        failed,
        [
            ("beside".into(), &*outside),
            ("etc".into(), &outside),
            ("round".into(), &outside),
            ("up".into(), &outside)
        ]
    );
    assert_eq!(f.read("out/all/deep/ok"), "fine");
    assert_eq!(f.read("out/all/dir/secret"), "changed");
    assert_eq!(fs::read_to_string(&secret).unwrap(), "mine");
    assert!(!f.out().join("all/etc").is_symlink());
    // They can't be read through either.
    assert!(head(&archive.join("all/up"), 9, &Stop::default()).is_err());
    assert_eq!(original(&archive.join("all/etc")), None);

    let pages = [
        page(b"d/real", b'0', "", b"real"),
        page(b"d/hard", b'1', "d/real", b""),
        page(b"d/bad", b'1', "/etc/passwd", b""),
        page(b"d/worse", b'1', "../secret", b""),
        page(b"d/later", b'1', "d/after", b""),
        page(b"d/after", b'0', "", b"after"),
    ];
    let archive = f.write("b.tar", &tar(&pages));
    let out = unpack(&archive, &f.out());
    let mut failed: Vec<_> = whys(&out).into_iter().map(|(name, _)| name).collect();
    failed.sort();
    assert_eq!(failed, ["bad", "later", "worse"]);
    assert_eq!(f.read("out/d/hard"), "real");
    // The hard link on its own still has its bytes.
    let to = f.out().join("hard");
    assert!(
        copy(vec![(archive.join("d/hard"), to.clone())], None)
            .errors
            .is_empty()
    );
    assert_eq!(f.read("out/hard"), "real");

    assert!(inner::stays("a/b", 1) && inner::stays("../a", 2) && inner::stays("./a", 1));
    assert!(!inner::stays("../a", 1) && !inner::stays("a", 0));
    assert!(!inner::stays("..", 0) && !inner::stays("a/..", 5) && !inner::stays("/a", 5));
    assert!(!inner::stays("", 1));
}
#[::core::prelude::v1::test]
fn a_link_alone_gives_what_it_stands_for() {
    let f = Folder::new("alone");
    let link = Zipped {
        mode: 0o120777,
        ..file("bin/tool", "../lib/tool-2")
    };
    let archive = f.write("a.zip", &zip(&[link, file("lib/tool-2", "tool")]));
    let out = copy(vec![(archive.join("bin/tool"), f.out().join("tool"))], None);
    assert!(out.errors.is_empty());
    assert_eq!(f.read("out/tool"), "tool");
    assert!(!f.out().join("tool").is_symlink());
    // Also when it would lead to something next to it, which may be yours.
    let link = Zipped {
        mode: 0o120777,
        ..file("latest", "secret")
    };
    fs::write(f.out().join("secret"), "mine").unwrap();
    let archive = f.write("b.zip", &zip(&[link.clone(), file("secret", "theirs")]));
    let out = copy(vec![(archive.join("latest"), f.out().join("latest"))], None);
    assert!(out.errors.is_empty());
    assert_eq!(f.read("out/latest"), "theirs");
    // With nothing in the archive to stand for, there is nothing to take out.
    let archive = f.write("c.zip", &zip(&[link]));
    let out = unpack(&archive, &f.out());
    assert_eq!((out.errors.len(), out.made.len()), (1, 0));
}
#[::core::prelude::v1::test]
fn of_two_with_one_name_the_later_counts() {
    let f = Folder::new("twice");
    let all = [
        file("a.txt", "old"),
        file("a.txt", "new"),
        file("b", "a file"),
        file("b/in", "in a folder"),
        file("Case.txt", "upper"),
        file("case.txt", "lower"),
    ];
    let archive = f.write("a.zip", &zip(&all));
    assert_eq!(names(&archive).len(), 4);
    assert_eq!(names(&archive.join("b")), ["in"]);
    let text = head(&archive.join("a.txt"), 9, &Stop::default()).unwrap().0;
    assert_eq!(text, b"new");
    let out = unpack(&archive, &f.out());
    assert!(out.errors.is_empty());
    assert_eq!(f.read("out/a/a.txt"), "new");
    // A disk without case has room for both, and neither is written over.
    let mut cases: Vec<_> = f
        .all()
        .into_iter()
        .filter(|p| p.to_lowercase().contains("case"))
        .collect();
    cases.sort();
    assert_eq!(cases.len(), 2);
    let mut texts: Vec<_> = cases.iter().map(|p| f.read(p)).collect();
    texts.sort();
    assert_eq!(texts, ["lower", "upper"]);
}
#[::core::prelude::v1::test]
fn names_without_unicode_can_be_read_and_taken_out() {
    let f = Folder::new("latin");
    let archive = f.write("a.zip", &zip(&[file(b"A\xA4o.txt", "zip")]));
    assert_eq!(names(&archive), ["Año.txt"]);
    let tarred = f.write("b.tar", &tar(&[page(b"A\xF1o 2.txt", b'0', "", b"tar")]));
    assert_eq!(names(&tarred), ["Año 2.txt"]);
    for file in [&archive, &tarred] {
        assert!(unpack(file, &f.out()).errors.is_empty())
    }
    assert_eq!(
        (f.read("out/Año.txt"), f.read("out/Año 2.txt")),
        ("zip".into(), "tar".into())
    );
    // Finder hands a path over with its accents apart.
    let apart = archive.join("An\u{303}o.txt");
    assert_eq!(head(&apart, 9, &Stop::default()).unwrap().0, b"zip");
}
#[::core::prelude::v1::test]
fn a_locked_file_says_so_and_the_rest_comes_out() {
    let f = Folder::new("locked");
    let locked = Zipped {
        flags: 1,
        ..file("in/secret.txt", "?????")
    };
    let archive = f.write("a.zip", &zip(&[locked, file("in/open.txt", "open")]));
    assert_eq!(names(&archive.join("in")).len(), 2);
    let secret = archive.join("in/secret.txt");
    let e = head(&secret, 9, &Stop::default()).unwrap_err();
    assert_eq!(trouble(&e), Some(Trouble::Encrypted));
    let out = unpack(&archive, &f.out());
    assert_eq!(
        whys(&out),
        [("secret.txt".into(), &*Trouble::Encrypted.words())]
    );
    assert_eq!(f.read("out/in/open.txt"), "open");
    assert!(!f.out().join("in/secret.txt").exists());
    // As the real thing makes them.
    f.write("note.txt", b"hello");
    let done = std::process::Command::new("/usr/bin/zip")
        .args(["-qP", "pass", "b.zip", "note.txt"])
        .current_dir(&f.0)
        .status();
    assert!(done.unwrap().success());
    let e = head(&f.0.join("b.zip/note.txt"), 9, &Stop::default()).unwrap_err();
    assert_eq!(trouble(&e), Some(Trouble::Encrypted));
}
#[::core::prelude::v1::test]
fn damage_is_told_and_what_came_before_it_is_kept() {
    let f = Folder::new("cut");
    let good = zip(&[file("a.txt", "some text"), file("b.txt", "more text")]);
    for cut in [0, 1, 21, 40, good.len() / 2, good.len() - 1] {
        let archive = f.write("a.zip", &good[..cut]);
        assert_eq!(fails(&archive), Some(Trouble::Broken), "{cut}");
        let _ = fs::remove_file(archive);
    }
    // The list is fine, but not what it is about.
    let mut spoiled = good.clone();
    let at = good.windows(4).position(|w| w == b"some").unwrap();
    spoiled[at] = b'S';
    let archive = f.write("b.zip", &spoiled);
    let out = unpack(&archive, &f.out());
    assert_eq!(whys(&out), [("a.txt".into(), &*Trouble::Broken.words())]);
    assert_eq!(f.read("out/b/b.txt"), "more text");
    assert!(!f.out().join("b/a.txt").exists());

    let text = "0123456789".repeat(300);
    let pages = [
        page(b"one.txt", b'0', "", text.as_bytes()),
        page(b"two.txt", b'0', "", text.as_bytes()),
    ];
    let whole = tar(&pages);
    let half = &whole[..pages[0].len() + 512 + 700];
    for (name, bytes) in [
        ("c.tar", half.to_vec()),
        ("d.tar.gz", gz(&whole)[..gz(half).len()].to_vec()),
    ] {
        let archive = f.write(name, &bytes);
        assert_eq!(names(&archive), ["one.txt", "two.txt"], "{name}");
        assert!(is_cut(&archive), "{name}");
        let to = f.out().join(name);
        fs::create_dir(&to).unwrap();
        let out = unpack(&archive, &to);
        assert_eq!(out.errors.len(), 2, "{name}: {:?}", out.errors);
        let folder = to.join(stem(name));
        assert_eq!(fs::read_to_string(folder.join("one.txt")).unwrap(), text);
        assert!(!folder.join("two.txt").exists(), "half a file is none");
    }
    let archive = f.write(
        "e.tar",
        b"this is no archive at all, only words"
            .repeat(40)
            .as_slice(),
    );
    assert_eq!(fails(&archive), Some(Trouble::Broken));
    // Nothing that is random makes it fall over.
    let mut seed = 7u32;
    for n in 0..400 {
        let mut bytes = if n % 2 == 0 {
            good.clone()
        } else {
            whole.clone()
        };
        for _ in 0..4 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = (seed >> 8) as usize % bytes.len();
            bytes[at] = seed as u8
        }
        let archive = f.write(if n % 2 == 0 { "r.zip" } else { "r.tar" }, &bytes);
        let mut tree = Tree::new();
        let mut file = File::open(&archive).unwrap();
        let _ = if n % 2 == 0 {
            super::zip::read(&mut file, bytes.len() as u64, &mut tree, &Stop::default())
        } else {
            super::tar::read(file, &mut tree, &Stop::default())
        };
        tree.finish()
    }
}
#[::core::prelude::v1::test]
fn an_archive_that_changes_is_read_again_and_never_mixed_up() {
    let f = Folder::new("changed");
    let archive = f.write("a.zip", &zip(&[file("old.txt", "old"), file("in/x", "1")]));
    let place = archive.join("in");
    assert_eq!(names(&archive).len(), 2);
    let spot = find(&archive.join("old.txt"), &Stop::default())
        .unwrap()
        .unwrap();
    f.write("a.zip", &zip(&[file("new.txt", "new and longer")]));
    // Whoever still has the old list gets nothing by it.
    let node = spot.archive.node(spot.node);
    let e = spot
        .archive
        .with(node, &Stop::default(), |_| Ok(()))
        .unwrap_err();
    assert_eq!(trouble(&e), Some(Trouble::Changed));
    let e = extract::one(&spot, &Stop::default()).unwrap_err();
    assert_eq!(trouble(&e), Some(Trouble::Changed));
    assert_eq!(names(&archive), ["new.txt"]);
    // The folder it was in is gone from it, so what is left is the top.
    assert_eq!(nearest(&place), Some(archive.clone()));
    let out = copy(
        vec![(archive.join("old.txt"), f.out().join("old.txt"))],
        None,
    );
    assert_eq!(out.errors.len(), 1);
    // Half written there is no list, which may come yet.
    f.write("a.zip", b"PK");
    assert_eq!(nearest(&place), Some(place.clone()));
    fs::remove_file(&archive).unwrap();
    assert_eq!(nearest(&place), None);
}
#[::core::prelude::v1::test]
fn small_archives_that_become_huge_are_stopped() {
    let f = Folder::new("bomb");
    // It says it has 10 bytes and has a megabyte.
    let bomb = Zipped {
        size: Some(10),
        packed: true,
        ..file("a.txt", &"0".repeat(1 << 20))
    };
    let archive = f.write("a.zip", &zip(&[bomb, file("b.txt", "b")]));
    let e = head(&archive.join("a.txt"), 1 << 21, &Stop::default()).unwrap_err();
    assert_eq!(trouble(&e), Some(Trouble::Broken));
    let out = unpack(&archive, &f.out());
    assert_eq!(whys(&out), [("a.txt".into(), &*Trouble::Broken.words())]);
    assert!(!f.out().join("a/a.txt").exists());
    // One that is honest about it has no room.
    let huge = |n: usize| Zipped {
        size: Some(0xFFFF_FFF0),
        packed: true,
        ..file(format!("{n}.bin"), "0")
    };
    let all: Vec<_> = (0..60_000).map(huge).collect();
    let archive = f.write("b.zip", &zip(&all));
    let out = unpack(&archive, &f.out());
    assert_eq!((out.errors.len(), out.made.len()), (1, 0));
    assert!(!f.out().join("b").exists());
    assert!(inner::fits(1 << 20, None) && !inner::fits(1 << 20, Some(1 << 20)));
    assert!(!inner::fits(u64::MAX, Some(u64::MAX - 1)));

    // Neither the number of items nor their names can fill the memory.
    let mut tree = Tree::new();
    let item = || tree::Item {
        kind: Kind::File,
        size: 1,
        modified: NO_DATE,
        mode: 0,
        data: Data::None,
    };
    let full = (0..).find_map(|n| tree.add(&format!("{n}"), item()).err());
    assert_eq!(full, Some(Trouble::TooMany));
    assert!(tree.nodes.len() <= tree::MOST + 1);
    let mut tree = Tree::new();
    let long = "x".repeat(60_000);
    let full = (0..).find_map(|n| tree.add(&format!("{long}{n}"), item()).err());
    assert_eq!(full, Some(Trouble::TooMany));
    assert!(tree.nodes.len() < 3000);
    // Nor where links lead, even if each is only the same as another.
    let mut tree = Tree::new();
    let link = |len: usize| tree::Item {
        kind: Kind::Link("x".repeat(len).into()),
        ..item()
    };
    assert_eq!(tree.add("long", link(tree::PATH + 1)), Ok(None));
    assert_eq!((tree.nodes.len(), tree.left), (1, 1));
    // Once more under the same name takes the place of the first, but counts.
    let same = (0..200_000).find_map(|_| tree.add("a", link(tree::PATH)).err());
    assert_eq!(same, Some(Trouble::TooMany));
    let mut tree = Tree::new();
    let full = (0..).find_map(|n| tree.add(&format!("{n}"), link(tree::PATH)).err());
    assert_eq!(full, Some(Trouble::TooMany));
    assert!(tree.nodes.len() < 100_000);
    let full = tree.link(1, "x".into());
    assert_eq!(full, Err(Trouble::TooMany));
    // Nor can folders in folders.
    let mut tree = Tree::new();
    assert_eq!(tree.add(&"a/".repeat(5000), item()), Ok(None));
    assert_eq!((tree.nodes.len(), tree.left), (1, 1));
}
#[::core::prelude::v1::test]
fn a_packed_tar_is_not_read_for_ever() {
    let f = Folder::new("endless");
    // Five gigabytes of zeros in five megabytes, behind a page that says so.
    let mut head = page(b"zeros", b'0', "", b"");
    head[124..136].copy_from_slice(b"77777777777\0");
    seal(&mut head);
    let path = f.0.join("a.tgz");
    {
        let mut out = fs::File::create(&path).unwrap();
        out.write_all(&gz(&head)).unwrap();
        // One packed gigabyte is as good as five different ones.
        let one = gz(&vec![0; 64 << 20]);
        for _ in 0..90 {
            out.write_all(&one).unwrap()
        }
    }
    let started = Instant::now();
    let leash = Leash::default();
    let stop = leash.stop();
    let reading = std::thread::spawn(move || {
        let order = settings::Options::default().order();
        list(&path, listing::Hidden::All, order, &stop).map(drop)
    });
    std::thread::sleep(std::time::Duration::from_millis(60));
    drop(leash);
    let e = reading.join().unwrap().unwrap_err();
    assert_eq!(trouble(&e), Some(Trouble::Stopped));
    assert!(started.elapsed().as_secs() < 5);
    // The limit itself, without waiting for that many bytes.
    let mut from =
        super::tar::Source::new(File::open(f.0.join("a.tgz")).unwrap(), &Stop::default());
    let from = from.as_mut().unwrap();
    from.limit(1 << 20);
    assert_eq!(
        trouble(&from.go(1 << 30).unwrap_err()),
        Some(Trouble::TooLarge)
    );
}
#[::core::prelude::v1::test]
fn conflicts_are_asked_about_and_undo_takes_the_copies_back() {
    let f = Folder::new("ask");
    let archive = f.write(
        "a.zip",
        &zip(&[file("d/a.txt", "new"), file("d/b.txt", "b")]),
    );
    f.write("out/a.txt", b"mine");
    let item = vec![(archive.join("d/a.txt"), f.out().join("a.txt"))];
    let out = copy(item.clone(), None);
    let ask = out.ask.expect("something is there already");
    assert!(out.made.is_empty() && f.read("out/a.txt") == "mine");
    assert_eq!(ask.sides.len(), 2);
    assert!(!ask.sides[1].facts.is_empty(), "what arrives is known too");

    let out = copy(item.clone(), Some(Conflict::KeepBoth));
    assert_eq!(out.made, [f.out().join("a 2.txt")]);
    assert_eq!(
        (f.read("out/a.txt"), f.read("out/a 2.txt")),
        ("mine".into(), "new".into())
    );
    match out.inverse.as_ref().map(Work::operation) {
        Some(Work::Trash(paths)) => assert_eq!(*paths, out.made),
        _ => panic!("undo puts the copy in the Trash"),
    }
    let out = copy(item.clone(), Some(Conflict::Skip));
    assert!(out.made.is_empty() && out.errors.is_empty());
    // Someone else put another file there while the question was open.
    fs::remove_file(f.out().join("a.txt")).unwrap();
    f.write("out/a.txt", b"another one");
    let out = run(ask.work);
    assert_eq!(
        (out.errors.len(), f.read("out/a.txt")),
        (1, "another one".into())
    );
    let ask = copy(item, None).ask.unwrap();
    let out = run(ask.work);
    assert!(out.errors.is_empty() && out.inverse.is_none());
    assert_eq!(f.read("out/a.txt"), "new");

    // Folders can be joined.
    f.write("out/d/c.txt", b"c");
    let item = vec![(archive.join("d"), f.out().join("d"))];
    assert!(copy(item.clone(), None).ask.unwrap().merge);
    let out = copy(item, Some(Conflict::Merge));
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(names(&f.out().join("d")), ["a.txt", "b.txt", "c.txt"]);
    let left: Vec<_> = f
        .all()
        .into_iter()
        .filter(|p| p.contains(".found"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}
#[::core::prelude::v1::test]
fn unpacking_twice_keeps_both() {
    let f = Folder::new("both");
    let archive = f.write("a.zip", &zip(&[file("one/x", "1")]));
    let several = f.write(
        "b.tgz",
        &gz(&tar(&[
            page(b"x", b'0', "", b"1"),
            page(b"y", b'0', "", b"2"),
        ])),
    );
    for _ in 0..2 {
        assert!(unpack(&archive, &f.out()).errors.is_empty());
        assert!(unpack(&several, &f.out()).errors.is_empty())
    }
    assert_eq!(names(&f.out()), ["b", "b 2", "one", "one 2"]);
    let empty = f.write("c.zip", &zip(&[]));
    assert!(names(&empty).is_empty());
    assert!(unpack(&empty, &f.out()).errors.is_empty());
    assert!(f.out().join("c").is_dir());
}
#[::core::prelude::v1::test]
fn what_a_download_is_marked_with_goes_along() {
    let f = Folder::new("mark");
    let run_me = Zipped {
        mode: 0o106777,
        ..file("tool", "#!/bin/sh\n")
    };
    let archive = f.write("a.zip", &zip(&[run_me]));
    let mark = "0083;65920000;Safari;";
    let xattr = |args: &[&str], path: &Path| {
        let mut command = std::process::Command::new("/usr/bin/xattr");
        let out = command.args(args).arg(path).output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    xattr(&["-w", "com.apple.quarantine", mark], &archive);
    assert!(unpack(&archive, &f.out()).errors.is_empty());
    let tool = f.out().join("tool");
    assert_eq!(xattr(&["-p", "com.apple.quarantine"], &tool).trim(), mark);
    use std::os::unix::fs::PermissionsExt;
    // It runs, but not as someone else, and not everyone can change it.
    let mode = tool.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o755);
    // A folder made for loose files can pass for an app, so it has the mark too.
    let archive = f.write(
        "Foo.app.zip",
        &zip(&[file("Contents/a", "a"), file("b", "b")]),
    );
    xattr(&["-w", "com.apple.quarantine", mark], &archive);
    assert!(unpack(&archive, &f.out()).errors.is_empty());
    for path in ["Foo.app", "Foo.app/Contents", "Foo.app/Contents/a"] {
        let path = f.out().join(path);
        assert_eq!(xattr(&["-p", "com.apple.quarantine"], &path).trim(), mark);
    }
}
#[::core::prelude::v1::test]
fn archives_in_archives_open_too_and_files_for_others_are_private() {
    let f = Folder::new("nested");
    let inner_zip = zip(&[file("deep/x.txt", "deep")]);
    let mut pages = page(b"in/lib.jar", b'0', "", &inner_zip);
    pages.extend(page(b"in/a.txt", b'0', "", b"a"));
    let archive = f.write("a.tgz", &gz(&tar(&[pages])));
    let lib = archive.join("in/lib.jar");
    assert_eq!(names(&lib), ["deep"]);
    assert_eq!(names(&lib.join("deep")), ["x.txt"]);
    let out = copy(vec![(lib.join("deep/x.txt"), f.out().join("x.txt"))], None);
    assert!(out.errors.is_empty());
    assert_eq!(f.read("out/x.txt"), "deep");
    // Copied as a file it is still one.
    assert!(
        copy(vec![(lib.clone(), f.out().join("lib.jar"))], None)
            .errors
            .is_empty()
    );
    assert_eq!(fs::read(f.out().join("lib.jar")).unwrap(), inner_zip);

    let there = f.out().join("x.txt");
    let wanted = vec![
        archive.join("in/a.txt"),
        there.clone(),
        archive.join("in/none"),
    ];
    let (files, failed) = bring_out(wanted, u64::MAX, &Stop::default());
    assert_eq!((files.len(), failed.len(), &files[1]), (2, 1, &there));
    assert_eq!(fs::read(&files[0]).unwrap(), b"a");
    let again = bring_out(vec![archive.join("in/a.txt")], u64::MAX, &Stop::default());
    assert_eq!(again.0[0], files[0], "once is enough");
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
    let root = inner::root().unwrap();
    assert_eq!((mode(&root), mode(&files[0])), (0o700, 0o444));
}
#[::core::prelude::v1::test]
fn a_long_name_and_a_large_size_are_understood() {
    let f = Folder::new("long");
    let long = format!("{}/file.txt", "folder-".repeat(30));
    let gnu = [
        page(b"././@LongLink", b'L', "", format!("{long}\0").as_bytes()),
        page(b"cut", b'0', "", b"gnu"),
    ];
    let archive = f.write("a.tar", &tar(&gnu));
    assert!(entry(&archive.join(&long)).is_some());
    let line = |text: &str| {
        let mut len = text.len() + 3;
        while format!("{len} {text}\n").len() != len {
            len += 1
        }
        format!("{len} {text}\n")
    };
    let facts = line(&format!("path={long}")) + &line("mtime=1700000000.5") + "99999 path=bad\n";
    let pax = [
        page(b"PaxHeader", b'x', "", facts.as_bytes()),
        page(b"cut", b'0', "", b"pax"),
    ];
    let archive = f.write("b.tar", &tar(&pax));
    let e = entry(&archive.join(&long)).unwrap();
    assert_eq!(e.modified, 1_700_000_000_500);
    // What macOS notes about a file is not one, but its name alone says nothing.
    let note = [&[0, 5, 0x16, 7][..], &[0; 40]].concat();
    let notes = [
        page(b"._a", b'0', "", &note),
        page(b"a", b'0', "", b"a"),
        page(
            b"._b",
            b'0',
            "",
            "someone called it so, and it is text".as_bytes(),
        ),
    ];
    let archive = f.write("c.tar", &tar(&notes));
    assert_eq!(names(&archive), ["._b", "a"]);
}
#[::core::prelude::v1::test]
fn files_with_holes_have_them_again() {
    let f = Folder::new("holes");
    f.write("disk/plain", b"plain");
    let image = f.0.join("disk/image");
    let mut file = fs::File::create(&image).unwrap();
    file.set_len(64 << 20).unwrap();
    std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(32 << 20)).unwrap();
    file.write_all(&b"here".repeat(4096)).unwrap();
    drop(file);
    let empty = fs::File::create(f.0.join("disk/only a hole")).unwrap();
    empty.set_len(1 << 20).unwrap();
    let done = std::process::Command::new("/usr/bin/tar")
        .args(["-czf", "a.tgz", "disk"])
        .current_dir(&f.0)
        .status();
    assert!(done.unwrap().success());
    let archive = f.0.join("a.tgz");
    // Without the folder that programs see that know nothing about holes.
    let mut inside = names(&archive.join("disk"));
    inside.sort();
    assert_eq!(inside, ["image", "only a hole", "plain"]);
    let size = |name: &str| entry(&archive.join(name)).unwrap().size;
    assert_eq!(size("disk/image"), Some(64 << 20));
    assert!(unpack(&archive, &f.out()).errors.is_empty());
    for name in ["image", "only a hole", "plain"] {
        let [was, is] = [&f.0, &f.out()].map(|at| fs::read(at.join("disk").join(name)).unwrap());
        assert!(was == is, "{name}")
    }
    // They take no more room than before. The disk of a Mac only does that for
    // files as large as this one.
    use std::os::unix::fs::MetadataExt;
    let taken = |name: &str| fs::metadata(f.out().join(name)).unwrap().blocks() * 512;
    assert!(taken("disk/image") < 1 << 20 && taken("disk/only a hole") < 1 << 18);

    // Lists of parts that make no sense, or more of them than there is.
    let sparse = |list: &str, size: &str, name: &str| {
        let line = |key: &str, value: &str| {
            let rest = key.len() + value.len() + 3;
            let len = (rest + 1..)
                .find(|n| n.to_string().len() + rest == *n)
                .unwrap();
            format!("{len} {key}={value}\n")
        };
        let facts = [
            line("GNU.sparse.major", "1"),
            line("GNU.sparse.minor", "0"),
            line("GNU.sparse.realsize", size),
            line("GNU.sparse.name", name),
        ];
        let mut bytes = list.as_bytes().to_vec();
        bytes.resize(512, 0);
        bytes.extend(b"12345");
        [
            page(b"facts", b'x', "", facts.concat().as_bytes()),
            page(b"GNUSparseFile.0/x", b'0', "", &bytes),
        ]
        .concat()
    };
    let bad = [
        ("1\n0\n6\n", "9"),
        ("1\n8\n5\n", "9"),
        ("2\n4\n1\n0\n4\n", "9"),
        ("1\n0\n", "9"),
        ("1\n0\n99999999999999999999999\n", "9"),
        ("9999999\n", "9"),
        ("-1\n", "9"),
        ("", "9"),
    ];
    let mut pages = vec![sparse("2\n1\n2\n6\n3\n", "10", "good")];
    for (n, (list, size)) in bad.iter().enumerate() {
        pages.push(sparse(list, size, &format!("bad{n}")))
    }
    pages.push(sparse("0\n", "4000000000000000000", "huge"));
    pages.push(page(b"last", b'0', "", b"last"));
    let archive = f.write("b.tar", &tar(&pages));
    let read = |name: &str| head(&archive.join(name), 99, &Stop::default());
    assert_eq!(read("good").unwrap().0, b"\x0012\0\0\x00345\0");
    for n in 0..bad.len() {
        assert!(read(&format!("bad{n}")).is_err(), "{n}")
    }
    assert_eq!(read("huge").unwrap().0, [0; 99]);
    // One that says it is larger than any disk ends before it begins.
    let out = unpack(&archive, &f.out());
    assert_eq!((out.errors.len(), out.made.len()), (1, 0));
    let to = f.out().join("b");
    let wants = ["good", "bad0", "bad3", "last"];
    let wants = wants.map(|name| (archive.join(name), to.join(name)));
    fs::create_dir(&to).unwrap();
    let out = copy(wants.into(), None);
    assert_eq!(out.errors.len(), 2);
    assert_eq!(f.read("out/b/last"), "last");
    assert_eq!(fs::read(to.join("good")).unwrap().len(), 10);
}
#[::core::prelude::v1::test]
fn streaming_search_count_and_batched_bring_out_work() {
    let f = Folder::new("opt");
    // Construct a file larger than 128 KiB with needles straddling the boundary.
    let mut big = "a".repeat((128 << 10) - 3);
    big.push_str("Alpha");
    big.push_str(&"b".repeat(1000));
    big.push_str("Omega");
    let z = f.write(
        "s.zip",
        &zip(&[
            Zipped {
                packed: true,
                ..file("big.txt", &big)
            },
            Zipped {
                packed: true,
                ..file("bin.dat", "\x00Alpha Omega")
            },
            Zipped {
                packed: true,
                ..file("only_one.txt", "Alpha only")
            },
            file(".dot.txt", "Alpha Omega"),
            file("__MACOSX/meta.txt", "Alpha Omega"),
        ]),
    );
    let find_hits = |root: &Path, query: &str, hidden: listing::Hidden| {
        let mut names = vec![];
        search(root, query, hidden, &Stop::default(), |batch| {
            names.extend(batch.into_iter().map(|e| e.name));
            true
        })
        .unwrap();
        names.sort();
        names
    };
    // Single needle & multi-needle across chunk boundary, rejecting NUL binary.
    assert_eq!(
        find_hits(&z, "text:alpha", listing::Hidden::None),
        ["big.txt", "only_one.txt"]
    );
    assert_eq!(
        find_hits(&z, "text:alpha text:omega", listing::Hidden::None),
        ["big.txt"]
    );
    assert_eq!(
        find_hits(&z, "text:alpha text:omega", listing::Hidden::Dotfiles),
        [".dot.txt", "big.txt"]
    );
    assert_eq!(
        find_hits(&z, "text:alpha text:omega", listing::Hidden::All),
        [".dot.txt", "big.txt", "meta.txt"]
    );
    // `count` matches `list` across every hidden mode.
    let order = settings::Options::default().order();
    for hidden in [
        listing::Hidden::None,
        listing::Hidden::Dotfiles,
        listing::Hidden::All,
    ] {
        let listed = list(&z, hidden, order, &Stop::default()).unwrap().len();
        assert_eq!(count(&z, hidden), Some(listed), "{hidden:?}");
    }
    // Batched bring_out on a .tar.gz extracts multiple files in one pass,
    // preserves order, deduplicates, caches in OUT, and sets 0o444.
    let pages = [
        page(b"one.txt", b'0', "", b"first"),
        page(b"two.txt", b'0', "", b"second"),
        page(b"big.txt", b'0', "", big.as_bytes()),
    ];
    let tgz = f.write("b.tar.gz", &gz(&tar(&pages)));
    assert_eq!(
        find_hits(&tgz, "text:alpha text:omega", listing::Hidden::None),
        ["big.txt"]
    );
    let disk = f.write("disk.txt", b"on disk");
    let wanted = vec![
        tgz.join("two.txt"),
        disk.clone(),
        tgz.join("one.txt"),
        tgz.join("missing.txt"),
        tgz.join("two.txt"),
    ];
    let (there, failed) = bring_out(wanted, u64::MAX, &Stop::default());
    assert_eq!(failed.len(), 1);
    assert_eq!(there.len(), 4);
    assert_eq!(fs::read(&there[0]).unwrap(), b"second");
    assert_eq!(there[1], disk);
    assert_eq!(fs::read(&there[2]).unwrap(), b"first");
    assert_eq!(there[3], there[0]);
    assert_eq!(brought_out(&tgz.join("one.txt"), &Stop::default()), Some(there[2].clone()));
    // unpack_some with case-insensitive collision copies both files cleanly.
    let coll = f.write(
        "coll.zip",
        &zip(&[
            file("Case.txt", "upper"),
            file("case.txt", "lower"),
            file("plain.txt", "plain"),
        ]),
    );
    let out = copy(
        vec![
            (coll.join("Case.txt"), f.out().join("Case.txt")),
            (coll.join("case.txt"), f.out().join("case.txt")),
            (coll.join("plain.txt"), f.out().join("plain.txt")),
        ],
        Some(Conflict::KeepBoth),
    );
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(out.made.len(), 3);
    assert_eq!(f.read("out/plain.txt"), "plain");
}
/// The samples of the app, which are too small to be anything of anyone.
fn sample(f: &Folder, name: &str) -> PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
    f.write(name, &fs::read(from.join(name)).unwrap())
}
#[::core::prelude::v1::test]
fn a_rar_opens_and_comes_out_like_the_others() {
    let f = Folder::new("rar");
    let old = sample(&f, "rar4.rar");
    assert_eq!(
        names(&old),
        ["testdir", "testemptydir", "test.txt", "testlink"]
    );
    let out = unpack(&old, &f.out());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(f.read("out/rar4/testdir/test.txt").len(), 20);
    let link = fs::read_link(f.0.join("out/rar4/testlink")).unwrap();
    assert_eq!(link, Path::new("test.txt"));
    assert_eq!(names(&sample(&f, "rar4-names.rar")).len(), 2);
    let new = sample(&f, "rar5-solid.rar");
    assert_eq!(names(&new).len(), 7);
    let one = vec![(new.join("test6.bin"), f.out().join("six"))];
    assert!(copy(one, None).errors.is_empty());
    assert_eq!(fs::read(f.0.join("out/six")).unwrap().len(), 4096);
}
#[::core::prelude::v1::test]
fn a_rar_that_cannot_be_read_right_is_not_read_at_all() {
    let f = Folder::new("rar-locked");
    for name in ["rar4-locked.rar", "rar5-locked.rar", "rar4-sealed.rar"] {
        assert_eq!(fails(&sample(&f, name)), Some(Trouble::Encrypted), "{name}")
    }
    let whole = fs::read(sample(&f, "rar5-solid.rar")).unwrap();
    for len in [900, whole.len() / 2, whole.len() - 8] {
        let cut = f.write(&format!("cut-{len}.rar"), &whole[..len]);
        assert_eq!(fails(&cut), Some(Trouble::Broken), "{len}");
    }
    let mut bad = whole.clone();
    bad[400] ^= 0x55;
    let bad = f.write("bad.rar", &bad);
    assert_eq!(fails(&bad), Some(Trouble::Broken));
    // The first of several parts.
    let mut part = whole;
    let at = part.iter().skip(13).position(|b| *b == 1).unwrap() + 13;
    let end = at + 1 + usize::from(part[at + 1] & 1 != 0);
    part[end + 1] |= 1;
    let part = f.write("a.part1.rar", &part);
    assert_eq!(fails(&part), Some(Trouble::Unsupported));
}
