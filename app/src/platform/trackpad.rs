//! What macOS knows of the fingers on a trackpad and gpui does not pass on.
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEvent, NSEventPhase, NSEventType};

/// Why something scrolls right now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scrolling {
    Fingers,
    /// By itself, after the fingers let go.
    Rolling,
    /// macOS took the gesture over, for Mission Control or another space.
    Called,
}
/// Only while a scroll is being handled. gpui says of all three "moved".
pub fn scrolling() -> Scrolling {
    let event = MainThreadMarker::new()
        .and_then(|main| NSApplication::sharedApplication(main).currentEvent())
        .filter(|e| e.r#type() == NSEventType::ScrollWheel);
    match event {
        Some(e) if !e.momentumPhase().is_empty() => Scrolling::Rolling,
        Some(e) if e.phase().contains(NSEventPhase::Cancelled) => Scrolling::Called,
        _ => Scrolling::Fingers,
    }
}
/// "Swipe between pages" in System Settings, if it is set to two fingers. With
/// three, macOS sends a swipe of its own, which gpui makes a mouse button.
pub fn swipes_between_pages() -> bool {
    NSEvent::isSwipeTrackingFromScrollEventsEnabled()
}
