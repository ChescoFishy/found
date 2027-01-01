//! Keep filesystem services and Cocoa objects on this side of the boundary.
use super::*;
use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSString};
pub fn import_settings() -> Settings {
    use objc2::AnyThread;
    use objc2_foundation::NSUserDefaults;
    let mut s = Settings::default();
    if std::env::var_os("FOUND_DATA").is_some() {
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
pub mod file_drag;
pub mod identity;
mod kinds;
pub mod menubar;
pub mod pacing;
mod pictures;
#[cfg_attr(feature = "snapshots", allow(dead_code))]
mod popup;
#[cfg_attr(feature = "snapshots", allow(dead_code))]
mod preview;
mod services;
pub mod sound;
#[cfg_attr(feature = "snapshots", allow(dead_code))]
pub mod status_item;
pub mod tags;
pub mod timing;
mod trackpad;
pub mod vector;
pub mod watch;
pub mod windows;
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
