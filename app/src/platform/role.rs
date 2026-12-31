//! What macOS lets an app be: the one that shows files for the others, the one
//! for a kind of file, and one that is there from the login on. It is always
//! asked, never remembered: anyone can change it elsewhere.
use super::*;
#[cfg(any(test, feature = "snapshots"))]
pub use pretended::*;
#[cfg(not(any(test, feature = "snapshots")))]
pub use real::*;

/// Archives that macOS opens with an app of someone's choice. Those that only
/// end in .gz and the like are not here: most of them are no archives.
pub const ARCHIVES: [&str; 3] = [
    "public.zip-archive",
    "public.tar-archive",
    "com.rarlab.rar-archive",
];
/// What opens them on a Mac that nobody changed.
pub const UNPACKER: &str = "/System/Library/CoreServices/Applications/Archive Utility.app";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Login {
    #[default]
    Off,
    On,
    /// Registered, but turned off in System Settings.
    Refused,
}

#[cfg_attr(any(test, feature = "snapshots"), allow(dead_code))]
mod real {
    use super::*;
    use core_foundation::{base::TCFType, string::CFString, string::CFStringRef};
    use objc2::{class, msg_send, runtime::AnyObject};
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::{NSBundle, NSError};
    use objc2_uniform_type_identifiers::UTType;
    use std::ffi::c_void;

    #[link(name = "ServiceManagement", kind = "framework")]
    unsafe extern "C" {}
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFPreferencesAnyApplication: CFStringRef;
        static kCFPreferencesCurrentUser: CFStringRef;
        static kCFPreferencesAnyHost: CFStringRef;
        fn CFPreferencesCopyValue(
            key: CFStringRef,
            app: CFStringRef,
            user: CFStringRef,
            host: CFStringRef,
        ) -> *const c_void;
        fn CFPreferencesSetValue(
            key: CFStringRef,
            value: *const c_void,
            app: CFStringRef,
            user: CFStringRef,
            host: CFStringRef,
        );
        fn CFPreferencesSynchronize(app: CFStringRef, user: CFStringRef, host: CFStringRef) -> u8;
    }
    /// The app this runs in, which macOS has to be able to find again.
    fn own_id() -> Option<String> {
        Some(NSBundle::mainBundle().bundleIdentifier()?.to_string())
    }
    /// Which app shows files when another one says "Show in Finder".
    const VIEWER: &str = "NSFileViewer";
    /// The one there is besides Found.
    pub fn other_viewer() -> Option<String> {
        viewer().filter(|_| !shows_files())
    }
    fn viewer() -> Option<String> {
        let key = CFString::new(VIEWER);
        // SAFETY: the constants are of the system. A copy is ours to release,
        // which the wrapper does, and it is looked at before it is used.
        unsafe {
            let (app, user, host) = (
                kCFPreferencesAnyApplication,
                kCFPreferencesCurrentUser,
                kCFPreferencesAnyHost,
            );
            CFPreferencesSynchronize(app, user, host);
            let value = CFPreferencesCopyValue(key.as_concrete_TypeRef(), app, user, host);
            (!value.is_null())
                .then(|| core_foundation::base::CFType::wrap_under_create_rule(value))?
                .downcast::<CFString>()
                .map(|s| s.to_string())
        }
    }
    pub fn shows_files() -> bool {
        own_id().is_some_and(|own| viewer().is_some_and(|v| v.eq_ignore_ascii_case(&own)))
    }
    /// Take the role, or give it back to whoever had it. One that another app has
    /// since taken is not Found's to give.
    pub fn show_files(on: bool, former: Option<&str>) {
        let Some(own) = own_id() else { return };
        if !on && !shows_files() {
            return;
        }
        let key = CFString::new(VIEWER);
        let name = if on { Some(&*own) } else { former }.map(CFString::new);
        let value = name.as_ref().map_or(std::ptr::null(), |n| n.as_CFTypeRef());
        // SAFETY: as above; no value takes the setting away.
        unsafe {
            let (app, user, host) = (
                kCFPreferencesAnyApplication,
                kCFPreferencesCurrentUser,
                kCFPreferencesAnyHost,
            );
            CFPreferencesSetValue(key.as_concrete_TypeRef(), value, app, user, host);
            CFPreferencesSynchronize(app, user, host);
        }
    }

    fn own_app() -> Option<PathBuf> {
        let app = NSBundle::mainBundle().bundlePath();
        let app = PathBuf::from(app.to_string());
        (app.extension()? == "app").then_some(app)
    }
    /// The app for a kind of file. Nothing if there is none.
    pub fn app_for(kind: &str) -> Option<PathBuf> {
        objc2::rc::autoreleasepool(|_| {
            let kind = UTType::typeWithIdentifier(&NSString::from_str(kind))?;
            let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenContentType(&kind)?;
            Some(PathBuf::from(app.path()?.to_string()))
        })
    }
    /// Whether that is Found. macOS goes by the identifier, and there can be more
    /// than one Found on a Mac.
    pub fn is_own(app: &Path) -> bool {
        let app = NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy()));
        let id = app.and_then(|app| app.bundleIdentifier());
        id.is_some_and(|id| own_id().is_some_and(|own| own == id.to_string()))
    }
    /// Ask macOS to open a kind of file with an app, or with Found. It may put
    /// that to whoever is there; the channel closes once it is settled.
    pub fn set_app_for(kind: &str, app: Option<&Path>) -> async_channel::Receiver<()> {
        let (done, wait) = async_channel::bounded::<()>(1);
        objc2::rc::autoreleasepool(|_| {
            let kind = UTType::typeWithIdentifier(&NSString::from_str(kind));
            let own = own_app();
            let app = app.or(own.as_deref()).and_then(|app| file_url(app, true));
            let (Some(kind), Some(app)) = (kind, app) else {
                return;
            };
            let over = block2::RcBlock::new(move |_: *mut NSError| {
                done.close();
            });
            NSWorkspace::sharedWorkspace()
                .setDefaultApplicationAtURL_toOpenContentType_completionHandler(
                    &app,
                    &kind,
                    Some(&over),
                )
        });
        wait
    }

    fn service() -> Retained<AnyObject> {
        // SAFETY: the class and its method are there since macOS 13.
        unsafe { msg_send![class!(SMAppService), mainAppService] }
    }
    pub fn login() -> Login {
        // SAFETY: it takes nothing and gives a number.
        match unsafe { msg_send![&*service(), status] } {
            1isize => Login::On,
            2 => Login::Refused,
            _ => Login::Off,
        }
    }
    /// Open Found with the session, or not any more. What came of it `login`
    /// tells.
    pub fn set_login(on: bool) {
        // SAFETY: both only take the place for an error.
        let _: Result<(), Retained<NSError>> = unsafe {
            if on {
                msg_send![&*service(), registerAndReturnError: _]
            } else {
                msg_send![&*service(), unregisterAndReturnError: _]
            }
        };
    }
    pub fn login_settings() {
        // SAFETY: it takes nothing and gives nothing.
        unsafe { msg_send![class!(SMAppService), openSystemSettingsLoginItems] }
    }
    /// Whether macOS opened Found because someone logged in, and not because
    /// anybody wants to see it. Only true while the app starts, on the main
    /// thread.
    pub fn is_login() -> bool {
        if std::env::var_os("FOUND_AT_LOGIN").is_some() {
            return true;
        }
        let code = |name: &[u8; 4]| u32::from_be_bytes(*name);
        use finder::Lettered;
        let event = objc2_foundation::NSAppleEventManager::sharedAppleEventManager();
        let why = event.currentAppleEvent().and_then(|e| e.part(b"prdt"));
        if why.is_some_and(|why| why.enumCodeValue() == code(b"lgit")) {
            return true;
        }
        // Not every macOS says so. Nobody is faster than the Dock itself.
        let dock = NSString::from_str("com.apple.dock");
        let dock = NSRunningApplication::runningApplicationsWithBundleIdentifier(&dock);
        let fresh = dock
            .firstObject()
            .and_then(|dock| dock.launchDate())
            .is_some_and(|date| date.timeIntervalSinceNow() > -20.);
        fresh && login() == Login::On
    }
}

