//! What a release says about itself, and the way it takes from GitHub to the
//! place of the app that runs. All of this waits, so it runs on its own thread.
use super::*;
use serde::Deserialize;
use std::{
    os::unix::ffi::OsStrExt,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
};

pub const PAGE: &str = "https://github.com/ChescoFishy/found/releases/latest";
const FILES: &str = "https://github.com/ChescoFishy/found/releases/";
const APP: &str = "Found.app";
/// Who signs Found, by the fingerprint of the certificate. Whatever else a
/// download says, without this signature it never takes the place of the app.
const SIGNER: &str = "d84a0cd88ff4b1d7649ec65e4e6c64e10edc8495";

/// `update.json`, which is part of every release.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Release {
    pub version: String,
    /// The oldest macOS it runs on.
    pub macos: String,
    /// What is new, by language.
    pub notes: HashMap<String, String>,
    url: String,
    pub size: u64,
    sha256: String,
    /// Of the archive, by the key of Found, in hexadecimal.
    signature: String,
}
impl Release {
    pub fn news(&self) -> &str {
        let own = platform::language().starts_with("es").then_some("es");
        own.and_then(|l| self.notes.get(l))
            .or_else(|| self.notes.get("en"))
            .map_or("", String::as_str)
    }
}
#[cfg(feature = "snapshots")]
pub fn pretend() -> Release {
    let news = "- Twelve new themes\n- Undo is offered right after a file operation\n- The sidebar says how full a disk is";
    Release {
        version: "0.3.0".into(),
        macos: "14.0".into(),
        notes: HashMap::from([("en".into(), news.into())]),
        url: String::new(),
        size: 14_200_000,
        sha256: String::new(),
        signature: String::new(),
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// No answer, with what curl says about it.
    Silence(String),
    /// An answer that makes no sense.
    Nonsense,
    /// Not complete, or not signed by who signs Found.
    Fake,
    /// This copy is not where it could be replaced.
    Place,
    /// macOS did not let it be replaced.
    Refused(String),
    Stopped,
}
use Trouble::*;

/// "1.10.2" as numbers, so that it comes after "1.9".
pub fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut out = [0; 3];
    let mut parts = version.split('.');
    for (i, slot) in out.iter_mut().enumerate() {
        match parts.next() {
            Some(part) if part.bytes().all(|b| b.is_ascii_digit()) => *slot = part.parse().ok()?,
            None if i > 0 => {}
            _ => return None,
        }
    }
    parts.next().is_none().then_some(out)
}
pub fn is_newer(version: &str, than: &str) -> bool {
    match (numbers(version), numbers(than)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}
/// Another place to look, to try all of this without a release. Not in an app
/// that people get.
pub fn elsewhere() -> Option<String> {
    if cfg!(debug_assertions) && !cfg!(test) {
        std::env::var("FOUND_UPDATE_FEED").ok()
    } else {
        None
    }
}
fn curl() -> Command {
    let mut c = Command::new("/usr/bin/curl");
    // Without the settings someone keeps for their own use of it.
    c.args(["--disable", "--silent", "--show-error", "--fail"]);
    c.args(["--location", "--max-redirs", "5", "--connect-timeout", "20"]);
    let ways = if elsewhere().is_some() {
        "=https,file"
    } else {
        "=https"
    };
    c.args(["--proto", ways, "--proto-redir", "=https"]);
    c.stdin(Stdio::null());
    c
}
fn said(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.trim().trim_start_matches("curl: ").to_owned()
}
fn parse(bytes: &[u8]) -> Result<Release, Trouble> {
    let r: Release = serde_json::from_slice(bytes).map_err(|_| Nonsense)?;
    let sound = numbers(&r.version).is_some()
        && numbers(&r.macos).is_some()
        && (r.url.starts_with(&format!("{FILES}download/")) || elsewhere().is_some())
        && r.sha256.len() == 64
        && (1..1 << 30).contains(&r.size);
    if sound { Ok(r) } else { Err(Nonsense) }
}
/// The newest release, whether or not it is newer than this app.
pub fn latest() -> Result<Release, Trouble> {
    let url = elsewhere().unwrap_or_else(|| format!("{FILES}latest/download/update.json"));
    let out = curl()
        .args(["--max-time", "60", "--max-filesize", "1000000", "--"])
        .arg(url)
        .output()
        .map_err(|e| Silence(e.to_string()))?;
    if !out.status.success() {
        return Err(Silence(said(&out.stderr)));
    }
    parse(&out.stdout)
}
/// The app this runs from, if it can be replaced where it is.
pub fn bundle() -> Result<PathBuf, Trouble> {
    let program = std::env::current_exe().map_err(|_| Place)?;
    let app = program.ancestors().nth(3).ok_or(Place)?;
    // macOS runs an app that was not moved out of Downloads from a hidden copy.
    let hidden = app
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation");
    if hidden || app.extension().is_none_or(|e| e != "app") || !app.exists() || read_only(app) {
        return Err(Place);
    }
    Ok(app.to_owned())
}
/// Like the disk image Found comes in.
fn read_only(path: &Path) -> bool {
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return true;
    };
    let mut disk: libc::statfs = unsafe { std::mem::zeroed() };
    // The path ends in a zero, and `disk` is as large as macOS expects.
    let known = unsafe { libc::statfs(path.as_ptr(), &mut disk) } == 0;
    known && disk.f_flags & libc::MNT_RDONLY as u32 != 0
}
/// Fetch a release and check it. Gives back the new app, in a folder of its own
/// on the same disk as `app`.
pub fn fetch(
    release: &Release,
    app: &Path,
    stop: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<PathBuf, Trouble> {
    let folder = platform::folder_beside(app).map_err(Refused)?;
    let result = download(release, &folder, stop, progress)
        .and_then(|zip| {
            authenticate(&zip, &from_hex(&release.signature).ok_or(Fake)?)?;
            unpack(&zip, &folder)
        })
        .and_then(|new| verify(&new, release).map(|_| new));
    if stop.load(Relaxed) || result.is_err() {
        clear(&folder);
    }
    if stop.load(Relaxed) {
        return Err(Stopped);
    }
    result
}
/// Take away the folder `fetch` made, with what is in it.
pub fn clear(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder);
}
fn download(
    release: &Release,
    folder: &Path,
    stop: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<PathBuf, Trouble> {
    let zip = folder.join("Found.zip");
    let mut child = curl()
        // Too slow for a minute is not going to arrive.
        .args(["--speed-limit", "200", "--speed-time", "60"])
        .args(["--max-filesize", &release.size.to_string(), "--output"])
        .arg(&zip)
        .args(["--", &release.url])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Silence(e.to_string()))?;
    let status = loop {
        if stop.load(Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Stopped);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => return Err(Silence(e.to_string())),
        }
        progress(std::fs::metadata(&zip).map_or(0, |m| m.len()));
        std::thread::sleep(Duration::from_millis(100));
    };
    if !status.success() {
        let mut why = vec![];
        if let Some(mut pipe) = child.stderr.take() {
            let _ = std::io::Read::read_to_end(&mut pipe, &mut why);
        }
        return Err(Silence(said(&why)));
    }
    let bytes = std::fs::read(&zip).map_err(|e| Refused(e.to_string()))?;
    progress(bytes.len() as u64);
    if bytes.len() as u64 != release.size || platform::sha256(&bytes) != release.sha256 {
        return Err(Fake);
    }
    Ok(zip)
}
fn unpack(zip: &Path, folder: &Path) -> Result<PathBuf, Trouble> {
    let to = folder.join("new");
    let done = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .args([zip, &to])
        .output()
        .map_err(|e| Refused(e.to_string()))?;
    let _ = std::fs::remove_file(zip);
    if !done.status.success() {
        return Err(Refused(said(&done.stderr)));
    }
    Ok(to.join(APP))
}
/// Whether `file` is complete, called `name`, and signed by who signs Found.
fn is_signed(file: &Path, name: &str, how: &[&std::ffi::OsStr]) -> bool {
    let who = format!(r#"identifier "{name}" and certificate leaf = H"{SIGNER}""#);
    Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .args(how)
        .arg(format!("-R={who}"))
        .arg(file)
        .output()
        .is_ok_and(|o| o.status.success())
}
fn is_genuine(app: &Path) -> bool {
    is_signed(app, "app.found.Found.gpui", &["--deep".as_ref()])
}
/// The archive has a signature of its own, so that nothing opens one that
/// somebody else made.
fn authenticate(zip: &Path, signature: &[u8]) -> Result<(), Trouble> {
    let beside = zip.with_extension("signature");
    std::fs::write(&beside, signature).map_err(|e| Refused(e.to_string()))?;
    let how = ["--detached".as_ref(), beside.as_os_str()];
    if is_signed(zip, "app.found.Found.update", &how) {
        Ok(())
    } else {
        Err(Fake)
    }
}
fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text.chars().map(|c| Some(c.to_digit(16)? as u8)).collect();
    let digits = digits.filter(|d| !d.is_empty() && d.len() % 2 == 0)?;
    Some(digits.chunks(2).map(|d| d[0] << 4 | d[1]).collect())
}
fn version_of(app: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn verify(app: &Path, release: &Release) -> Result<(), Trouble> {
    // An old release is genuine too, and may have a hole that is closed by now.
    let right = is_genuine(app)
        && version_of(app).is_some_and(|v| v == release.version && is_newer(&v, VERSION));
    if right { Ok(()) } else { Err(Fake) }
}
/// Put `new` where `app` is, and `app` where `new` was. At no moment is there
/// no app, or half of one.
pub fn swap(new: &Path, app: &Path) -> Result<(), Trouble> {
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| Place);
    let (from, to) = (c(new)?, c(app)?);
    // Both paths end in a zero and live until this returns.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() != Some(libc::ENOTSUP) {
        return Err(Refused(error.to_string()));
    }
    // Disks that are not from Apple cannot do both at once.
    let old = new.with_extension("old");
    let refused = |e: std::io::Error| Refused(e.to_string());
    std::fs::rename(app, &old).map_err(refused)?;
    if let Err(e) = std::fs::rename(new, app) {
        let _ = std::fs::rename(&old, app);
        return Err(refused(e));
    }
    // Keep swap symmetric so a failed reopen can roll back via `swap(new, app)`.
    let _ = std::fs::rename(&old, new);
    Ok(())
}
/// Open `app` as soon as this one has quit, and take away `folder`.
pub fn reopen(app: &Path, folder: &Path) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    // A minute at most: with something still open Found may stay.
    const WAIT: &str = r#"
