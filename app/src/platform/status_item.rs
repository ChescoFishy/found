//! The icons in the menu bar of macOS, and where the panel below one goes. What
//! happens to them is told over a channel, because AppKit calls in here at times
//! when gpui is busy with something else.
use super::*;
use block2::RcBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSCellImagePosition, NSDragOperation, NSDraggingDestination,
    NSDraggingInfo, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSImage,
    NSPasteboardTypeFileURL, NSScreen, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
    NSView, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{OnceCell, RefCell};

/// How one of the icons is to be.
pub struct Item {
    /// Tells it from the others. macOS remembers its place by this.
    pub key: String,
    pub symbol: &'static str,
    /// Beside the symbol, or empty.
    pub title: String,
    pub label: String,
    pub takes_files: bool,
}
pub enum Event {
    /// `other` is the button at the right; `at` is where the pointer clicked, if any.
    Clicked {
        key: String,
        other: bool,
        at: Option<[f64; 2]>,
    },
    /// A drag with files came over an icon that takes them, or left it.
    Over {
        inside: bool,
        at: Option<[f64; 2]>,
    },
    Dropped(Vec<PathBuf>),
    /// Someone clicked in another app while the panel was open.
    Outside,
}

struct Ivars {
    key: String,
    tell: async_channel::Sender<Event>,
}
define_class!(
    /// Gets the clicks on an icon and what is dropped on it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}
    unsafe impl NSWindowDelegate for Target {}

    // The window of an icon leaves drag messages to its delegate.
    unsafe impl NSDraggingDestination for Target {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, drag: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            if file_drag::read_pasteboard_paths(&drag.draggingPasteboard()).is_empty() {
                return NSDragOperation::None;
            }
            let p = NSEvent::mouseLocation();
            self.tell(Event::Over {
                inside: true,
                at: Some([p.x, p.y]),
            });
            NSDragOperation::Copy
        }
        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            self.tell(Event::Over {
                inside: false,
                at: None,
            })
        }
        #[unsafe(method(draggingEnded:))]
        fn dragging_ended(&self, _: &ProtocolObject<dyn NSDraggingInfo>) {
            self.tell(Event::Over {
                inside: false,
                at: None,
            })
        }
        #[unsafe(method(prepareForDragOperation:))]
        fn prepare(&self, _: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            true
        }
        #[unsafe(method(performDragOperation:))]
        fn perform(&self, drag: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            let files = file_drag::read_pasteboard_paths(&drag.draggingPasteboard());
            let any = !files.is_empty();
            if any {
                self.tell(Event::Dropped(files))
            }
            any
        }
    }

    impl Target {
        #[unsafe(method(clicked:))]
        fn clicked(&self, _: Option<&AnyObject>) {
            let event = NSApplication::sharedApplication(self.mtm()).currentEvent();
            // VoiceOver presses it without a mouse.
            let mouse = event.as_ref().is_some_and(|e| {
                matches!(
                    e.r#type(),
                    NSEventType::LeftMouseDown
                        | NSEventType::RightMouseDown
                        | NSEventType::LeftMouseUp
                        | NSEventType::RightMouseUp
                )
            });
            let other = event.is_some_and(|e| {
                e.r#type() == NSEventType::RightMouseDown
                    || e.r#type() == NSEventType::LeftMouseDown
                        && e.modifierFlags().contains(NSEventModifierFlags::Control)
            });
            let at = mouse.then(NSEvent::mouseLocation).map(|p| [p.x, p.y]);
            self.tell(Event::Clicked {
                key: self.ivars().key.clone(),
                other,
                at,
            })
        }
    }
);
impl Target {
    fn tell(&self, event: Event) {
        let _ = self.ivars().tell.try_send(event);
    }
}

