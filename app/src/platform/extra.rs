//! The icon at the right of the menu bar, and what Found does for other apps in
//! their Services menus. Both only pass on what somebody wants.
use super::*;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSImage, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeFileURL,
    NSSquareStatusItemLength, NSStatusBar, NSStatusItem,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSSize, NSURL};
use std::cell::RefCell;

/// What somebody chose outside of the windows of Found.
pub enum Wish {
    /// A command, by its name.
    Run(&'static str),
    Compress(Vec<PathBuf>),
    Show(Vec<PathBuf>),
}
/// The lines of the menu, with nothing where a rule goes.
const LINES: [Option<&str>; 6] = [
    Some("New Window"),
    Some("Open Finder"),
    None,
    Some("Settings…"),
    None,
    Some("Quit Found"),
];
define_class!(
    // NSObject has no rules for subclasses, and nothing here is dropped twice.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = async_channel::Sender<Wish>]
    struct Porter;
    unsafe impl NSObjectProtocol for Porter {}
    impl Porter {
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            if let Some(Some(cmd)) = LINES.get(item.tag() as usize) {
                self.wish(Wish::Run(cmd))
            }
        }
        // The names of these two are in Info.plist.
        #[unsafe(method(compressFiles:userData:error:))]
        fn compress(&self, from: &NSPasteboard, _: Option<&NSString>, _: *mut *mut NSString) {
            self.wish(Wish::Compress(files(from)))
        }
        #[unsafe(method(showFiles:userData:error:))]
        fn show(&self, from: &NSPasteboard, _: Option<&NSString>, _: *mut *mut NSString) {
            self.wish(Wish::Show(files(from)))
        }
    }
);
impl Porter {
    fn wish(&self, wish: Wish) {
        let _ = self.ivars().try_send(wish);
    }
}
fn files(from: &NSPasteboard) -> Vec<PathBuf> {
    let items = from.pasteboardItems();
    let items = items.iter().flat_map(|items| items.iter());
    items
        .filter_map(|item| {
            // SAFETY: a constant of the system.
            let address = item.stringForType(unsafe { NSPasteboardTypeFileURL })?;
            // Finder can give the number of a file instead of its path.
            let path = NSURL::URLWithString(&address)?.filePathURL()?.path()?;
            Some(PathBuf::from(path.to_string()))
        })
        .collect()
}
thread_local! {
    static PORTER: RefCell<Option<Retained<Porter>>> = const { RefCell::new(None) };
    static ITEM: RefCell<Option<Retained<NSStatusItem>>> = const { RefCell::new(None) };
}
/// Once, when Found starts.
pub fn serve(wishes: async_channel::Sender<Wish>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let porter = Porter::alloc(mtm).set_ivars(wishes);
    // SAFETY: `init` of NSObject takes nothing.
    let porter: Retained<Porter> = unsafe { msg_send![super(porter), init] };
    // SAFETY: it has the methods Info.plist says, and is kept below.
    unsafe { NSApplication::sharedApplication(mtm).setServicesProvider(Some(&porter)) }
    PORTER.set(Some(porter))
}
/// The folder of the icon in one color. macOS makes that white or black, as it
/// does with every other sign up there.
fn picture() -> Option<Retained<NSImage>> {
    const SIDE: f64 = 18.;
    let image = pictures::stencil("menu-bar", SIDE)?;
    image.setSize(NSSize::new(SIDE, SIDE));
    image.setTemplate(true);
    image.setAccessibilityDescription(Some(&NSString::from_str("Found")));
    Some(image)
}
pub fn show_item(on: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let shown = ITEM.with_borrow(Option::is_some);
    if on == shown {
        return;
    }
    let bar = NSStatusBar::systemStatusBar();
    if !on {
        if let Some(item) = ITEM.take() {
            bar.removeStatusItem(&item)
        }
        return;
    }
    let item = bar.statusItemWithLength(NSSquareStatusItemLength);
    if let Some(button) = item.button(mtm) {
        button.setImage(picture().as_deref());
        button.setToolTip(Some(&NSString::from_str("Found")));
    }
    let menu = NSMenu::new(mtm);
    for (i, line) in LINES.iter().enumerate() {
        let Some(title) = line else {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        };
        let line = NSMenuItem::new(mtm);
        line.setTitle(&NSString::from_str(&tr(title)));
        line.setTag(i as isize);
        PORTER.with_borrow(|porter| {
            // SAFETY: the target answers this and lives as long as the app.
            unsafe {
                line.setTarget(porter.as_deref().map(|p| p as &objc2::runtime::AnyObject));
                line.setAction(Some(sel!(choose:)))
            }
        });
        menu.addItem(&line)
    }
    item.setMenu(Some(&menu));
    ITEM.set(Some(item))
}
