use super::*;
use objc2::{rc::autoreleasepool, runtime::ProtocolObject};
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardWriting};
use objc2_foundation::{NSFileManager, NSURL};
use std::{
    cell::RefCell,
    process::Command,
    time::{Duration, Instant},
};
pub fn file_url(path: &Path, dir: bool) -> Option<Retained<NSURL>> {
    Some(NSURL::fileURLWithPath_isDirectory(
        &NSString::from_str(path.to_str()?),
        dir,
    ))
}
/// macOS takes the accents in a path apart. The same files with their names as
/// the disk has them, for what is copied or moved by this path to keep its own.
pub fn stored(path: PathBuf) -> PathBuf {
    if path.as_os_str().is_ascii() {
        return path;
    }
    let apart = |s: &std::ffi::OsStr| {
        NSString::from_str(&s.to_string_lossy()).decomposedStringWithCanonicalMapping()
    };
    autoreleasepool(|_| {
        let mut out = PathBuf::new();
        for part in &path {
            out.push(part);
            // A file can have another name elsewhere, which would be the wrong one.
            if !part.is_ascii()
                && let Some(name) = found_core::sys::stored_name(&out)
                && apart(&name) == apart(part)
            {
                out.set_file_name(name)
            }
        }
        out
    })
}
/// Looking up even one name can wait on a server. Only plain paths can
/// go straight from the pasteboard to the operation.
pub fn with_stored(
    paths: Vec<PathBuf>,
    app: &mut Browser,
    cx: &mut Cx,
    take: impl FnOnce(&mut Browser, Vec<PathBuf>, &mut Cx) + 'static,
) {
    if paths.iter().all(|p| p.as_os_str().is_ascii()) {
        return take(app, paths, cx);
    }
    let task = cx
        .background_executor()
        .spawn(async move { paths.into_iter().map(stored).collect() });
    cx.spawn(async move |this, cx| {
        let paths = task.await;
        this.update(cx, |app, cx| take(app, paths, cx)).ok();
    })
    .detach()
}
/// Where it went, if macOS says so.
pub fn trash(path: &Path) -> Result<Option<PathBuf>, String> {
    #[cfg(feature = "snapshots")]
    return snap::trash(path);
    #[cfg(not(feature = "snapshots"))]
    autoreleasepool(|_| {
        let url = file_url(path, false).ok_or_else(|| tr("Something unexpected went wrong."))?;
        let mut out = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut out))
            .map_err(|e| e.localizedDescription().to_string())?;
        Ok(out
            .and_then(|u| u.path())
            .map(|s| PathBuf::from(s.to_string())))
    })
}
/// What macOS calls one of its own error numbers.
pub fn error(code: i32) -> String {
    use objc2_foundation::{NSError, NSPOSIXErrorDomain};
    autoreleasepool(|_| {
        // The domain is a constant of the system.
        let e = unsafe {
            NSError::errorWithDomain_code_userInfo(NSPOSIXErrorDomain, code as isize, None)
        };
        // The description begins with a sentence that only says it did not work,
        // which whatever shows this has said already.
        match e.localizedFailureReason() {
            Some(why) => format!("{why}."),
            None => e.localizedDescription().to_string(),
        }
    })
}
/// The one everybody shares, except in a test: that must not take away what
/// someone copied.
fn pasteboard() -> Retained<NSPasteboard> {
    #[cfg(feature = "snapshots")]
    return NSPasteboard::pasteboardWithName(&NSString::from_str(&format!(
        "app.found.snap.{}",
        std::process::id()
    )));
    #[cfg(not(feature = "snapshots"))]
    if cfg!(test) || std::env::var_os("FOUND_DATA").is_some() {
        NSPasteboard::pasteboardWithName(&NSString::from_str("app.found.test"))
    } else {
        NSPasteboard::generalPasteboard()
    }
}
/// Take the clipboard over from whoever had it. Files still on their way there
/// stay out. Goes before everything that is copied in here.
pub fn claim() -> isize {
    pasteboard().clearContents()
}
// macOS takes 0.1 ms to put a file on the clipboard, a second for ten thousand,
// and a fifth of that to read one. The clipboard is not made for two threads,
// so both go in steps that leave room for a frame.
const STEP: Duration = Duration::from_millis(4);
thread_local! {
    /// What will be on the clipboard, and a channel that closes when it is.
    static COMING: RefCell<Option<(Clipboard, async_channel::Receiver<()>)>> =
        const { RefCell::new(None) };
}
/// Waits for files that are still on their way to the clipboard.
pub fn coming() -> Option<async_channel::Receiver<()>> {
    COMING.with_borrow(|c| c.as_ref().map(|(_, wait)| wait.clone()))
}
/// Files on their way to the clipboard.
pub struct Writing {
    pub clip: Clipboard,
    files: Vec<(PathBuf, bool)>,
    next: usize,
    /// Dropped with this, which lets those go on who wait.
    _done: async_channel::Sender<()>,
}
impl Writing {
    pub fn new(files: Vec<(PathBuf, bool)>, cut: bool) -> Self {
        let clip = Clipboard {
            stamp: claim(),
            cut,
            files: files.len(),
            text: false,
        };
        let (_done, wait) = async_channel::bounded(1);
        COMING.set(Some((clip, wait)));
        Self {
            clip,
            files,
            next: 0,
            _done,
        }
    }
    /// Go on for a moment. Says at the end whether all of them are there:
    /// something newer may have been copied, here or in another app.
    pub fn step(&mut self) -> Option<bool> {
        let (pb, begun) = (pasteboard(), Instant::now());
        while pb.changeCount() == self.clip.stamp {
            let part = &self.files[self.next..];
            let part = &part[..part.len().min(10)];
            if part.is_empty() {
                if self.clip.cut {
                    pb.setString_forType(
                        &NSString::from_str("1"),
                        &NSString::from_str("app.found.cut"),
                    );
                }
                return Some(true);
            }
            let written = autoreleasepool(|_| {
                let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = part
                    .iter()
                    .filter_map(|(p, d)| file_url(p, *d).map(ProtocolObject::from_retained))
                    .collect();
                pb.writeObjects(&NSArray::from_retained_slice(&items))
            });
            if !written {
                break;
            }
            self.next += part.len();
            if begun.elapsed() > STEP {
                return None;
            }
        }
        Some(false)
    }
}
impl Drop for Writing {
    fn drop(&mut self) {
        COMING.with_borrow_mut(|c| drop(c.take_if(|(clip, _)| clip.stamp == self.clip.stamp)))
    }
}
#[derive(Default, Clone, Copy)]
pub struct Clipboard {
    pub stamp: isize,
    pub cut: bool,
    /// Files, and how many.
    pub files: usize,
    /// Text, which may be a path. Only reading it would tell.
    pub text: bool,
}
pub fn clipboard() -> Clipboard {
    let pb = pasteboard();
    let stamp = pb.changeCount();
    let coming = COMING.with_borrow(|c| c.as_ref().map(|(clip, _)| *clip));
    if let Some(clip) = coming.filter(|c| c.stamp == stamp) {
        return clip;
    }
    let types = pb.types();
    let has = |s: &str| {
        types
            .as_ref()
            .is_some_and(|types| types.containsObject(&NSString::from_str(s)))
    };
    Clipboard {
        stamp: pb.changeCount(),
        files: if has("public.file-url") {
            pb.pasteboardItems().map_or(1, |items| items.count())
        } else {
            0
        },
        text: has("public.utf8-plain-text") && !has("public.file-url"),
        cut: has("app.found.cut"),
    }
}
pub fn finish_cut(stamp: isize) {
    let pb = pasteboard();
    if stamp == pb.changeCount() {
        pb.clearContents();
    }
}
/// Reads the files on the clipboard.
pub struct Reading {
    stamp: isize,
    items: Retained<NSArray<NSPasteboardItem>>,
    next: usize,
    files: Vec<PathBuf>,
}
impl Reading {
    pub fn new() -> Option<Self> {
        let pb = pasteboard();
        Some(Self {
            stamp: pb.changeCount(),
            items: pb.pasteboardItems()?,
            next: 0,
            files: vec![],
        })
    }
    /// Go on for a moment, and hand them over at the end. None of them if
    /// something else was copied meanwhile.
    pub fn step(&mut self) -> Option<Vec<PathBuf>> {
        let (pb, begun) = (pasteboard(), Instant::now());
        if pb.changeCount() != self.stamp {
            return Some(vec![]);
        }
        while self.next < self.items.count() {
            let item = self.items.objectAtIndex(self.next);
            self.next += 1;
            let file = autoreleasepool(|_| {
                let text = item.stringForType(&NSString::from_str("public.file-url"))?;
                // Some apps name a file by its number instead of its path.
                let url = NSURL::URLWithString(&text)?.filePathURL()?;
                Some(PathBuf::from(url.path()?.to_string()))
            });
            self.files.extend(file);
            if begun.elapsed() > STEP {
                return None;
            }
        }
        Some(std::mem::take(&mut self.files))
    }
}
/// A new and empty folder on the same disk as `path`, for what will take its
/// place. macOS clears away one that is left behind.
pub fn folder_beside(path: &Path) -> Result<PathBuf, String> {
    use objc2_foundation::{NSSearchPathDirectory, NSSearchPathDomainMask};
    autoreleasepool(|_| {
        let url = file_url(path, true).ok_or_else(|| tr("Something unexpected went wrong."))?;
        let made = NSFileManager::defaultManager()
            .URLForDirectory_inDomain_appropriateForURL_create_error(
                NSSearchPathDirectory::ItemReplacementDirectory,
                NSSearchPathDomainMask::UserDomainMask,
                Some(&url),
                true,
            )
            .map_err(|e| e.localizedDescription().to_string())?;
        let path = made.path().map(|p| PathBuf::from(p.to_string()));
        path.ok_or_else(|| tr("Something unexpected went wrong."))
    })
}
/// In hexadecimal, as `shasum -a 256` writes it.
pub fn sha256(bytes: &[u8]) -> String {
    unsafe extern "C" {
        // Of CommonCrypto, which is a part of the system library.
        fn CC_SHA256(data: *const libc::c_void, len: u32, out: *mut u8) -> *mut u8;
    }
    let mut out = [0; 32];
    let len = u32::try_from(bytes.len()).expect("downloads are smaller than a gigabyte");
    // It reads `len` bytes and writes 32.
    unsafe { CC_SHA256(bytes.as_ptr().cast(), len, out.as_mut_ptr()) };
    out.iter().map(|b| format!("{b:02x}")).collect()
}
/// "26.1.0", in the way `update::feed` compares versions.
pub fn macos() -> String {
    let v = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    format!("{}.{}.{}", v.majorVersion, v.minorVersion, v.patchVersion)
}
pub fn visit(url: &str) {
    launch(vec![url.into()])
}
/// Hand over to `open`, which starts apps and says so itself if it can't.
fn launch(args: Vec<std::ffi::OsString>) {
    #[cfg(feature = "snapshots")]
    return snap::instead("open", &args.iter().map(Path::new).collect::<Vec<_>>());
    #[cfg(not(feature = "snapshots"))]
    std::thread::spawn(move || {
        let _ = Command::new("/usr/bin/open").args(args).status();
    });
}
pub fn open(files: Vec<PathBuf>) {
    // An archive that macOS hands to Found would come straight back.
    let mut files = files;
    files.retain(|file| match stand_in::unpacker(file) {
        Some(app) => {
            open_with(app, vec![file.clone()]);
            false
        }
        None => true,
    });
    if !files.is_empty() {
        launch(files.into_iter().map(Into::into).collect())
    }
}
pub fn reveal_in_finder(path: PathBuf) {
    // Somebody who says so in Found means Finder, whoever shows files for others.
    #[cfg(not(any(test, feature = "snapshots")))]
    if role::shows_files() || finder::is_followed() {
        return finder::visit(Some(path));
    }
    launch(vec!["-R".into(), path.into()])
}
pub fn terminal(path: PathBuf) {
    launch(vec!["-a".into(), "Terminal".into(), path.into()])
}
pub fn open_with(app: PathBuf, files: Vec<PathBuf>) {
    let mut args = vec!["-a".into(), app.into()];
    args.extend(files.into_iter().map(Into::into));
    launch(args)
}
// Apple removed the Privacy_AllFiles deep link in macOS 27.3.
pub fn needs_privacy_step() -> bool {
    let v = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    (v.majorVersion, v.minorVersion) >= (27, 3)
}