struct Shown {
    key: String,
    item: Retained<NSStatusItem>,
    // AppKit holds on to neither the target nor the delegate.
    _target: Retained<Target>,
    symbol: &'static str,
    title: String,
    label: String,
    takes_files: bool,
}
type Channel = (async_channel::Sender<Event>, async_channel::Receiver<Event>);
thread_local! {
    static SHOWN: RefCell<Vec<Shown>> = const { RefCell::new(vec![]) };
    static TOLD: OnceCell<Channel> = const { OnceCell::new() };
    static MONITOR: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}
fn channel() -> Channel {
    TOLD.with(|told| told.get_or_init(async_channel::unbounded).clone())
}
pub fn events() -> async_channel::Receiver<Event> {
    channel().1
}
/// Have these icons there and no others. Those that stay keep their place.
pub fn show(items: Vec<Item>) {
    // Pictures are drawn while someone uses the Mac, and tests run on it.
    if cfg!(feature = "snapshots") || cfg!(test) {
        return;
    }
    let Some(on_main) = MainThreadMarker::new() else {
        return;
    };
    SHOWN.with_borrow_mut(|shown| {
        let bar = NSStatusBar::systemStatusBar();
        shown.retain_mut(|s| {
            let stays = items.iter().any(|i| i.key == s.key);
            if !stays {
                s.detach(on_main);
                bar.removeStatusItem(&s.item)
            }
            stays
        });
        for wanted in items {
            match shown.iter_mut().find(|s| s.key == wanted.key) {
                Some(known) => known.dress(wanted, false),
                None => {
                    if let Some(mut new) = Shown::new(&wanted, &bar, on_main) {
                        new.dress(wanted, true);
                        shown.push(new)
                    }
                }
            }
        }
    })
}
impl Shown {
    fn new(wanted: &Item, bar: &NSStatusBar, on_main: MainThreadMarker) -> Option<Self> {
        let item = bar.statusItemWithLength(NSVariableStatusItemLength);
        let name = NSString::from_str(&format!("Found {}", wanted.key));
        item.setAutosaveName(Some(&name));
        let ivars = Ivars {
            key: wanted.key.clone(),
            tell: channel().0,
        };
        let target = Target::alloc(on_main).set_ivars(ivars);
        // SAFETY: the designated initializer of NSObject.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        let button = item.button(on_main)?;
        // SAFETY: the target has this method, and lives as long as the item.
        unsafe {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(clicked:)));
        }
        button.sendActionOn(NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown);
        Some(Self {
            key: wanted.key.clone(),
            item,
            _target: target,
            symbol: "",
            title: String::new(),
            label: String::new(),
            takes_files: false,
        })
    }
    /// Clear non-owning AppKit references before dropping `_target`.
    fn detach(&mut self, on_main: MainThreadMarker) {
        if let Some(button) = self.item.button(on_main) {
            if self.takes_files
                && let Some(window) = button.window()
            {
                window.unregisterDraggedTypes();
                window.setDelegate(None);
                self.takes_files = false;
            }
            // SAFETY: detaching target/action on the main thread before teardown.
            unsafe {
                button.setTarget(None);
                button.setAction(None);
            }
        }
    }
    fn dress(&mut self, wanted: Item, new: bool) {
        let Some(button) = MainThreadMarker::new().and_then(|m| self.item.button(m)) else {
            return;
        };
        if self.symbol != wanted.symbol {
            let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(wanted.symbol),
                None,
            );
            if let Some(image) = image {
                // macOS colors it for whatever is behind the menu bar.
                image.setTemplate(true);
                button.setImage(Some(&image))
            }
            self.symbol = wanted.symbol
        }
        if new || self.title != wanted.title {
            button.setTitle(&NSString::from_str(&wanted.title));
            button.setImagePosition(if wanted.title.is_empty() {
                NSCellImagePosition::ImageOnly
            } else {
                NSCellImagePosition::ImageLeading
            });
            self.title = wanted.title
        }
        if new || self.label != wanted.label {
            let label = NSString::from_str(&wanted.label);
            button.setToolTip(Some(&label));
            button.setAccessibilityLabel(Some(&label));
            self.label = wanted.label
        }
        if self.takes_files != wanted.takes_files
            && let Some(window) = button.window()
        {
            if wanted.takes_files {
                // SAFETY: a constant of AppKit.
                let kind = unsafe { NSPasteboardTypeFileURL };
                let names = NSString::from_str("NSFilenamesPboardType");
                window.registerForDraggedTypes(&NSArray::from_slice(&[kind, &*names]));
                window.setDelegate(Some(ProtocolObject::from_ref(&*self._target)))
            } else {
                window.unregisterDraggedTypes();
                window.setDelegate(None)
            }
            self.takes_files = wanted.takes_files
        }
    }
}
/// The icon the panel is open below looks pressed.
pub fn light(key: Option<&str>) {
    if cfg!(feature = "snapshots") || cfg!(test) {
        return;
    }
    let Some(on_main) = MainThreadMarker::new() else {
        return;
    };
    SHOWN.with_borrow(|shown| {
        for s in shown {
            if let Some(button) = s.item.button(on_main) {
                button.highlight(Some(&*s.key) == key)
            }
        }
    })
}
/// Hear of clicks in other apps, which the panel closes for. Without a click
/// anywhere it would stay when it has no keyboard to lose.
pub fn follow_clicks(on: bool) {
    if cfg!(feature = "snapshots") || cfg!(test) {
        return;
    }
    if MainThreadMarker::new().is_none() {
        return;
    }
    let old = MONITOR.take();
    if let Some(old) = old {
        // SAFETY: what AppKit returned for it, only once.
        unsafe { NSEvent::removeMonitor(&old) }
    }
    if !on {
        return;
    }
    let tell = channel().0;
    let block = RcBlock::new(move |_: std::ptr::NonNull<NSEvent>| {
        let _ = tell.try_send(Event::Outside);
    });
    let mask =
        NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;
    MONITOR.set(NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
        mask, &block,
    ))
}

