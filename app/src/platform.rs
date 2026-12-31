//! Keep filesystem services and Cocoa objects on this side of the boundary.
use super::*;
use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSBundle, NSString};
use std::sync::OnceLock;

/// The bundle identifier of the running `.app`, if any (`app.found` for releases,
/// `app.found.dev` for local Developer builds, `None` for bare binaries and tests).
pub fn bundle_id() -> Option<&'static str> {
    static ID: OnceLock<Option<String>> = OnceLock::new();
    ID.get_or_init(|| {
        objc2::rc::autoreleasepool(|_| {
            NSBundle::mainBundle()
                .bundleIdentifier()
                .map(|id| id.to_string())
                .filter(|id| !id.is_empty())
        })
    })
    .as_deref()
}
fn is_developer_bundle_id(id: Option<&str>) -> bool {
    id.is_some_and(|id| id.ends_with(".dev"))
}
/// True for local `Found (Developer).app` builds (`CFBundleIdentifier` ends in `.dev`).
pub fn is_developer_build() -> bool {
    is_developer_bundle_id(bundle_id())
}
/// Source commit and build timestamp stamped into `Info.plist` by `scripts/build.sh --dev`.
pub fn build_commit() -> Option<&'static str> {
    static COMMIT: OnceLock<Option<String>> = OnceLock::new();
    COMMIT
        .get_or_init(|| {
            objc2::rc::autoreleasepool(|_| {
                let value = NSBundle::mainBundle()
                    .objectForInfoDictionaryKey(&NSString::from_str("FoundBuildCommit"))?;
                let text = value.downcast_ref::<NSString>()?.to_string();
                (!text.is_empty()).then_some(text)
            })
        })
        .as_deref()
}
pub fn import_settings() -> Settings {
    use objc2::AnyThread;
    use objc2_foundation::NSUserDefaults;
    let mut s = Settings::default();
    if std::env::var_os("FOUND_DATA").is_some() || is_developer_build() {
        return s;
    }
    objc2::rc::autoreleasepool(|_| {
        let Some(d) = NSUserDefaults::initWithSuiteName(
            NSUserDefaults::alloc(),
            Some(&NSString::from_str("app.found.Found")),
        ) else {
            return s;
        };
        let read = |key: &str| d.integerForKey(&NSString::from_str(key));
        if d.objectForKey(&NSString::from_str("viewMode")).is_some() {
            s.base.mode = read("viewMode").clamp(0, 2) as usize
        }
        s.base.sort = (
            read("sortKey").clamp(0, 4) as usize,
            read("sortDescending") == 0,
        );
        s.base.first = read("foldersMixed") == 0;
        s.base.hidden = read("showHidden") != 0;
        if read("iconSize") > 0 {
            s.base.size = read("iconSize").clamp(40, 200) as f32
        }
        s.theme = d
            .stringForKey(&NSString::from_str("theme"))
            .and_then(|s| theme::index(&s.to_string()))
            .unwrap_or(0);
        s.density = read("rowDensity").clamp(-1, 1) as i8;
        s.hide_extensions = read("hideExtensions") != 0;
        s.still = read("animationsOff") != 0;
        s.dates = read("dateStyle").clamp(0, 3) as usize;
        s.everywhere = read("viewChanges") != 0;
        s
    })
}
pub mod app_drag;
pub mod extra;
pub mod file_drag;
pub mod finder;
pub mod identity;
mod kinds;
pub mod menubar;
pub mod pacing;
mod pictures;
#[cfg_attr(feature = "snapshots", allow(dead_code))]
mod popup;
#[cfg_attr(feature = "snapshots", allow(dead_code))]
mod preview;
pub mod role;
mod services;
pub mod sound;
pub mod tags;
pub mod timing;
mod trackpad;
pub mod vector;
pub mod watch;
mod words;
pub mod writers;
pub use kinds::*;
pub use pictures::*;
pub use popup::*;
#[cfg(not(feature = "snapshots"))]
pub use preview::*;
pub use services::*;
// Pictures are drawn while someone uses the Mac: no panel may open on it.
#[cfg(feature = "snapshots")]
pub use snap::{end_preview, preview, previewing};
pub use trackpad::*;
pub use words::*;
pub type Cancellation = std::os::unix::net::UnixStream;

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn developer_builds_are_identified_by_bundle_suffix() {
        assert!(is_developer_bundle_id(Some("app.found.dev")));
        assert!(!is_developer_bundle_id(Some("app.found")));
        assert!(!is_developer_bundle_id(Some("app.found.developer")));
        assert!(!is_developer_bundle_id(None));
    }
}
