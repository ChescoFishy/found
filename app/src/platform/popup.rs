//! A menu at the pointer, made by the system. macOS runs a loop of its own
//! while it is open, so it opens from the run loop, when gpui holds nothing.
use super::*;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlStateValueMixed, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSImage,
    NSMenu, NSMenuItem, NSSharingServicePicker,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSSize, NSURL};
use std::cell::{Cell, RefCell};

pub enum Mark {
    Symbol(&'static str),
    Dot(u32),
    /// The icon of an app.
    App(PathBuf),
}
/// One line of a menu. `Pick` carries what the menu answers when chosen.
pub enum Line {
    Rule,
    Pick {
        title: String,
        id: usize,
        enabled: bool,
        on: Option<bool>,
        mark: Option<Mark>,
    },
    Sub(String, Vec<Line>),
    Share(Vec<PathBuf>),
}

struct Pending {
    lines: RefCell<Vec<Line>>,
    picked: Cell<Option<usize>>,
    answer: async_channel::Sender<usize>,
}
define_class!(
    // NSObject has no rules for subclasses, and nothing here is dropped twice.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Pending]
    struct Popup;
    unsafe impl NSObjectProtocol for Popup {}
    impl Popup {
        #[unsafe(method(pick:))]
        fn pick(&self, item: &NSMenuItem) {
            self.ivars().picked.set(Some(item.tag() as usize));
        }
        #[unsafe(method(open))]
        fn open(&self) {
            let lines = self.ivars().lines.take();
            if let [Line::Share(paths)] = &lines[..] {
                return self.share(paths);
            }
            let menu = self.menu(&lines);
            menu.popUpMenuPositioningItem_atLocation_inView(None, NSEvent::mouseLocation(), None);
            if let Some(id) = self.ivars().picked.take() {
                let _ = self.ivars().answer.try_send(id);
            }
            self.ivars().answer.close();
        }
    }
);
impl Popup {
    /// Ways to share on their own come in a menu of their own making.
    fn share(&self, paths: &[PathBuf]) {
        let app = objc2_app_kit::NSApplication::sharedApplication(self.mtm());
        let Some(window) = app.keyWindow() else {
            return;
        };
        let Some(view) = window.contentView() else {
            return;
        };
        let at = view.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None);
        if let Some(picker) = picker(paths) {
            let place = objc2_foundation::NSRect::new(at, NSSize::new(1., 1.));
            picker.showRelativeToRect_ofView_preferredEdge(
                place,
                &view,
                objc2_foundation::NSRectEdge::MinY,
            );
        }
    }
    fn menu(&self, lines: &[Line]) -> Retained<NSMenu> {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        for line in lines {
            match line {
                Line::Rule => menu.addItem(&NSMenuItem::separatorItem(mtm)),
                Line::Sub(title, lines) => {
                    let item = NSMenuItem::new(mtm);
                    item.setTitle(&NSString::from_str(title));
                    item.setSubmenu(Some(&self.menu(lines)));
                    menu.addItem(&item)
                }
                Line::Share(paths) => {
                    if let Some(picker) = picker(paths) {
                        menu.addItem(&picker.standardShareMenuItem(mtm))
                    }
                }
                Line::Pick {
                    title,
                    id,
                    enabled,
                    on,
                    mark,
                } => {
                    let item = NSMenuItem::new(mtm);
                    item.setTitle(&NSString::from_str(title));
                    item.setTag(*id as isize);
                    item.setEnabled(*enabled);
                    // The menu only lives inside `open`, which this outlives.
                    unsafe {
                        item.setTarget(Some(self));
                        item.setAction(Some(sel!(pick:)));
                    }
                    item.setState(match on {
                        Some(true) => NSControlStateValueOn,
                        Some(false) => NSControlStateValueOff,
                        None => NSControlStateValueMixed,
                    });
                    if let Some(image) = mark.as_ref().and_then(picture) {
                        item.setImage(Some(&image));
                        // macOS 27 hides pictures in menus; here they are the point.
                        let visible = sel!(setPreferredImageVisibility:);
                        if item.respondsToSelector(visible) {
                            let _: () =
                                unsafe { msg_send![&*item, setPreferredImageVisibility: 1isize] };
                        }
                    }
                    menu.addItem(&item)
                }
            }
        }
        menu
    }
}
fn picture(mark: &Mark) -> Option<Retained<NSImage>> {
    let image = match mark {
        Mark::Symbol(name) => {
            return NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(name),
                None,
            );
        }
        Mark::Dot(color) => return dot(*color),
        Mark::App(path) => {
            NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path.to_str()?))
        }
    };
    image.setSize(NSSize::new(16., 16.));
    Some(image)
}
fn dot(color: u32) -> Option<Retained<NSImage>> {
    use objc2_app_kit::{NSColor, NSImageSymbolConfiguration};
    let part = |shift: u32| f64::from((color >> shift) & 255) / 255.;
    let tint = NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), 1.);
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str("circle.fill"),
        None,
    )?
    .imageWithSymbolConfiguration(
        &NSImageSymbolConfiguration::configurationWithPaletteColors(&NSArray::from_retained_slice(
            &[tint],
        )),
    )
}