/// An icon on a screen, and what of the screen is free. From the lower left.
pub struct Place {
    pub icon: [f64; 4],
    pub free: [f64; 4],
}
pub fn place_of(key: &str, mouse: Option<[f64; 2]>) -> Option<Place> {
    let on_main = MainThreadMarker::new()?;
    let window = SHOWN.with_borrow(|shown| {
        let item = &shown.iter().find(|s| s.key == key)?.item;
        item.button(on_main)?.window()
    })?;
    let screens: Vec<_> = NSScreen::screens(on_main)
        .iter()
        .map(|s| (four(s.frame()), four(s.visibleFrame())))
        .collect();
    where_it_is(four(window.frame()), mouse, &screens)
}
fn four(r: NSRect) -> [f64; 4] {
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
}
/// Each screen can have a menu bar, but AppKit knows an icon in one of them, or
/// in none while macOS has not placed it. Clicked in another one, it is where
/// the pointer is.
fn where_it_is(
    icon: [f64; 4],
    mouse: Option<[f64; 2]>,
    screens: &[([f64; 4], [f64; 4])],
) -> Option<Place> {
    /// More than any menu bar is high, also beside a notch.
    const TOP: f64 = 60.;
    // The screen that has this point at its top.
    let on = |[x, y]: [f64; 2]| {
        screens.iter().find(|(all, _)| {
            let top = all[1] + all[3];
            (all[0]..=all[0] + all[2]).contains(&x) && (top - TOP..=top).contains(&y)
        })
    };
    let known = on([icon[0] + icon[2] / 2., icon[1] + icon[3] / 2.]).filter(|_| icon[3] > 0.);
    let there = mouse.and_then(|at| Some((at, on(at)?)));
    // The pointer may have been anywhere when a key opened it.
    let (icon, free) = match (known, there) {
        (Some((all, free)), there) if there.is_none_or(|(_, (other, _))| other == all) => {
            (icon, free)
        }
        (_, Some((at, (all, free)))) => {
            let bar_high = (all[1] + all[3]) - (free[1] + free[3]);
            let high = bar_high.max(icon[3]).max(24.);
            let left = at[0] - icon[2] / 2.;
            ([left, all[1] + all[3] - high, icon[2], high], free)
        }
        // About where icons are, on the main screen.
        _ => {
            let (all, free) = screens.first()?;
            let right = all[0] + all[2] - 240.;
            ([right, all[1] + all[3] - 24., icon[2], 24.], free)
        }
    };
    Some(Place { icon, free: *free })
}

