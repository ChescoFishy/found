//! Quick Look. gpui can show one file and then takes no keys until it closes;
//! here the arrows go on to the files behind it and the preview follows them.
use super::*;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    runtime::{AnyClass, AnyObject, NSObjectProtocol},
    sel,
};
use objc2_app_kit::{NSApplication, NSEvent, NSEventType, NSResponder, NSWindow};
use objc2_foundation::{NSBundle, NSInteger, NSURL};
use std::cell::{OnceCell, RefCell};

#[derive(Default)]
struct Shown {
    files: RefCell<Vec<PathBuf>>,
    window: RefCell<Option<Retained<NSWindow>>>,
}
define_class!(
    // The panel asks the responders behind the window in front who fills it.
    // This one stands at their end, so it answers when nobody else does.
    #[unsafe(super(NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Shown]
    struct Controller;
    unsafe impl NSObjectProtocol for Controller {}
    impl Controller {
        #[unsafe(method(acceptsPreviewPanelControl:))]
        fn accepts(&self, _: &AnyObject) -> bool {
            true
        }
        #[unsafe(method(beginPreviewPanelControl:))]
        fn begin(&self, panel: &AnyObject) {
            let _: () = unsafe { msg_send![panel, setDataSource: self] };
            let _: () = unsafe { msg_send![panel, setDelegate: self] };
        }
        #[unsafe(method(endPreviewPanelControl:))]
        fn end(&self, panel: &AnyObject) {
            let none: Option<&AnyObject> = None;
            let _: () = unsafe { msg_send![panel, setDataSource: none] };
            let _: () = unsafe { msg_send![panel, setDelegate: none] };
            self.ivars().window.replace(None);
            self.ivars().files.borrow_mut().clear();
        }
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn count(&self, _: &AnyObject) -> NSInteger {
            self.ivars().files.borrow().len() as NSInteger
        }
        #[unsafe(method_id(previewPanel:previewItemAtIndex:))]
        fn item(&self, _: &AnyObject, index: NSInteger) -> Option<Retained<NSURL>> {
            let files = self.ivars().files.borrow();
            let file = files.get(index as usize);
            file.and_then(|file| file_url(file, false))
        }
        #[unsafe(method(previewPanel:handleEvent:))]
        fn handle(&self, _: &AnyObject, event: &NSEvent) -> bool {
            let arrow = event.r#type() == NSEventType::KeyDown
                && matches!(event.keyCode(), 123..=126)
                // With several files, the sides go through them in the panel.
                && (self.ivars().files.borrow().len() < 2 || event.keyCode() > 124);
            let window = self.ivars().window.borrow().clone();
            if arrow
                && let Some(view) = window
                    .filter(|w| w.isVisible())
                    .and_then(|w| w.firstResponder())
            {
                view.keyDown(event);
            }
            arrow
        }
        #[unsafe(method(open))]
        fn open(&self) {
            let mtm = self.mtm();
            let Some(window) = NSApplication::sharedApplication(mtm).keyWindow() else {
                return;
            };
            // Attach at the end of the window's responder chain without clobbering
            // any existing responders ahead of us.
            let mut tail: Retained<NSResponder> = window.clone().into_super();
            let mut present = false;
            while let Some(next) = unsafe { tail.nextResponder() } {
                if std::ptr::eq(&*next, &**self) {
                    present = true;
                    break;
                }
                tail = next;
            }
            if !present {
                // One object for the whole run, so it never dangles.
                unsafe { tail.setNextResponder(Some(self)) }
            }
            self.ivars().window.replace(Some(window));
            if let Some(panel) = panel() {
                let _: () = unsafe { msg_send![&*panel, updateController] };
                let none: Option<&AnyObject> = None;
                let _: () = unsafe { msg_send![&*panel, makeKeyAndOrderFront: none] };
                let _: () = unsafe { msg_send![&*panel, reloadData] };
            }
        }
    }
);
fn controller() -> Option<Retained<Controller>> {
    thread_local! {
        static ONE: OnceCell<Retained<Controller>> = const { OnceCell::new() };
    }
    let mtm = MainThreadMarker::new()?;
    Some(ONE.with(|one| {
        one.get_or_init(|| {
            let this = Controller::alloc(mtm).set_ivars(Shown::default());
            unsafe { msg_send![super(this), init] }
        })
        .clone()
    }))
}
/// The one panel of the app. Quick Look's window is not loaded until needed.
fn panel() -> Option<Retained<AnyObject>> {
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(
        "/System/Library/Frameworks/QuickLookUI.framework",
    ))?;
    let class = bundle.classNamed(&NSString::from_str("QLPreviewPanel"))?;
    unsafe { msg_send![class, sharedPreviewPanel] }
}
fn open_panel() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"QLPreviewPanel")?;
    let exists: bool = unsafe { msg_send![class, sharedPreviewPanelExists] };
    let panel = exists.then(panel).flatten()?;
    let visible: bool = unsafe { msg_send![&*panel, isVisible] };
    visible.then_some(panel)
}
pub fn previewing() -> bool {
    open_panel().is_some()
}
pub fn end_preview() {
    if let Some(panel) = open_panel() {
        let _: () = unsafe { msg_send![&*panel, close] };
    }
}
/// Open Quick Look for these files, or show them in it if it is open.
pub fn preview(files: Vec<PathBuf>) {
    let Some(controller) = controller() else {
        return;
    };
    controller.ivars().files.replace(files);
    if let Some(panel) = open_panel() {
        let _: () = unsafe { msg_send![&*panel, reloadData] };
    } else {
        // Opening runs a loop of its own: only once gpui holds nothing.
        let _: () = unsafe {
            msg_send![&*controller, performSelector: sel!(open), withObject: std::ptr::null::<AnyObject>(), afterDelay: 0f64]
        };
    }
}