pub fn full_access_settings() {
    // On 27.3 this still scrolls Privacy & Security to the Full Disk Access
    // row. Opening the parent pane alone leaves the row off screen.
    let page = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
    launch(vec![page.into()])
}
/// Whether Found is on that list. macOS has no question for it, but opens its
/// own record of permissions only to those that are. Trying it also puts Found
/// on the list, switched off, where it can then be found.
pub fn has_full_access() -> bool {
    let record = home().join("Library/Application Support/com.apple.TCC/TCC.db");
    std::fs::File::open(record).is_ok()
}
/// What a Finder alias stands for, or nothing for any other file. Reads the
/// disk, and never asks to mount one that is not there.
pub fn original(path: &Path) -> Option<PathBuf> {
    use objc2_foundation::{NSNumber, NSURLBookmarkResolutionOptions as How, NSURLIsAliasFileKey};
    autoreleasepool(|_| {
        let url = file_url(path, false)?;
        let mut alias = None;
        // The key belongs to a yes or no, which is checked below.
        unsafe { url.getResourceValue_forKey_error(&mut alias, NSURLIsAliasFileKey) }.ok()?;
        alias?.downcast_ref::<NSNumber>()?.as_bool().then_some(())?;
        let to = NSURL::URLByResolvingAliasFileAtURL_options_error(
            &url,
            How::WithoutUI | How::WithoutMounting,
        )
        .ok()?;
        Some(PathBuf::from(to.path()?.to_string()))
    })
}
/// The name of a user, or the number if it has none.
pub fn owner(uid: u32) -> String {
    if cfg!(feature = "snapshots") {
        return "robin".into();
    }
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut text = [0; 4096];
    let mut found = std::ptr::null_mut();
    // The name points into `text`, which outlives the copy made of it.
    unsafe {
        let failed = libc::getpwuid_r(
            uid,
            entry.as_mut_ptr(),
            text.as_mut_ptr(),
            text.len(),
            &mut found,
        );
        if failed != 0 || found.is_null() {
            return uid.to_string();
        }
        let name = std::ffi::CStr::from_ptr((*found).pw_name);
        name.to_string_lossy().into_owned()
    }
}
/// The archive is written under a hidden name and takes its place, the first
/// free one, when it is complete. No archive that was there is ever touched.
pub fn compress(files: &[PathBuf]) -> Result<PathBuf, String> {
    let wrong = || tr("Something unexpected went wrong.");
    let parent = files
        .first()
        .and_then(|p| p.parent())
        .filter(|parent| files.iter().all(|p| p.parent() == Some(parent)))
        .ok_or_else(wrong)?;
    let base = match files {
        [one] => one.file_name().ok_or_else(wrong)?.to_os_string(),
        _ => tr("Archive").into(),
    };
    let mut wanted = base;
    wanted.push(".zip");
    let wanted = parent.join(wanted);
    // Both archivers can overwrite an existing path. Give them a private directory.
    use std::os::unix::fs::DirBuilderExt;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let scratch = parent.join(format!(
        ".found-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Relaxed)
    ));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&scratch)
        .map_err(|e| e.to_string())?;
    let part = scratch.join("archive.zip");
    let mut command = if let [one] = files {
        let mut c = Command::new("/usr/bin/ditto");
        c.args(["-c", "-k", "--sequesterRsrc", "--keepParent"])
            .arg(one)
            .arg(&part);
        c
    } else {
        let mut c = Command::new("/usr/bin/zip");
        // By default zip silently leaves missing or unreadable inputs out.
        c.current_dir(parent).args(["-qry", "-MM"]).arg(&part);
        // "./" keeps a name that starts with "-" from being read as an option.
        c.args(
            files
                .iter()
                .filter_map(|p| Some(Path::new(".").join(p.file_name()?))),
        );
        c
    };
    let made = command.status().is_ok_and(|s| s.success());
    let placed = made.then(|| {
        // Another file can take the name between looking and renaming.
        (0..20).find_map(|attempt| {
            let path = if attempt == 0 {
                wanted.clone()
            } else {
                found_core::name::unique_path(&wanted, false, None)
            };
            found_core::ops::rename(&part, &path).ok().map(|()| path)
        })
    });
    let result = placed.flatten().ok_or_else(wrong);
    let _ = std::fs::remove_dir_all(scratch);
    result
}
/// A disk or server, as the sidebar shows it.
#[derive(Clone, PartialEq)]
pub struct Disk {
    pub path: PathBuf,
    pub name: String,
    pub symbol: &'static str,
    pub ejectable: bool,
}
pub fn volumes() -> Vec<Disk> {
    use objc2_foundation::{
        NSNumber, NSURLVolumeIsEjectableKey, NSURLVolumeIsLocalKey, NSURLVolumeIsRemovableKey,
        NSURLVolumeLocalizedNameKey, NSVolumeEnumerationOptions,
    };
    autoreleasepool(|_| {
        let keys = unsafe {
            [
                NSURLVolumeIsEjectableKey,
                NSURLVolumeIsRemovableKey,
                NSURLVolumeIsLocalKey,
                NSURLVolumeLocalizedNameKey,
            ]
        };
        let keys = NSArray::from_slice(&keys);
        let mounted = NSFileManager::defaultManager()
            .mountedVolumeURLsIncludingResourceValuesForKeys_options(
                Some(&keys),
                NSVolumeEnumerationOptions::SkipHiddenVolumes,
            );
        let read = |url: Retained<NSURL>| {
            let path = PathBuf::from(url.path()?.to_string());
            let values = url.resourceValuesForKeys_error(&keys).ok();
            let value = |i| values.as_ref()?.objectForKey(&*keys.objectAtIndex(i));
            let yes = |i| Some(value(i)?.downcast_ref::<NSNumber>()?.as_bool());
            let local = yes(2) != Some(false);
            let ejectable = yes(0) == Some(true) || yes(1) == Some(true) || !local;
            Some(Disk {
                name: value(3)
                    .and_then(|v| Some(v.downcast_ref::<NSString>()?.to_string()))
                    .unwrap_or_else(|| name(&path)),
                symbol: match (local, ejectable) {
                    (false, _) => "server.rack",
                    (_, true) => "externaldrive",
                    _ => "internaldrive",
                },
                ejectable: ejectable && path != Path::new("/"),
                path,
            })
        };
        let all = mounted.iter().flatten().filter_map(read);
        // What is plugged in right now does not belong in a picture.
        #[cfg(feature = "snapshots")]
        let all = all.filter(|d| d.path == Path::new("/")).chain([Disk {
            path: "/Volumes/Backup".into(),
            name: "Backup".into(),
            symbol: "externaldrive",
            ejectable: true,
        }]);
        all.collect()
    })
}
pub fn eject(path: &Path) -> Result<(), String> {
    #[cfg(feature = "snapshots")]
    return Err(format!("{} is made up", path.display()));
    #[cfg(not(feature = "snapshots"))]
    eject_disk(path)
}
#[cfg_attr(feature = "snapshots", allow(dead_code))]
fn eject_disk(path: &Path) -> Result<(), String> {
    autoreleasepool(|_| {
        let url = file_url(path, true).ok_or("Invalid path")?;
        NSWorkspace::sharedWorkspace()
            .unmountAndEjectDeviceAtURL_error(&url)
            .map_err(|e| e.to_string())
    })
}
pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}
pub fn more_contrast() -> bool {
    #[cfg(feature = "snapshots")]
    if snap::contrast() {
        return true;
    }
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
}
/// The accent color chosen in System Settings, and the one of selected text on
/// it, as they are in light or in dark.
pub fn accent(dark: bool) -> Option<[Rgba; 2]> {
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSColorSpace,
    };
    // Names of the system's own appearances.
    let name = unsafe {
        if dark {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    let found = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = found.clone();
    NSAppearance::appearanceNamed(name)?.performAsCurrentDrawingAppearance(&block2::RcBlock::new(
        move || {
            let read = |color: Retained<NSColor>| {
                let c = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
                let part = |v: f64| v as f32;
                Some(Rgba {
                    r: part(c.redComponent()),
                    g: part(c.greenComponent()),
                    b: part(c.blueComponent()),
                    a: part(c.alphaComponent()),
                })
            };
            let pair = read(NSColor::controlAccentColor())
                .zip(read(NSColor::selectedContentBackgroundColor()));
            out.set(pair.map(|(accent, selection)| [accent, selection]))
        },
    ));
    found.get()
}
/// Read aloud by VoiceOver, for what is only shown for a moment.
pub fn say(text: &str) {
    use objc2::{MainThreadMarker, runtime::AnyObject};
    use objc2_app_kit::{
        NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
        NSAccessibilityPostNotificationWithUserInfo, NSApplication,
    };
    use objc2_foundation::NSDictionary;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let text = NSString::from_str(text);
    // Keys and notification are constants of the system; the value is a string.
    unsafe {
        let info: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&[NSAccessibilityAnnouncementKey], &[&*text as &AnyObject]);
        NSAccessibilityPostNotificationWithUserInfo(
            &NSApplication::sharedApplication(mtm),
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        )
    }
}
/// Room left on the disk a folder is on, counting what macOS would clear away.
pub fn free_space(path: &Path) -> Option<u64> {
    if cfg!(feature = "snapshots") {
        return Some(274_000_000_000);
    }
    use objc2_foundation::{
        NSNumber, NSURLVolumeAvailableCapacityForImportantUsageKey, NSURLVolumeAvailableCapacityKey,
    };
    autoreleasepool(|_| {
        let url = file_url(path, true)?;
        let read = |key| {
            let values = url
                .resourceValuesForKeys_error(&NSArray::from_slice(&[key]))
                .ok()?;
            let n = values.objectForKey(key)?;
            let signed = n.downcast_ref::<NSNumber>()?.as_i64();
            u64::try_from(signed).ok().filter(|n| *n > 0)
        };
        // The first is zero on disks that have nothing to clear away.
        unsafe {
            read(NSURLVolumeAvailableCapacityForImportantUsageKey)
                .or_else(|| read(NSURLVolumeAvailableCapacityKey))
        }
    })
}
/// How much room a disk has left, and how much there is in all.
pub fn room(disk: &Path) -> Option<(u64, u64)> {
    if cfg!(feature = "snapshots") {
        let free = if disk == Path::new("/") { 274 } else { 38 };
        return Some((free * 1_000_000_000, 994_000_000_000));
    }
    use objc2_foundation::{NSNumber, NSURLVolumeTotalCapacityKey};
    let all = autoreleasepool(|_| {
        let key = unsafe { NSURLVolumeTotalCapacityKey };
        let values = file_url(disk, true)?
            .resourceValuesForKeys_error(&NSArray::from_slice(&[key]))
            .ok()?;
        let n = values.objectForKey(key)?;
        Some(n.downcast_ref::<NSNumber>()?.as_u64()).filter(|n| *n > 0)
    })?;
    // A full disk answers nothing at all.
    Some((free_space(disk).unwrap_or(0), all))
}

