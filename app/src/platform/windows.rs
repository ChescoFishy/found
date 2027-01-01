//! Where windows are on the desk, across all screens. macOS counts from the
//! lower left there, and gpui knows only the screen a window is on.
use super::*;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSScreen, NSView, NSWindow};
use objc2_foundation::NSPoint;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

fn native(w: &Window) -> Option<Retained<NSWindow>> {
    // Offscreen there are none.
    if cfg!(feature = "snapshots") {
        return None;
    }
    let RawWindowHandle::AppKit(raw) = HasWindowHandle::window_handle(w).ok()?.as_raw() else {
        return None;
    };
    // SAFETY: the borrowed handle keeps the view alive on the main thread.
    unsafe { raw.ns_view.cast::<NSView>().as_ref() }.window()
}
/// What macOS calls a window.
pub fn number(w: &Window) -> Option<isize> {
    Some(native(w)?.windowNumber())
}
/// The window the pointer is over, of any app, looking through `above`.
pub fn under_pointer(above: Option<isize>) -> Option<isize> {
    let on_main = MainThreadMarker::new()?;
    let at = NSEvent::mouseLocation();
    let above = above.unwrap_or(0);
    Some(NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(at, above, on_main))
}
/// The pointer as this window counts, even outside of it.
pub fn pointer(w: &Window) -> Option<Point<Pixels>> {
    let frame = native(w)?.frame();
    let at = NSEvent::mouseLocation();
    let top = frame.origin.y + frame.size.height;
    Some(point(px((at.x - frame.origin.x) as f32), px((top - at.y) as f32)))
}
/// A window to be moved while gpui does nothing else with it: it is told of the
/// move at once, and would not hear of it in the middle of something.
pub struct Held(Retained<NSWindow>);
impl Held {
    pub fn of(w: &Window) -> Option<Self> {
        native(w).map(Self)
    }
    /// So that the pointer has hold of it at `grip`, but not with its top
    /// behind the menu bar.
    pub fn put_under_pointer(&self, grip: Point<Pixels>) {
        let Some(on_main) = MainThreadMarker::new() else {
            return;
        };
        let at = NSEvent::mouseLocation();
        let most = NSScreen::screens(on_main).iter().find_map(|screen| {
            let all = screen.frame();
            let inside = (all.origin.x..=all.origin.x + all.size.width).contains(&at.x)
                && (all.origin.y..=all.origin.y + all.size.height).contains(&at.y);
            let free = screen.visibleFrame();
            inside.then_some(free.origin.y + free.size.height)
        });
        let [x, y] = [grip.x, grip.y].map(|n| f64::from(f32::from(n)));
        let top = (at.y + y).min(most.unwrap_or(f64::MAX));
        self.0.setFrameTopLeftPoint(NSPoint::new(at.x - x, top));
    }
}
pub fn put_under_pointer(w: &Window, grip: Point<Pixels>) {
    if let Some(window) = Held::of(w) {
        window.put_under_pointer(grip)
    }
}
/// Only to be looked at: clicks and drops go to what is behind it, and it draws
/// its own shadow.
pub fn only_a_picture(w: &Window) {
    if let Some(window) = native(w) {
        window.setIgnoresMouseEvents(true);
        window.setHasShadow(false);
    }
}
pub fn set_opacity(w: &Window, opacity: f32) {
    if let Some(window) = native(w) {
        window.setAlphaValue(f64::from(opacity));
    }
}