n=0
while kill -0 "$1" 2>/dev/null; do
    n=$((n + 1))
    [ $n -gt 600 ] && exit
    sleep 0.1
done
if [ -n "$FOUND_GPUI_DATA" ]; then
    /usr/bin/open --env FOUND_GPUI_DATA="$FOUND_GPUI_DATA" "$2"
else
    /usr/bin/open "$2"
fi
rm -rf "$3"
"#;
    Command::new("/bin/sh")
        .args(["-c", WAIT, "found-update"])
        .arg(std::process::id().to_string())
        .args([app, folder])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text(version: &str, url: &str, size: u64) -> String {
        serde_json::json!({
            "version": version, "macos": "14.0", "notes": {"en": "- One", "de": "- Eins"},
            "url": url, "size": size, "sha256": "0".repeat(64), "signature": "00", "later": true,
        })
        .to_string()
    }
    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("found-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
    fn app(at: &Path, version: &str) {
        std::fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", at.join("Contents/MacOS/FoundGpui")).unwrap();
        let plist = include_str!("../../resources/Info.plist").replace(VERSION, version);
        std::fs::write(at.join("Contents/Info.plist"), plist).unwrap();
    }
    #[::core::prelude::v1::test]
    fn versions_are_compared_as_numbers() {
        assert!(is_newer("0.10.0", "0.9.9") && is_newer("1", "0.99") && is_newer("0.2.1", "0.2"));
        assert!(!is_newer("0.2", "0.2.0") && !is_newer("0.1.9", "0.2.0"));
        for odd in [
            "",
            "1.",
            "1.2.3.4",
            "v1",
            "1.-2",
            "1.2b",
            "+1",
            "9999999999",
        ] {
            assert_eq!(numbers(odd), None, "{odd}");
            assert!(!is_newer(odd, "0.0.1"), "{odd}");
        }
    }
    #[::core::prelude::v1::test]
    fn the_version_is_the_same_everywhere() {
        let plist = include_str!("../../resources/Info.plist");
        let said = plist.split("CFBundleShortVersionString</key>").nth(1);
        let said = said.and_then(|s| s.split("<string>").nth(1)?.split('<').next());
        assert_eq!(said, Some(VERSION));
        assert!(numbers(VERSION).is_some());
    }
    #[::core::prelude::v1::test]
    fn only_a_sound_release_is_believed() {
        let good = format!("{FILES}download/v9.0.0/Found-9.0.0.zip");
        let r = parse(text("9.0.0", &good, 5).as_bytes()).unwrap();
        assert_eq!((r.version.as_str(), r.news()), ("9.0.0", "- One"));
        for bad in [
            text("nine", &good, 5),
            text("9.0.0", &good, 0),
            text("9.0.0", &good, u64::MAX),
            text("9.0.0", "https://example.com/Found.zip", 5),
            text("9.0.0", "file:///tmp/Found.zip", 5),
            "<html>".into(),
        ] {
            assert_eq!(parse(bad.as_bytes()), Err(Nonsense), "{bad}");
        }
    }
    #[::core::prelude::v1::test]
    fn only_what_found_signed_is_genuine() {
        let dir = folder("genuine");
        let new = dir.join(APP);
        app(&new, "9.0.0");
        assert_eq!(version_of(&new).as_deref(), Some("9.0.0"));
        assert!(!is_genuine(&new), "nobody signed it");
        let signed = Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(&new)
            .output()
            .unwrap();
        assert!(signed.status.success());
        assert!(!is_genuine(&new), "somebody signed it");
        assert!(!is_genuine(Path::new(
            "/System/Applications/Calculator.app"
        )));
        clear(&dir);
    }
    #[::core::prelude::v1::test]
    fn an_archive_of_somebody_else_is_never_opened() {
        let dir = folder("archive");
        let (zip, signature) = (dir.join("Found.zip"), dir.join("other"));
        std::fs::write(&zip, b"not really an archive").unwrap();
        let signed = Command::new("/usr/bin/codesign")
            .args(["--sign", "-", "-i", "app.found.Found.update", "--detached"])
            .args([&signature, &zip])
            .output()
            .unwrap();
        assert!(signed.status.success());
        let other = std::fs::read(&signature).unwrap();
        for bad in [other.as_slice(), b"", b"junk"] {
            assert_eq!(authenticate(&zip, bad), Err(Fake));
        }
        // What the real key signed goes through, and only as it was.
        let (note, own) = (
            include_bytes!("../../resources/signed/note.txt"),
            include_bytes!("../../resources/signed/note.signature"),
        );
        assert_eq!(authenticate(&zip, own), Err(Fake), "it is of another file");
        std::fs::write(&zip, note).unwrap();
        assert_eq!(authenticate(&zip, own), Ok(()));
        std::fs::write(&zip, [note.as_slice(), b"!"].concat()).unwrap();
        assert_eq!(authenticate(&zip, own), Err(Fake));
        assert_eq!(from_hex("0aFf"), Some(vec![0x0a, 0xff]));
        for odd in ["", "0", "0g", "é1"] {
            assert_eq!(from_hex(odd), None, "{odd}");
        }
        clear(&dir);
    }
    #[::core::prelude::v1::test]
    fn the_new_app_takes_the_place_of_the_old_one() {
        let dir = folder("swap");
        let (old, new) = (dir.join("Mine.app"), dir.join("new").join(APP));
        app(&old, "1.0.0");
        app(&new, "9.0.0");
        swap(&new, &old).unwrap();
        assert_eq!(version_of(&old).as_deref(), Some("9.0.0"));
        assert_eq!(version_of(&new).as_deref(), Some("1.0.0"));
        // What is not there changes nothing.
        assert!(matches!(swap(&dir.join("none"), &old), Err(Refused(_))));
        assert_eq!(version_of(&old).as_deref(), Some("9.0.0"));
        clear(&dir);
    }
    #[::core::prelude::v1::test]
    fn a_checksum_is_what_shasum_says() {
        assert_eq!(
            platform::sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