/// Nothing of the Mac these run on may change.
#[cfg(any(test, feature = "snapshots"))]
#[allow(dead_code)]
mod pretended {
    use super::*;
    use std::sync::Mutex;
    #[derive(Default)]
    struct Mac {
        viewer: bool,
        login: bool,
        apps: Vec<(String, Option<PathBuf>)>,
    }
    static MAC: Mutex<Mac> = Mutex::new(Mac {
        viewer: false,
        login: false,
        apps: vec![],
    });
    pub fn shows_files() -> bool {
        MAC.lock().unwrap().viewer
    }
    pub fn other_viewer() -> Option<String> {
        None
    }
    pub fn show_files(on: bool, _: Option<&str>) {
        MAC.lock().unwrap().viewer = on
    }
    pub fn app_for(kind: &str) -> Option<PathBuf> {
        let mac = MAC.lock().unwrap();
        let set = mac.apps.iter().rev().find(|(k, _)| k == kind);
        Some(set.map_or_else(
            || UNPACKER.into(),
            |(_, app)| {
                app.clone()
                    .unwrap_or_else(|| "/Applications/Found.app".into())
            },
        ))
    }
    pub fn is_own(app: &Path) -> bool {
        app.ends_with("Found.app")
    }
    pub fn set_app_for(kind: &str, app: Option<&Path>) -> async_channel::Receiver<()> {
        let app = app.map(Path::to_owned);
        MAC.lock().unwrap().apps.push((kind.into(), app));
        async_channel::bounded(1).1
    }
    pub fn login() -> Login {
        if MAC.lock().unwrap().login {
            Login::On
        } else {
            Login::Off
        }
    }
    pub fn set_login(on: bool) {
        MAC.lock().unwrap().login = on
    }
    pub fn login_settings() {}
    pub fn is_login() -> bool {
        false
    }
}
