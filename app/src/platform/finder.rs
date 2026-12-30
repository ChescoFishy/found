//! Finder's windows, for whoever wants them in Found. macOS lets no other app
//! open folders, so Finder opens its window, and this asks it which folder it
//! shows and closes it again. Everything here is public: the list of windows
//! that are on the screen, and the Apple events Finder has for scripts.
use super::*;
use core_foundation::{
    array::CFArray,
    base::{CFType, TCFType},
    dictionary::CFDictionary,
    number::CFNumber,
    string::CFString,
};
use core_graphics::{geometry::CGRect, window as cg};
use objc2::{class, msg_send};
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{
    NSAppleEventDescriptor as Desc, NSAppleEventSendOptions, NSFileManager, NSNotification,
};
use std::{
    collections::HashSet,
    ffi::c_void,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread::{self, Thread},
    time::{Duration, Instant},
};

const FINDER: &str = "com.apple.finder";
/// What a new window of Finder shows on most Macs. It is a search, not a folder.
const RECENTS: &str = "/System/Library/CoreServices/Finder.app/Contents/Resources/MyLibraries/myDocuments.cannedSearch";

/// Where a window of Finder was.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Folder(PathBuf),
    /// Nowhere in particular: somebody only wanted a window.
    Start,
}
pub struct Arrival {
    pub place: Place,
    /// What was chosen in it, for apps that ask Finder itself to show a file.
    pub chosen: Vec<PathBuf>,
}
/// Whether macOS lets Found talk to Finder.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Consent {
    Given,
    Refused,
    /// Nobody was asked yet, or Finder does not run.
    #[default]
    Unknown,
}

