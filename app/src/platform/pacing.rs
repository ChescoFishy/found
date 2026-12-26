//! How a window gets its frames onto the screen. Metal lends a window three
//! buffers and takes each back only when the display has moved on. gpui asks
//! for one on the main thread, so with keys or a trackpad faster than the
//! display that thread stood still, at times for a tenth of a second.
//! Without that tie to the display buffers come back at once. gpui draws at
//! most once per refresh all the same, and macOS still puts whole frames
//! together with the other windows. Only in full screen may a window go to the
//! display directly, where half a frame could show: there the tie stays.
use super::*;
use objc2::{MainThreadMarker, class, msg_send, runtime::AnyObject};
use objc2_app_kit::{NSApplication, NSView, NSWindowStyleMask};

fn tie(view: &NSView, tied: bool) {
    // SAFETY: a view may have no layer; only one of Metal's gets the message.
    unsafe {
        let layer: Option<Retained<AnyObject>> = msg_send![view, layer];
        if let Some(layer) = layer
            && msg_send![&*layer, isKindOfClass: class!(CAMetalLayer)]
        {
            let _: () = msg_send![&*layer, setDisplaySyncEnabled: tied];
        }
    }
    for inside in view.subviews() {
        tie(&inside, tied)
    }
}
/// Called when a window is new, and when one enters or leaves full screen.
pub fn set() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(main).windows() {
        let full = window.styleMask().contains(NSWindowStyleMask::FullScreen);
        if let Some(view) = window.contentView() {
            tie(&view, full)
        }
    }
}