/// The window of the panel. As with other moves, gpui must hold nothing then.
pub struct Panel(Retained<NSWindow>, Retained<NSView>);
impl Panel {
    pub fn of(w: &Window) -> Option<Self> {
        // Offscreen there are none.
        if cfg!(feature = "snapshots") {
            return None;
        }
        let RawWindowHandle::AppKit(raw) = HasWindowHandle::window_handle(w).ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the borrowed handle keeps the view alive on the main thread.
        let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
        Some(Self(view.window()?, objc2::Message::retain(view)))
    }
    /// At this place: its left edge, its top, and its size.
    pub fn show(&self, [x, top, width, height]: [f64; 4], keyboard: bool) {
        let Self(panel, view) = self;
        // Found is usually not the app in front, and may even be hidden.
        panel.setHidesOnDeactivate(false);
        panel.setCanHide(false);
        panel.setMovable(false);
        panel.setMovableByWindowBackground(false);
        let frame = NSRect::new(NSPoint::new(x, top - height), NSSize::new(width, height));
        panel.setFrame_display(frame, false);
        view.setNeedsDisplay(true);
        if keyboard {
            panel.orderFrontRegardless();
            panel.makeKeyAndOrderFront(None)
        } else {
            panel.orderFrontRegardless()
        }
    }
    /// Another height, with the top where it is.
    pub fn fit(&self, height: f64) {
        let mut frame = self.0.frame();
        frame.origin.y += frame.size.height - height;
        frame.size.height = height;
        self.0.setFrame_display(frame, true)
    }
    pub fn hide(&self) {
        self.0.orderOut(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn an_icon_is_on_the_screen_it_was_clicked_on() {
        let left = ([0., 0., 1440., 900.], [0., 80., 1440., 795.]);
        let right = ([1440., -300., 2560., 1440.], [1440., -300., 2560., 1415.]);
        let screens = [left, right];
        let icon = [900., 876., 30., 24.];
        // Clicked where it is, or opened with a key.
        for mouse in [Some([910., 890.]), None, Some([2000., 300.])] {
            let place = where_it_is(icon, mouse, &screens).unwrap();
            assert_eq!((place.icon, place.free), (icon, left.1), "{mouse:?}");
        }
        // Clicked in the menu bar of the other one.
        let place = where_it_is(icon, Some([3000., 1130.]), &screens).unwrap();
        assert_eq!(place.icon, [2985., 1115., 30., 25.]);
        assert_eq!(place.free, right.1);
        // Clicked on a notched display whose menu bar is taller than the icon window.
        let notched = ([1440., 0., 1512., 982.], [1440., 0., 1512., 944.]);
        let place = where_it_is(icon, Some([2400., 965.]), &[left, notched]).unwrap();
        assert_eq!(place.icon, [2385., 944., 30., 38.]);
        assert_eq!(place.free, notched.1);
        // macOS found no room for it, or has not placed it yet.
        for icon in [[-5000., 0., 30., 24.], [0., 0., 30., 0.]] {
            let place = where_it_is(icon, None, &screens).unwrap();
            assert_eq!((place.icon, place.free), ([1200., 876., 30., 24.], left.1));
            let place = where_it_is(icon, Some([800., 890.]), &screens).unwrap();
            assert_eq!((place.icon, place.free), ([785., 875., 30., 25.], left.1));
        }
        assert!(where_it_is(icon, None, &[]).is_none());
    }
}