const fn code(name: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*name)
}
/// Parts of an Apple event by their four letters. The bindings have these only
/// together with a whole framework more.
pub(super) trait Lettered {
    fn part(&self, name: &[u8; 4]) -> Option<Retained<Desc>>;
    fn set_part(&self, name: &[u8; 4], to: &Desc);
}
impl Lettered for Desc {
    fn part(&self, name: &[u8; 4]) -> Option<Retained<Desc>> {
        // SAFETY: a keyword is four letters in a `u32`, on both sides.
        unsafe { msg_send![self, paramDescriptorForKeyword: code(name)] }
    }
    fn set_part(&self, name: &[u8; 4], to: &Desc) {
        // SAFETY: as above.
        unsafe { msg_send![self, setDescriptor: to, forKeyword: code(name)] }
    }
}
/// An object as Apple events describe it: a kind, how it is found, and in what.
fn object(kind: &[u8; 4], form: &[u8; 4], which: &Desc, of: &Desc) -> Option<Retained<Desc>> {
    let record = Desc::recordDescriptor();
    record.set_part(b"want", &Desc::descriptorWithTypeCode(code(kind)));
    record.set_part(b"form", &Desc::descriptorWithEnumCode(code(form)));
    record.set_part(b"seld", which);
    record.set_part(b"from", of);
    // SAFETY: a type is four letters in a `u32` too.
    unsafe { msg_send![&*record, coerceToDescriptorType: code(b"obj ")] }
}
fn window(id: i32) -> Option<Retained<Desc>> {
    let id = Desc::descriptorWithInt32(id);
    object(b"brow", b"ID  ", &id, &Desc::nullDescriptor())
}
fn property(name: &[u8; 4], of: &Desc) -> Option<Retained<Desc>> {
    object(
        b"prop",
        b"prop",
        &Desc::descriptorWithTypeCode(code(name)),
        of,
    )
}
/// Finder's answer, or nothing if it has none or does not answer in time.
fn send(class: &[u8; 4], id: &[u8; 4], object: Option<&Desc>) -> Option<Retained<Desc>> {
    send_with(class, id, object.map(|o| (b"----", o)))
}
fn send_with(
    class: &[u8; 4],
    id: &[u8; 4],
    with: Option<(&[u8; 4], &Desc)>,
) -> Option<Retained<Desc>> {
    let finder = Desc::descriptorWithBundleIdentifier(&NSString::from_str(FINDER));
    // SAFETY: -1 lets macOS choose the number of the answer, 0 is no transaction.
    let event: Retained<Desc> = unsafe {
        msg_send![class!(NSAppleEventDescriptor), appleEventWithEventClass: code(class),
            eventID: code(id), targetDescriptor: &*finder, returnID: -1i16, transactionID: 0i32]
    };
    if let Some((name, value)) = with {
        // SAFETY: a parameter of an event is set as a field of a record is.
        unsafe { msg_send![&*event, setParamDescriptor: value, forKeyword: code(name)] }
    }
    let how = NSAppleEventSendOptions::WaitForReply | NSAppleEventSendOptions::NeverInteract;
    let reply = event.sendEventWithOptions_timeout_error(how, 2.).ok()?;
    let error = reply.part(b"errn");
    error.is_none_or(|e| e.int32Value() == 0).then_some(reply)
}
fn get(object: &Desc) -> Option<Retained<Desc>> {
    send(b"core", b"getd", Some(object))?.part(b"----")
}
/// The path in one of Finder's addresses, which are empty for what is no file.
fn path(address: &Desc) -> Option<PathBuf> {
    let text = address.stringValue()?.to_string();
    url::Url::parse(&text).ok()?.to_file_path().ok()
}
/// What a window of Finder shows. The Trash, AirDrop and searches
/// are things only Finder has, and stay there.
fn shown(id: i32) -> Option<Arrival> {
    objc2::rc::autoreleasepool(|_| {
        let window = window(id)?;
        let target = property(b"fvtg", &window)?;
        let address = get(&*property(b"pURL", &target)?)?;
        if let Some(folder) = path(&address) {
            let all = property(b"sele", &Desc::nullDescriptor());
            let all = all.and_then(|all| get(&*property(b"pURL", &all)?));
            let chosen = all.map_or(vec![], |all| {
                (1..=all.numberOfItems())
                    .filter_map(|i| path(&*all.descriptorAtIndex(i)?))
                    .filter(|p| p.parent() == Some(&*folder))
                    .collect()
            });
            let place = Place::Folder(folder);
            return Some(Arrival { place, chosen });
        }
        let start = Arrival {
            place: Place::Start,
            chosen: vec![],
        };
        // Some have new windows begin at the computer itself.
        let what = get(&target)?;
        // SAFETY: a keyword is four letters in a `u32`, on both sides.
        let what: Option<Retained<Desc>> =
            unsafe { msg_send![&*what, descriptorForKeyword: code(b"seld")] };
        if what.is_some_and(|what| what.enumCodeValue() == code(b"pcmp")) {
            return Some(start);
        }
        let title = get(&*property(b"pnam", &window)?)?.stringValue()?;
        let recents = NSFileManager::defaultManager();
        let recents = recents.displayNameAtPath(&NSString::from_str(RECENTS));
        (title.to_string() == recents.to_string()).then_some(start)
    })
}

#[repr(C, packed(2))]
struct AEDesc {
    kind: u32,
    data: *mut c_void,
}
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AECreateDesc(kind: u32, data: *const c_void, size: isize, out: *mut AEDesc) -> i16;
    fn AEDisposeDesc(desc: *mut AEDesc) -> i16;
    fn AEDeterminePermissionToAutomateTarget(
        target: *const AEDesc,
        class: u32,
        id: u32,
        ask: u8,
    ) -> i32;
    fn CGEventSourceFlagsState(state: i32) -> u64;
}
/// Whether Found may talk to Finder. With `ask` macOS puts the question to
/// whoever is there, once, and this waits for the answer: never on the main
/// thread.
pub fn consent(ask: bool) -> Consent {
    const ANY: u32 = code(b"****");
    let mut finder = AEDesc {
        kind: 0,
        data: std::ptr::null_mut(),
    };
    // SAFETY: the name is copied into `finder`, which is let go of below.
    let answer = unsafe {
        let name = FINDER.as_bytes();
        if AECreateDesc(
            code(b"bund"),
            name.as_ptr().cast(),
            name.len() as isize,
            &mut finder,
        ) != 0
        {
            return Consent::Unknown;
        }
        let answer = AEDeterminePermissionToAutomateTarget(&finder, ANY, ANY, ask.into());
        AEDisposeDesc(&mut finder);
        answer
    };
    match answer {
        0 => Consent::Given,
        -1743 => Consent::Refused,
        _ => Consent::Unknown,
    }
}

