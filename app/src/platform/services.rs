use super::*;
use objc2::{rc::autoreleasepool, runtime::ProtocolObject};
use objc2_app_kit::{NSPasteboard, NSPasteboardWriting};
use objc2_foundation::{NSFileManager, NSURL};
use std::process::Command;
pub fn file_url(path: &Path, dir: bool) -> Option<Retained<NSURL>> {
    Some(NSURL::fileURLWithPath_isDirectory(
        &NSString::from_str(path.to_str()?),
        dir,
    ))
}
/// Where it went, if macOS says so.
pub fn trash(path: &Path) -> Result<Option<PathBuf>, String> {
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
    // The domain is a constant of the system.
    let e =
        unsafe { NSError::errorWithDomain_code_userInfo(NSPOSIXErrorDomain, code as isize, None) };
    e.localizedDescription().to_string()
}
/// The one everybody shares, except in a test: that must not take away what
/// someone copied.
fn pasteboard() -> Retained<NSPasteboard> {
    if std::env::var_os("FOUND_GPUI_DATA").is_some() {
        NSPasteboard::pasteboardWithName(&NSString::from_str("app.found.Found.gpui.test"))
    } else {
        NSPasteboard::generalPasteboard()
    }
}
pub fn put_files(files: Vec<(PathBuf, bool)>, cut: bool) -> isize {
    let pb = pasteboard();
    let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = files
        .iter()
        .filter_map(|(p, d)| file_url(p, *d).map(ProtocolObject::from_retained))
        .collect();
    if items.is_empty() {
        return -1;
    }
    pb.clearContents();
    if pb.writeObjects(&NSArray::from_retained_slice(&items)) && cut {
        pb.setString_forType(
            &NSString::from_str("1"),
            &NSString::from_str("app.found.cut"),
        );
    }
    pb.changeCount()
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
pub fn pasted() -> Vec<PathBuf> {
    let pb = pasteboard();
    let Some(items) = pb.pasteboardItems() else {
        return vec![];
    };
    items
        .iter()
        .filter_map(|x| {
            let text = x.stringForType(&NSString::from_str("public.file-url"))?;
            // Some apps name a file by its number instead of its path.
            let url = NSURL::URLWithString(&text)?.filePathURL()?;
            Some(PathBuf::from(url.path()?.to_string()))
        })
        .collect()
}
/// Hand over to `open`, which starts apps and says so itself if it can't.
fn launch(args: Vec<std::ffi::OsString>) {
    std::thread::spawn(move || {
        let _ = Command::new("/usr/bin/open").args(args).status();
    });
}
pub fn open(files: Vec<PathBuf>) {
    launch(files.into_iter().map(Into::into).collect())
}
pub fn terminal(path: PathBuf) {
    launch(vec!["-a".into(), "Terminal".into(), path.into()])
}
pub fn open_with(app: PathBuf, files: Vec<PathBuf>) {
    let mut args = vec!["-a".into(), app.into()];
    args.extend(files.into_iter().map(Into::into));
    launch(args)
}
/// Where someone can let Found into the folders macOS guards.
pub fn privacy_settings() {
    let page = "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders";
    launch(vec![page.into()])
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
    let part = parent.join(format!(
        ".found-{}-{:?}.zip",
        std::process::id(),
        std::thread::current().id()
    ));
    let mut command = if let [one] = files {
        let mut c = Command::new("/usr/bin/ditto");
        c.args(["-c", "-k", "--sequesterRsrc", "--keepParent"])
            .arg(one)
            .arg(&part);
        c
    } else {
        let mut c = Command::new("/usr/bin/zip");
        c.current_dir(parent).arg("-qry").arg(&part);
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
        (0..20).find_map(|_| {
            let path = found_core::name::unique_path(&wanted, false, None);
            found_core::ops::rename(&part, &path).ok().map(|()| path)
        })
    });
    placed.flatten().ok_or_else(|| {
        let _ = std::fs::remove_file(&part);
        wrong()
    })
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
        mounted.iter().flatten().filter_map(read).collect()
    })
}
pub fn eject(path: &Path) -> Result<(), String> {
    let url = file_url(path, true).ok_or("Invalid path")?;
    NSWorkspace::sharedWorkspace()
        .unmountAndEjectDeviceAtURL_error(&url)
        .map_err(|e| e.to_string())
}
pub fn more_contrast() -> bool {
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
            Some(n.downcast_ref::<NSNumber>()?.as_u64()).filter(|n| *n > 0)
        };
        // The first is zero on disks that have nothing to clear away.
        unsafe {
            read(NSURLVolumeAvailableCapacityForImportantUsageKey)
                .or_else(|| read(NSURLVolumeAvailableCapacityKey))
        }
    })
}
