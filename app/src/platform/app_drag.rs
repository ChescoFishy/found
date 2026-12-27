//! A single native drag from the access guide. GPUI's file drag substitutes a
//! folder image for all directories, including application bundles.
use super::*;
use objc2::{
    AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSApplication, NSCursor, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession,
    NSDraggingSource, NSEvent, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize, NSURL};

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<NSURL>]
    struct FoundAppDragView;
    unsafe impl NSObjectProtocol for FoundAppDragView {}
    unsafe impl NSDraggingSource for FoundAppDragView {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operations(
            &self, _: &NSDraggingSession, _: NSDraggingContext,
        ) -> NSDragOperation {
            NSDragOperation::Copy
        }
    }
    impl FoundAppDragView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _: Option<&NSEvent>) -> bool { true }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn can_move_window(&self) -> bool { false }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::openHandCursor());
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _: &NSEvent) {}

        #[unsafe(method(mouseDragged:))]
        fn start_drag(&self, event: &NSEvent) {
            let Some(image) = NSApplication::sharedApplication(self.mtm()).applicationIconImage() else { return };
            let item = NSDraggingItem::initWithPasteboardWriter(
                NSDraggingItem::alloc(), ProtocolObject::from_ref(&**self.ivars()));
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let frame = NSRect::new(NSPoint::new(p.x-24.,p.y-24.), NSSize::new(48.,48.));
            // NSDraggingItem accepts an NSImage as its contents.
            unsafe { item.setDraggingFrame_contents(frame, Some(&image)) }
            self.beginDraggingSessionWithItems_event_source(
                &NSArray::from_slice(&[&*item]), event, ProtocolObject::from_ref(self));
        }
    }
);

pub fn install_app_drag(view: &NSView, path: &Path) {
    let Some(url) = file_url(path, true) else {
        return;
    };
    let mut frame = view.bounds();
    frame.size.width -= 40.; // Leave the dismiss button to GPUI.
    let source = FoundAppDragView::alloc(view.mtm()).set_ivars(url);
    // NSView's designated initializer, called once on the main thread.
    let source: Retained<FoundAppDragView> =
        unsafe { msg_send![super(source), initWithFrame: frame] };
    view.addSubview(&source);
}