fn running() -> Option<Retained<NSRunningApplication>> {
    let finder = NSString::from_str(FINDER);
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&finder).firstObject()
}
/// The windows of an app, by the number that both macOS and Finder know them
/// by. Titles are not asked for: that would take a permission.
fn windows(pid: i32, all: bool) -> Vec<i32> {
    let which = if all {
        cg::kCGWindowListOptionAll
    } else {
        cg::kCGWindowListOptionOnScreenOnly
    };
    let Some(list) = cg::copy_window_info(which, 0) else {
        return vec![];
    };
    // SAFETY: CGWindowListCopyWindowInfo returns an array of string-keyed dictionaries.
    let list: CFArray<CFDictionary<CFString, CFType>> =
        unsafe { CFArray::wrap_under_get_rule(list.as_concrete_TypeRef()) };
    let keys = ["kCGWindowOwnerPID", "kCGWindowLayer", "kCGWindowNumber"].map(CFString::new);
    let bounds = CFString::new("kCGWindowBounds");
    let mut found = vec![];
    for one in list.iter() {
        let number = |key| one.find(key)?.downcast::<CFNumber>()?.to_i32();
        // Those on another layer are the desktop, menus and what is dragged.
        if number(&keys[0]) != Some(pid) || number(&keys[1]) != Some(0) {
            continue;
        }
        let size = one
            .find(&bounds)
            .and_then(|b| b.downcast::<CFDictionary>())
            .and_then(|b| CGRect::from_dict_representation(&b))
            .map(|r| r.size);
        if (all || size.is_some_and(|s| s.height >= 100.))
            && let Some(id) = number(&keys[2])
        {
            found.push(id)
        }
    }
    found
}