/// Show a menu at the pointer. The answer comes once it closed; the channel
/// closes without one if nothing was chosen.
pub fn popup(lines: Vec<Line>) -> async_channel::Receiver<usize> {
    #[cfg(feature = "snapshots")]
    return snap::popup(lines);
    #[cfg(not(feature = "snapshots"))]
    open_popup(lines)
}
fn open_popup(lines: Vec<Line>) -> async_channel::Receiver<usize> {
    let (answer, rx) = async_channel::bounded(1);
    if let Some(mtm) = MainThreadMarker::new() {
        let this = Popup::alloc(mtm).set_ivars(Pending {
            lines: RefCell::new(lines),
            picked: Cell::new(None),
            answer,
        });
        let this: Retained<Popup> = unsafe { msg_send![super(this), init] };
        // The run loop keeps the object until it has called it.
        let _: () = unsafe {
            msg_send![&*this, performSelector: sel!(open), withObject: std::ptr::null::<NSObject>(), afterDelay: 0f64]
        };
    }
    rx
}

/// The ways macOS offers to share files.
pub fn share(files: Vec<PathBuf>) {
    popup(vec![Line::Share(files)]);
}
fn picker(paths: &[PathBuf]) -> Option<Retained<NSSharingServicePicker>> {
    use objc2::{AnyThread, runtime::AnyObject};
    let urls: Vec<Retained<AnyObject>> = paths
        .iter()
        .filter_map(|p| file_url(p, false))
        .map(|url| url.into_super().into_super())
        .collect();
    if urls.is_empty() {
        return None;
    }
    let items = NSArray::from_retained_slice(&urls);
    // Files are something every sharing service accepts.
    Some(unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items) })
}

/// Apps that can open a file, the one macOS would use first. Reads the disk.
pub fn apps_for(path: &Path) -> Vec<PathBuf> {
    objc2::rc::autoreleasepool(|_| {
        let Some(url) = file_url(path, false) else {
            return vec![];
        };
        let space = NSWorkspace::sharedWorkspace();
        in_order(
            space.URLForApplicationToOpenURL(&url),
            space.URLsForApplicationsToOpenURL(&url),
        )
    })
}
/// The same for a file that is not on the disk, by the ending of its name.
pub fn apps_for_type(extension: &str) -> Vec<PathBuf> {
    use objc2_uniform_type_identifiers::UTType;
    objc2::rc::autoreleasepool(|_| {
        let Some(kind) = UTType::typeWithFilenameExtension(&NSString::from_str(extension)) else {
            return vec![];
        };
        let space = NSWorkspace::sharedWorkspace();
        in_order(
            space.URLForApplicationToOpenContentType(&kind),
            space.URLsForApplicationsToOpenContentType(&kind),
        )
    })
}
fn in_order(first: Option<Retained<NSURL>>, all: Retained<NSArray<NSURL>>) -> Vec<PathBuf> {
    let local = |url: Retained<NSURL>| Some(PathBuf::from(url.path()?.to_string()));
    let first = first.and_then(local);
    let mut rest: Vec<_> = all
        .iter()
        .filter_map(local)
        .filter(|p| Some(p) != first.as_ref())
        .collect();
    rest.sort_by_key(|p| name(p).to_lowercase());
    first.into_iter().chain(rest).take(20).collect()
}