#[::core::prelude::v1::test]
fn files_reach_the_clipboard_unless_something_newer_does() {
    let files = |n: usize| -> Vec<_> {
        (0..n)
            .map(|i| (PathBuf::from(format!("/tmp/found {i}.txt")), false))
            .collect()
    };
    let paths = |n| files(n).into_iter().map(|f| f.0).collect::<Vec<_>>();
    let read = || {
        let mut reading = Reading::new().unwrap();
        std::iter::from_fn(|| Some(reading.step())).flatten().next()
    };
    let finish = |mut w: Writing| std::iter::from_fn(|| Some(w.step())).flatten().next();
    // It is known at once what will be there, and that it is still coming.
    let writing = Writing::new(files(300), true);
    assert_eq!((clipboard().files, clipboard().cut), (300, true));
    let wait = coming().unwrap();
    assert!(!wait.is_closed());
    assert_eq!(finish(writing), Some(true));
    assert!(wait.is_closed() && coming().is_none());
    assert_eq!(read(), Some(paths(300)));
    assert_eq!((clipboard().files, clipboard().cut), (300, true));
    // The older of two copies stays out, even if it has more to do.
    let mut old = Writing::new(files(300), true);
    old.step();
    let new = Writing::new(files(2), false);
    assert_eq!(old.step(), Some(false));
    drop(old);
    assert!(coming().is_some());
    assert_eq!(finish(new), Some(true));
    assert_eq!(read(), Some(paths(2)));
    assert_eq!((clipboard().files, clipboard().cut), (2, false));
}

#[::core::prelude::v1::test]
fn accents_stay_as_the_disk_has_them() {
    let dir = std::env::temp_dir().join(format!("found-stored-{}", std::process::id()));
    let dir = dir.join("a\u{f1}o");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let (whole, apart) = (dir.join("R\u{e9}sum\u{e9}"), dir.join("cafe\u{301}"));
    for path in [&whole, &apart] {
        std::fs::write(path, "").unwrap()
    }
    let taken_apart = dir
        .parent()
        .unwrap()
        .join("an\u{303}o/Re\u{301}sume\u{301}");
    assert_eq!(stored(taken_apart), whole);
    assert_eq!(stored(dir.join("caf\u{e9}")), apart);
    // Nothing is known about one that is not there.
    let gone = dir.join("nin\u{303}o");
    assert_eq!(stored(gone.clone()), gone);
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}