static ON: AtomicBool = AtomicBool::new(false);
/// Finder is the app in front.
static FRONT: AtomicBool = AtomicBool::new(false);
/// Until when a new window stays in Finder, in milliseconds since `begun`.
static SPARED: AtomicU64 = AtomicU64::new(0);
static WATCHER: OnceLock<Thread> = OnceLock::new();
fn begun() -> Instant {
    static BEGUN: OnceLock<Instant> = OnceLock::new();
    *BEGUN.get_or_init(Instant::now)
}
fn now() -> u64 {
    begun().elapsed().as_millis() as u64
}
fn wake() {
    if let Some(thread) = WATCHER.get() {
        thread.unpark()
    }
}
/// Begin or stop to take over the windows Finder opens from now on. Main thread.
pub fn follow(on: bool, tell: &async_channel::Sender<Arrival>) {
    if on && WATCHER.get().is_none() {
        observe();
        let tell = tell.clone();
        let watcher = thread::Builder::new().name("finder".into());
        if let Ok(thread) = watcher.spawn(move || watch(tell)) {
            let _ = WATCHER.set(thread.thread().clone());
        }
    }
    ON.store(on, Relaxed);
    wake()
}
#[cfg_attr(any(test, feature = "snapshots"), allow(dead_code))]
pub fn is_followed() -> bool {
    ON.load(Relaxed)
}
/// macOS tells which app comes to the front, so nothing has to be asked while
/// that is another one.
fn observe() {
    use objc2_app_kit::{NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification};
    let is_finder = |app: &NSRunningApplication| {
        let id = app.bundleIdentifier();
        id.is_some_and(|id| id.to_string() == FINDER)
    };
    let front = NSWorkspace::sharedWorkspace().frontmostApplication();
    FRONT.store(front.is_some_and(|app| is_finder(&app)), Relaxed);
    let block = block2::RcBlock::new(move |note: std::ptr::NonNull<NSNotification>| {
        // SAFETY: the notification lives as long as this call, and this key of
        // it always has the app.
        let app = unsafe { note.as_ref() }
            .userInfo()
            .and_then(|info| info.objectForKey(unsafe { NSWorkspaceApplicationKey }))
            .and_then(|app| app.downcast::<NSRunningApplication>().ok());
        FRONT.store(app.is_some_and(|app| is_finder(&app)), Relaxed);
        wake()
    });
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the block holds nothing, and is for as long as Found runs.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceDidActivateApplicationNotification),
            None,
            None,
            &block,
        )
    };
    std::mem::forget(observer)
}
/// The next window stays in Finder: somebody asked for Finder itself.
pub fn spare() {
    SPARED.store(now() + 4000, Relaxed)
}
/// Whether ⌥ is down, which leaves a window to Finder.
fn holds_option() -> bool {
    // SAFETY: it only reads the state of the keyboard for this session.
    unsafe { CGEventSourceFlagsState(0) & 0x0008_0000 != 0 }
}
fn is_young(app: &NSRunningApplication) -> bool {
    app.launchDate()
        .is_some_and(|date| date.timeIntervalSinceNow() > -8.)
}
fn watch(tell: async_channel::Sender<Arrival>) {
    let mut finder = 0;
    // Windows that are none of our business, or were dealt with.
    let mut known = HashSet::new();
    let mut held = None;
    loop {
        // What is there before somebody goes to Finder is not new.
        objc2::rc::autoreleasepool(|_| {
            if let Some(app) = running() {
                finder = app.processIdentifier();
                known = windows(finder, true).into_iter().collect()
            }
        });
        while !(ON.load(Relaxed) && FRONT.load(Relaxed)) {
            thread::park()
        }
        let since = Instant::now();
        while ON.load(Relaxed) && FRONT.load(Relaxed) {
            if holds_option() {
                held = Some(Instant::now())
            }
            objc2::rc::autoreleasepool(|_| {
                let Some(app) = running() else { return };
                let pid = app.processIdentifier();
                let on_screen = windows(pid, false);
                let new: Vec<_> = on_screen
                    .iter()
                    .copied()
                    .filter(|id| known.insert(*id))
                    .collect();
                // It opens the windows it had again when it starts.
                if std::mem::replace(&mut finder, pid) != pid || is_young(&app) {
                    return;
                }
                let asked =
                    held.is_some_and(|t: Instant| t.elapsed() < Duration::from_millis(1500));
                if asked || now() < SPARED.load(Relaxed) {
                    return;
                }
                for id in new {
                    let Some(arrival) = shown(id) else { continue };
                    // A window that closes takes its time to fade. Alone, Finder
                    // can be hidden, which happens at once. It has to close it
                    // right then: once it is hidden it does not know it any more.
                    let alone = on_screen == [id];
                    if alone {
                        app.hide();
                    }
                    if let Some(window) = window(id) {
                        send(b"core", b"clos", Some(&window));
                    }
                    // The app from before comes to the front, and Found after it.
                    let hidden = Instant::now();
                    while alone && app.isActive() && hidden.elapsed() < Duration::from_millis(120) {
                        thread::sleep(Duration::from_millis(4))
                    }
                    if tell.try_send(arrival).is_err() {
                        return;
                    }
                }
            });
            // Whoever just came here is about to open something.
            let soon = since.elapsed() < Duration::from_secs(3);
            thread::sleep(Duration::from_millis(if soon { 20 } else { 60 }))
        }
    }
}

/// Bring Finder to the front, with a file chosen in it or a window of its own,
/// and leave that window alone.
pub fn visit(file: Option<PathBuf>) {
    spare();
    thread::spawn(move || {
        let done = objc2::rc::autoreleasepool(|_| match &file {
            Some(file) => {
                let url = file_url(file, file.is_dir())?;
                let file = Desc::descriptorWithFileURL(&url);
                send(b"misc", b"mvis", Some(&file))
            }
            None => {
                let kind = Desc::descriptorWithTypeCode(code(b"brow"));
                send_with(b"core", b"crel", Some((b"kocl", &kind)))
            }
        });
        spare();
        if done.is_some() {
            send(b"misc", b"actv", None);
        } else {
            // Without permission Finder can still be brought to the front.
            let _ = std::process::Command::new("/usr/bin/open")
                .args(["-b", FINDER])
                .status();
        }
    });
}
