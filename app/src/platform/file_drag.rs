//! Native macOS file and shelf dragging with actual system icons and drop
//! operation feedback throughout the entire drag, inside and outside Found.
use super::*;
use block2::RcBlock;
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send,
    rc::autoreleasepool,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSDragOperation, NSDraggingContext,
    NSDraggingDestination, NSDraggingFormation, NSDraggingImageComponent,
    NSDraggingImageComponentIconKey, NSDraggingInfo, NSDraggingItem, NSDraggingSession,
    NSDraggingSource, NSEvent, NSEventModifierFlags, NSEventType, NSImage, NSPasteboard,
    NSPasteboardTypeFileURL, NSPasteboardWriting, NSView, NSWindowOrderingMode, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSFileManager, NSInteger, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize,
    NSString, NSURL,
};
use objc2_uniform_type_identifiers::{UTType, UTTypeData, UTTypeFolder};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ffi::CString,
    os::unix::ffi::OsStrExt,
    ptr::NonNull,
    sync::atomic::{AtomicU64, Ordering},
};

/// Icon size in points for native file drag previews, matching `app_drag.rs`.
const ICON_SIDE: f64 = 48.0;
/// Cap how many items render preview images in a multi-selection pile so
/// dragging thousands of files starts immediately while still carrying every
/// URL on the pasteboard and showing the full macOS count badge.
const MAX_PREVIEW_ITEMS: usize = 6;

/// What a Found drop target would do if the current native file drag dropped here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropOp {
    #[default]
    None,
    Move,
    Copy,
    Generic,
}

impl DropOp {
    fn to_ns(self) -> NSDragOperation {
        match self {
            Self::None => NSDragOperation::None,
            Self::Move => NSDragOperation::Move,
            Self::Copy => NSDragOperation::Copy,
            Self::Generic => NSDragOperation::Generic,
        }
    }
}

pub type DragFiles = Arc<Vec<(PathBuf, bool)>>;

/// Active file drag currently hovering a Found window during native drag dispatch.
#[derive(Clone)]
pub enum IncomingDrag {
    Known { files: DragFiles, from_shelf: bool },
    External(Arc<Vec<PathBuf>>),
}

/// Completion notification for a native drag session started by Found.
#[derive(Clone, Copy, Debug)]
pub struct DragEnded {
    pub moved_or_deleted: bool,
}

/// Handle returned when a native drag session starts successfully.
pub struct StartedDrag {
    pub ended: async_channel::Receiver<DragEnded>,
}

struct ActiveSession {
    sequence: NSInteger,
    generation: u64,
    files: Arc<Vec<(PathBuf, bool)>>,
    from_shelf: bool,
    // Keep the Objective-C NSDraggingSource alive until AppKit finishes the session.
    _source: Retained<FoundFileDragSource>,
}

struct IncomingState {
    host: usize,
    sequence: NSInteger,
    external: Option<Arc<Vec<PathBuf>>>,
}

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static ACTIVE_SESSION: RefCell<Option<ActiveSession>> = const { RefCell::new(None) };
    static INCOMING: RefCell<Option<IncomingState>> = const { RefCell::new(None) };
    static HOVERING_NATIVE_DRAG: Cell<bool> = const { Cell::new(false) };
    static HOVERED_DROP_OP: Cell<Option<DropOp>> = const { Cell::new(None) };
    static DROP_ACCEPTED: Cell<bool> = const { Cell::new(false) };
}

struct HoverGuard;
impl HoverGuard {
    fn enter() -> Self {
        HOVERED_DROP_OP.set(None);
        HOVERING_NATIVE_DRAG.set(true);
        Self
    }
}
impl Drop for HoverGuard {
    fn drop(&mut self) {
        HOVERING_NATIVE_DRAG.set(false);
    }
}

struct SourceIvars {
    outside_mask: NSDragOperation,
    generation: u64,
    ended: async_channel::Sender<DragEnded>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = SourceIvars]
    struct FoundFileDragSource;

    unsafe impl NSObjectProtocol for FoundFileDragSource {}

    unsafe impl NSDraggingSource for FoundFileDragSource {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn source_operation_mask(
            &self,
            _: &NSDraggingSession,
            context: NSDraggingContext,
        ) -> NSDragOperation {
            match context {
                NSDraggingContext::WithinApplication => {
                    NSDragOperation::Copy
                        | NSDragOperation::Move
                        | NSDragOperation::Link
                        | NSDragOperation::Generic
                }
                _ => self.ivars().outside_mask,
            }
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn session_ended(&self, _: &NSDraggingSession, _: NSPoint, operation: NSDragOperation) {
            let _keep_alive = self.retain();
            let generation = self.ivars().generation;
            let cleared = ACTIVE_SESSION.with_borrow_mut(|slot| {
                if slot.as_ref().is_some_and(|s| s.generation == generation) {
                    slot.take();
                    true
                } else {
                    false
                }
            });
            if cleared {
                INCOMING.replace(None);
                HOVERED_DROP_OP.set(None);
            }
            let moved_or_deleted = operation.contains(NSDragOperation::Move)
                || operation.contains(NSDragOperation::Delete);
            let _ = self.ivars().ended.try_send(DragEnded { moved_or_deleted });
            self.ivars().ended.close();
        }
    }
);

define_class!(
    /// Transparent superview wrapping GPUIView inside a browser window's
    /// contentView. GPUIView remains first responder and receives all normal
    /// mouse events; this view sits on the superview chain ahead of GPUIWindow
    /// so AppKit asks it for native `NSDragOperation` cursor badges and drop
    /// acceptance while still forwarding every drop event into GPUI.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct FoundDragHostView;

    unsafe impl NSObjectProtocol for FoundDragHostView {}

    unsafe impl NSDraggingDestination for FoundDragHostView {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            let Some(window) = self.window() else {
                return NSDragOperation::None;
            };
            if !window.respondsToSelector(sel!(draggingEntered:)) {
                return NSDragOperation::None;
            }
            let host = self as *const Self as usize;
            let seq = sender.draggingSequenceNumber();
            set_incoming(host, seq, sender);
            let raw: NSDragOperation = {
                let _guard = HoverGuard::enter();
                // SAFETY: GPUIWindow implements NSDraggingDestination; verified via respondsToSelector.
                unsafe { msg_send![&*window, draggingEntered: sender] }
            };
            if raw.is_empty() {
                clear_incoming_for_host(host);
                return NSDragOperation::None;
            }
            let wanted = HOVERED_DROP_OP.get().unwrap_or(DropOp::None).to_ns();
            resolve_for_mask(wanted, sender.draggingSourceOperationMask())
        }

        #[unsafe(method(draggingUpdated:))]
        fn dragging_updated(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            let Some(window) = self.window() else {
                return NSDragOperation::None;
            };
            if !window.respondsToSelector(sel!(draggingUpdated:)) {
                return NSDragOperation::None;
            }
            let host = self as *const Self as usize;
            let seq = sender.draggingSequenceNumber();
            set_incoming(host, seq, sender);
            let raw: NSDragOperation = {
                let _guard = HoverGuard::enter();
                // SAFETY: GPUIWindow implements NSDraggingDestination; verified via respondsToSelector.
                unsafe { msg_send![&*window, draggingUpdated: sender] }
            };
            if raw.is_empty() {
                return NSDragOperation::None;
            }
            let wanted = HOVERED_DROP_OP.get().unwrap_or(DropOp::None).to_ns();
            resolve_for_mask(wanted, sender.draggingSourceOperationMask())
        }

        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, sender: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            let host = self as *const Self as usize;
            clear_incoming_for_host(host);
            HOVERED_DROP_OP.set(None);
            if let Some(window) = self.window()
                && window.respondsToSelector(sel!(draggingExited:))
            {
                // SAFETY: GPUIWindow implements draggingExited: taking nullable id<NSDraggingInfo>.
                let _: () = unsafe { msg_send![&*window, draggingExited: sender] };
            }
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare_for_drag(&self, _: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            true
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.perform_drag_inner(sender)
        }

        #[unsafe(method(concludeDragOperation:))]
        fn conclude_drag(&self, sender: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            let host = self as *const Self as usize;
            clear_incoming_for_host(host);
            HOVERED_DROP_OP.set(None);
            if let Some(window) = self.window()
                && window.respondsToSelector(sel!(concludeDragOperation:))
            {
                // SAFETY: GPUIWindow implements concludeDragOperation:.
                let _: () = unsafe { msg_send![&*window, concludeDragOperation: sender] };
            }
        }

        #[unsafe(method(wantsPeriodicDraggingUpdates))]
        fn wants_periodic_updates(&self) -> bool {
            false
        }
    }
);

impl FoundDragHostView {
    fn perform_drag_inner(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        if !window.respondsToSelector(sel!(performDragOperation:)) {
            return false;
        }
        let host = self as *const Self as usize;
        let seq = sender.draggingSequenceNumber();
        set_incoming(host, seq, sender);
        DROP_ACCEPTED.set(false);
        // SAFETY: GPUIWindow implements performDragOperation:.
        let _: bool = unsafe { msg_send![&*window, performDragOperation: sender] };
        let accepted = DROP_ACCEPTED.get();
        if !accepted {
            // AppKit won't call concludeDragOperation: when returning NO, so
            // tell GPUIWindow the drag exited to clear its external_files_dragged flag.
            clear_incoming_for_host(host);
            HOVERED_DROP_OP.set(None);
            if window.respondsToSelector(sel!(draggingExited:)) {
                let _: () = unsafe { msg_send![&*window, draggingExited: Some(sender)] };
            }
        }
        accepted
    }
}

fn is_own_sequence(seq: NSInteger) -> bool {
    ACTIVE_SESSION.with_borrow(|slot| slot.as_ref().is_some_and(|s| s.sequence == seq))
}

fn set_incoming(host: usize, seq: NSInteger, sender: &ProtocolObject<dyn NSDraggingInfo>) {
    INCOMING.with_borrow_mut(|slot| {
        if let Some(current) = slot.as_mut()
            && current.sequence == seq
        {
            current.host = host;
            return;
        }
        let external = (!is_own_sequence(seq))
            .then(|| Arc::new(read_pasteboard_paths(&sender.draggingPasteboard())));
        *slot = Some(IncomingState {
            host,
            sequence: seq,
            external,
        });
    });
}

fn clear_incoming_for_host(host: usize) {
    INCOMING.with_borrow_mut(|slot| {
        if slot.as_ref().is_some_and(|s| s.host == host) {
            slot.take();
        }
    });
}

pub(super) fn read_pasteboard_paths(pb: &NSPasteboard) -> Vec<PathBuf> {
    autoreleasepool(|_| {
        // Prefer NSFilenamesPboardType first for speed on large multi-file drags
        // and exact parity with GPUI's ExternalPaths decoding.
        let filenames_type = NSString::from_str("NSFilenamesPboardType");
        let list: Option<Retained<AnyObject>> = pb.propertyListForType(&filenames_type);
        if let Some(arr) = list
            .as_ref()
            .and_then(|list| list.downcast_ref::<NSArray<AnyObject>>())
        {
            let paths: Vec<_> = arr
                .iter()
                .filter_map(|item| {
                    Some(PathBuf::from(item.downcast_ref::<NSString>()?.to_string()))
                })
                .collect();
            if !paths.is_empty() {
                return paths;
            }
        }
        // Fallback: modern public.file-url items (including file-reference URLs).
        let Some(items) = pb.pasteboardItems() else {
            return vec![];
        };
        let mut paths = Vec::with_capacity(items.count());
        let file_url_type = unsafe { NSPasteboardTypeFileURL };
        for item in items {
            if let Some(text) = item.stringForType(file_url_type)
                && let Some(url) = NSURL::URLWithString(&text).and_then(|u| u.filePathURL())
                && let Some(path) = url.path()
            {
                paths.push(PathBuf::from(path.to_string()));
            }
        }
        paths
    })
}

/// Wrap `GPUIView` inside a transparent `FoundDragHostView` on browser windows
/// so AppKit queries Found for native drop operations and slide-back acceptance.
pub fn install_drop_host(window: &gpui::Window) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return;
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: borrowed AppKit window handle keeps GPUIView alive on the main thread.
    let gpui_view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
    let Some(ns_window) = gpui_view.window() else {
        return;
    };
    let Some(content_view) = ns_window.contentView() else {
        return;
    };
    if std::ptr::eq(gpui_view, &*content_view) {
        return;
    }
    // SAFETY: `gpui_view` is live on the main thread; `superview()` returns a retained NSView.
    let already_wrapped = unsafe { gpui_view.superview() }
        .is_some_and(|superview| superview.isKindOfClass(FoundDragHostView::class()));
    if already_wrapped {
        return;
    }
    let bounds = content_view.bounds();
    let host = FoundDragHostView::alloc(mtm).set_ivars(());
    // SAFETY: NSView designated initializer on the main thread.
    let host: Retained<FoundDragHostView> =
        unsafe { msg_send![super(host), initWithFrame: bounds] };
    host.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    host.setAutoresizesSubviews(true);
    let legacy_filenames = NSString::from_str("NSFilenamesPboardType");
    let file_url_type = unsafe { NSPasteboardTypeFileURL };
    let types = NSArray::from_slice(&[file_url_type, &*legacy_filenames]);
    host.registerForDraggedTypes(&types);
    content_view.addSubview_positioned_relativeTo(
        &host,
        NSWindowOrderingMode::Above,
        Some(gpui_view),
    );
    // Keep GPUIView retained while AppKit moves it from contentView into host.
    let gpui_retained = gpui_view.retain();
    host.addSubview(&gpui_retained);
    gpui_retained.setFrame(host.bounds());
    ns_window.makeFirstResponder(Some(&gpui_retained));
}

/// Live hardware Option key state. GPUI's FileDropEvent does not refresh window
/// modifiers while AppKit owns the drag-tracking loop.
pub fn option_down() -> bool {
    NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option)
}

/// True only during synchronous GPUI hit-test dispatch inside draggingEntered/Updated.
pub fn is_hovering_native_drag() -> bool {
    HOVERING_NATIVE_DRAG.get()
}

/// The drag currently hovering a Found window during native drag dispatch.
pub fn incoming_drag() -> Option<IncomingDrag> {
    INCOMING.with_borrow(|incoming| {
        let state = incoming.as_ref()?;
        if let Some(known) = ACTIVE_SESSION.with_borrow(|slot| {
            slot.as_ref()
                .filter(|s| s.sequence == state.sequence)
                .map(|s| IncomingDrag::Known {
                    files: s.files.clone(),
                    from_shelf: s.from_shelf,
                })
        }) {
            return Some(known);
        }
        state.external.clone().map(IncomingDrag::External)
    })
}

/// If the incoming `ExternalPaths` belongs to an active drag started by Found
/// (for example dragged out and back in, or across two Found windows), return
/// its full metadata `(files, from_shelf)`.
pub fn active_drag_for_external() -> Option<(DragFiles, bool)> {
    let seq = INCOMING.with_borrow(|incoming| incoming.as_ref().map(|s| s.sequence))?;
    ACTIVE_SESSION.with_borrow(|slot| {
        slot.as_ref()
            .filter(|s| s.sequence == seq)
            .map(|s| (s.files.clone(), s.from_shelf))
    })
}

/// Claim the native drop cursor operation for the innermost hovered target.
/// Bubble phase runs innermost-first, so the first claim wins.
pub fn claim_drop_op(op: DropOp) {
    if HOVERED_DROP_OP.get().is_none() {
        HOVERED_DROP_OP.set(Some(op));
    }
}

/// Mark the current `performDragOperation:` as accepted so AppKit does not slide
/// the drag image back to its source.
pub fn accept_drop() {
    DROP_ACCEPTED.set(true);
}

pub fn current_generation() -> u64 {
    ACTIVE_SESSION.with_borrow(|slot| slot.as_ref().map_or(0, |s| s.generation))
}

fn outside_operation_mask(
    from_shelf: bool,
    shelf_action: settings::ShelfAction,
    packed: bool,
) -> NSDragOperation {
    if packed {
        // Its path is one only Found can follow.
        NSDragOperation::None
    } else if from_shelf && shelf_action != settings::ShelfAction::Move {
        // Preserve originals when dropping a Copy/Ask shelf drag onto another app.
        NSDragOperation::Copy | NSDragOperation::Link | NSDragOperation::Generic
    } else {
        NSDragOperation::Copy
            | NSDragOperation::Move
            | NSDragOperation::Link
            | NSDragOperation::Generic
    }
}

fn resolve_for_mask(wanted: NSDragOperation, mask: NSDragOperation) -> NSDragOperation {
    if wanted.is_empty() {
        NSDragOperation::None
    } else if mask.contains(wanted) {
        wanted
    } else if mask.contains(NSDragOperation::Generic) {
        NSDragOperation::Generic
    } else if mask.contains(NSDragOperation::Copy) {
        NSDragOperation::Copy
    } else if mask.contains(NSDragOperation::Move) {
        NSDragOperation::Move
    } else if mask.contains(NSDragOperation::Link) {
        NSDragOperation::Link
    } else {
        NSDragOperation::None
    }
}

/// Choose which indices in a drag render preview images (up to `limit`), always
/// including `leader` so the grabbed item stays on top of the pile.
fn is_preview_item(index: usize, count: usize, leader: usize, limit: usize) -> bool {
    if limit == 0 || index >= count {
        return false;
    }
    if count <= limit {
        return true;
    }
    let leader = leader.min(count - 1);
    if index == leader {
        return true;
    }
    if leader < limit {
        index < limit
    } else {
        index < limit - 1
    }
}

/// Fit an icon's natural size inside a square `box_side` without stretching.
fn fitted_component_rect(image_size: NSSize, box_side: f64) -> NSRect {
    if image_size.width <= 0.0 || image_size.height <= 0.0 {
        return NSRect::new(NSPoint::ZERO, NSSize::new(box_side, box_side));
    }
    let scale = box_side / image_size.width.max(image_size.height);
    let w = image_size.width * scale;
    let h = image_size.height * scale;
    NSRect::new(
        NSPoint::new((box_side - w) * 0.5, (box_side - h) * 0.5),
        NSSize::new(w, h),
    )
}

fn ns_path_from_bytes(path: &Path) -> Option<Retained<NSString>> {
    let bytes = path.as_os_str().as_bytes();
    if let Ok(c_path) = CString::new(bytes) {
        let mgr = NSFileManager::defaultManager();
        // SAFETY: `c_path` is a valid NUL-terminated buffer of `bytes.len()` bytes.
        let s = unsafe {
            mgr.stringWithFileSystemRepresentation_length(
                NonNull::new_unchecked(c_path.as_ptr().cast_mut()),
                bytes.len(),
            )
        };
        return Some(s);
    }
    path.to_str().map(NSString::from_str)
}

fn fallback_icon(path: &Path, is_dir: bool) -> Retained<NSImage> {
    let workspace = NSWorkspace::sharedWorkspace();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let content_type = if is_dir && !found_core::name::is_package_name(&name) {
        // SAFETY: system UTType constant valid for process lifetime.
        unsafe { UTTypeFolder }.retain()
    } else {
        path.extension()
            .and_then(|e| e.to_str())
            .and_then(|ext| UTType::typeWithFilenameExtension(&NSString::from_str(ext)))
            .unwrap_or_else(|| unsafe { UTTypeData }.retain())
    };
    workspace.iconForContentType(&content_type)
}

/// Resolve the actual macOS icon for a dragged file, folder, symlink, or `.app`
/// bundle, falling back to a package-aware content type icon if gone from disk.
pub fn drag_icon(path: &Path, is_dir: bool) -> Retained<NSImage> {
    if path.symlink_metadata().is_ok()
        && let Some(ns_path) = ns_path_from_bytes(path)
    {
        return NSWorkspace::sharedWorkspace().iconForFile(&ns_path);
    }
    fallback_icon(path, is_dir)
}

fn make_file_url(path: &Path, is_dir: bool) -> Option<Retained<NSURL>> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c_path` is a valid NUL-terminated C string.
    Some(unsafe {
        NSURL::fileURLWithFileSystemRepresentation_isDirectory_relativeToURL(
            NonNull::new_unchecked(c_path.as_ptr().cast_mut()),
            is_dir,
            None,
        )
    })
}

/// Begin a native macOS `NSDraggingSession` immediately when a file or shelf
/// drag crosses the drag threshold.
pub fn start(
    window: &gpui::Window,
    files: Arc<Vec<(PathBuf, bool)>>,
    from_shelf: bool,
    shelf_action: settings::ShelfAction,
    leader: Option<&Path>,
) -> Option<StartedDrag> {
    if files.is_empty() {
        return None;
    }
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return None;
    };
    let mtm = MainThreadMarker::new()?;
    // SAFETY: borrowed AppKit handle keeps GPUIView alive on the main thread.
    let ns_view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
    let ns_window = ns_view.window()?;
    let event = NSApplication::sharedApplication(mtm).currentEvent()?;
    if !matches!(
        event.r#type(),
        NSEventType::LeftMouseDragged | NSEventType::LeftMouseDown
    ) {
        return None;
    }
    if event
        .window(mtm)
        .is_some_and(|w| !std::ptr::eq(&*w, &*ns_window))
    {
        return None;
    }

    autoreleasepool(|_| {
        let anchor = ns_view.convertPoint_fromView(event.locationInWindow(), None);
        let frame = NSRect::new(
            NSPoint::new(anchor.x - ICON_SIDE * 0.5, anchor.y - ICON_SIDE * 0.5),
            NSSize::new(ICON_SIDE, ICON_SIDE),
        );

        // Build valid (url, path, is_dir) entries first so leader index and
        // preview selection stay exact even if any path contains an interior NUL.
        let mut prepared = Vec::with_capacity(files.len());
        let mut leader_index = 0usize;
        for (path, is_dir) in files.iter() {
            let Some(url) = make_file_url(path, *is_dir) else {
                continue;
            };
            if leader.is_some_and(|l| l == path.as_path()) {
                leader_index = prepared.len();
            }
            prepared.push((url, path.clone(), *is_dir));
        }
        let count = prepared.len();
        if count == 0 {
            return None;
        }

        let mut items: Vec<Retained<NSDraggingItem>> = Vec::with_capacity(count);
        for (index, (url, path, is_dir)) in prepared.into_iter().enumerate() {
            let writer = ProtocolObject::<dyn NSPasteboardWriting>::from_ref(&*url);
            let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
            if is_preview_item(index, count, leader_index, MAX_PREVIEW_ITEMS) {
                let provider = RcBlock::new(move || {
                    // The returned array must survive until AppKit consumes it.
                    // Use the caller’s autorelease pool.
                    let icon = drag_icon(&path, is_dir);
                    let rect = fitted_component_rect(icon.size(), ICON_SIDE);
                    // SAFETY: system icon component key constant.
                    let key = unsafe { NSDraggingImageComponentIconKey };
                    let component = NSDraggingImageComponent::draggingImageComponentWithKey(key);
                    // SAFETY: NSImage is a valid dragging image component content.
                    unsafe { component.setContents(Some(&icon)) };
                    component.setFrame(rect);
                    let components = NSArray::from_slice(&[&*component]);
                    // SAFETY: `Retained::autorelease_return` returns a non-null autoreleased pointer.
                    unsafe { NonNull::new_unchecked(Retained::autorelease_return(components)) }
                });
                item.setDraggingFrame(frame);
                // SAFETY: provider block returns a valid autoreleased NSArray<NSDraggingImageComponent>.
                unsafe { item.setImageComponentsProvider(Some(&provider)) };
            } else {
                // Keep the pasteboard writer and total item count without resolving an image.
                unsafe { item.setDraggingFrame_contents(frame, None) };
            }
            items.push(item);
        }

        let generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = async_channel::bounded(1);
        let source = FoundFileDragSource::alloc(mtm).set_ivars(SourceIvars {
            outside_mask: outside_operation_mask(
                from_shelf,
                shelf_action,
                files.iter().any(|(p, _)| archive::is_inside(p)),
            ),
            generation,
            ended: tx,
        });
        // SAFETY: NSObject designated initializer on the main thread.
        let source: Retained<FoundFileDragSource> = unsafe { msg_send![super(source), init] };

        let dragging_items = NSArray::from_retained_slice(&items);
        let session = ns_view.beginDraggingSessionWithItems_event_source(
            &dragging_items,
            &event,
            ProtocolObject::from_ref(&*source),
        );
        session.setAnimatesToStartingPositionsOnCancelOrFail(true);
        if count > 1 {
            session.setDraggingFormation(NSDraggingFormation::Pile);
            session.setDraggingLeaderIndex(leader_index as NSInteger);
        }

        ACTIVE_SESSION.replace(Some(ActiveSession {
            sequence: session.draggingSequenceNumber(),
            generation,
            files,
            from_shelf,
            _source: source,
        }));

        // Stop GPUI's 16ms `synthetic_drag` loop that `GPUIView::mouseDragged:`
        // started just before invoking `on_drag`. Calling `GPUIView::mouseUp:`
        // synchronously while `event_callback` is taken increments GPUI's
        // `synthetic_drag_counter` without dispatching any GPUI mouse-up event.
        if let Some(up) = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseUp,
            event.locationInWindow(),
            NSEventModifierFlags::empty(),
            event.timestamp(),
            event.windowNumber(),
            None,
            event.eventNumber(),
            1,
            0.0,
        ) {
            ns_view.mouseUp(&up);
        }

        Some(StartedDrag { ended: rx })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_app_kit::{
        NSBitmapFormat, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
        NSGraphicsContext,
    };

    fn render_rgba(image: &NSImage, side: usize) -> Vec<u8> {
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                side as isize,
                side as isize,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                NSBitmapFormat::empty(),
                (side * 4) as isize,
                32,
            )
        }
        .unwrap();
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep).unwrap();
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        image.drawInRect_fromRect_operation_fraction(
            NSRect::new(NSPoint::ZERO, NSSize::new(side as f64, side as f64)),
            NSRect::ZERO,
            NSCompositingOperation::Copy,
            1.0,
        );
        context.flushGraphics();
        NSGraphicsContext::restoreGraphicsState_class();
        let data = rep.bitmapData();
        assert!(!data.is_null());
        unsafe { std::slice::from_raw_parts(data, side * side * 4) }.to_vec()
    }

    #[::core::prelude::v1::test]
    fn app_bundle_drag_icon_is_not_a_generic_folder() {
        autoreleasepool(|_| {
            let candidates = [
                Path::new("/System/Applications/Calculator.app"),
                Path::new("/System/Applications/TextEdit.app"),
                Path::new("/System/Applications/Notes.app"),
                Path::new("/Applications/Safari.app"),
            ];
            let app = candidates
                .into_iter()
                .find(|p| p.exists())
                .expect("at least one macOS system .app bundle exists");
            let app_icon = drag_icon(app, true);
            let folder_type = unsafe { UTTypeFolder };
            let generic_folder = NSWorkspace::sharedWorkspace().iconForContentType(folder_type);
            assert_ne!(
                render_rgba(&app_icon, 32),
                render_rgba(&generic_folder, 32),
                ".app bundle drag preview must show the app icon, not a generic folder"
            );
        });
    }

    #[::core::prelude::v1::test]
    fn missing_app_bundle_fallback_is_not_a_generic_folder() {
        autoreleasepool(|_| {
            let missing_app = Path::new("/nonexistent-found-test-dir/Fake.app");
            let missing_folder = Path::new("/nonexistent-found-test-dir/Folder");
            let app_icon = drag_icon(missing_app, true);
            let folder_icon = drag_icon(missing_folder, true);
            assert_ne!(
                render_rgba(&app_icon, 32),
                render_rgba(&folder_icon, 32),
                "missing .app fallback should resolve via UTType rather than UTTypeFolder"
            );
        });
    }

    #[::core::prelude::v1::test]
    fn preview_selection_caps_large_drags_and_keeps_leader() {
        // Small drags render every item.
        for count in 1..=6 {
            let selected: Vec<_> = (0..count)
                .filter(|&i| is_preview_item(i, count, count - 1, 6))
                .collect();
            assert_eq!(selected, (0..count).collect::<Vec<_>>());
        }
        // Large drag with leader near start.
        let selected: Vec<_> = (0..10_000)
            .filter(|&i| is_preview_item(i, 10_000, 2, 6))
            .collect();
        assert_eq!(selected, vec![0, 1, 2, 3, 4, 5]);
        // Large drag with leader far past the cap still renders the grabbed leader.
        let selected: Vec<_> = (0..10_000)
            .filter(|&i| is_preview_item(i, 10_000, 7_421, 6))
            .collect();
        assert_eq!(selected, vec![0, 1, 2, 3, 4, 7_421]);
    }

    #[::core::prelude::v1::test]
    fn fitted_component_rect_centers_without_stretching() {
        let square = fitted_component_rect(NSSize::new(512.0, 512.0), 48.0);
        assert_eq!(square, NSRect::new(NSPoint::ZERO, NSSize::new(48.0, 48.0)));

        let tall = fitted_component_rect(NSSize::new(256.0, 512.0), 48.0);
        assert_eq!(
            tall,
            NSRect::new(NSPoint::new(12.0, 0.0), NSSize::new(24.0, 48.0))
        );

        let wide = fitted_component_rect(NSSize::new(512.0, 256.0), 48.0);
        assert_eq!(
            wide,
            NSRect::new(NSPoint::new(0.0, 12.0), NSSize::new(48.0, 24.0))
        );
    }

    #[::core::prelude::v1::test]
    fn resolve_for_mask_respects_wanted_and_falls_back_gracefully() {
        let all = NSDragOperation::Copy
            | NSDragOperation::Move
            | NSDragOperation::Link
            | NSDragOperation::Generic;
        assert_eq!(
            resolve_for_mask(NSDragOperation::None, all),
            NSDragOperation::None
        );
        assert_eq!(
            resolve_for_mask(NSDragOperation::Move, all),
            NSDragOperation::Move
        );
        assert_eq!(
            resolve_for_mask(NSDragOperation::Copy, all),
            NSDragOperation::Copy
        );
        // Option-filtered mask (Copy only) over a Move target falls back cleanly.
        assert_eq!(
            resolve_for_mask(NSDragOperation::Move, NSDragOperation::Copy),
            NSDragOperation::Copy
        );
        assert_eq!(
            resolve_for_mask(NSDragOperation::Move, NSDragOperation::None),
            NSDragOperation::None
        );
    }

    #[::core::prelude::v1::test]
    fn outside_operation_mask_protects_copy_and_ask_shelf_drags() {
        let regular = outside_operation_mask(false, settings::ShelfAction::Ask, false);
        assert!(regular.contains(NSDragOperation::Move));
        assert!(regular.contains(NSDragOperation::Copy));

        let shelf_move = outside_operation_mask(true, settings::ShelfAction::Move, false);
        assert!(shelf_move.contains(NSDragOperation::Move));
        assert!(shelf_move.contains(NSDragOperation::Copy));

        for action in [settings::ShelfAction::Ask, settings::ShelfAction::Copy] {
            let mask = outside_operation_mask(true, action, false);
            assert!(!mask.contains(NSDragOperation::Move));
            assert!(mask.contains(NSDragOperation::Copy));
            assert!(outside_operation_mask(true, action, true).is_empty());
        }
    }

    #[::core::prelude::v1::test]
    fn folder_file_symlink_and_special_names_produce_valid_urls_and_icons() {
        autoreleasepool(|_| {
            let dir = std::env::temp_dir().join(format!(
                "found-drag-test-{}-café #1 100%",
                std::process::id()
            ));
            let folder = dir.join("my folder");
            let file = dir.join("note #1 100% café.txt");
            let link = dir.join("folder link");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&file, b"hello").unwrap();
            std::os::unix::fs::symlink(&folder, &link).unwrap();

            for (path, is_dir) in [(&folder, true), (&file, false), (&link, true)] {
                let url = make_file_url(path, is_dir).expect("valid file URL");
                assert_eq!(PathBuf::from(url.path().unwrap().to_string()), *path);
                assert_eq!(url.hasDirectoryPath(), is_dir);
            }

            let folder_px = render_rgba(&drag_icon(&folder, true), 32);
            let file_px = render_rgba(&drag_icon(&file, false), 32);
            let link_px = render_rgba(&drag_icon(&link, true), 32);
            let has_alpha = |px: &[u8]| px.as_chunks::<4>().0.iter().any(|c| c[3] > 0);
            assert!(has_alpha(&folder_px));
            assert!(has_alpha(&file_px));
            assert!(has_alpha(&link_px));
            assert_ne!(folder_px, file_px);

            let _ = std::fs::remove_dir_all(&dir);
        });
    }

    #[::core::prelude::v1::test]
    fn innermost_drop_target_claim_wins_during_hover_dispatch() {
        assert!(!is_hovering_native_drag());
        {
            let _guard = HoverGuard::enter();
            assert!(is_hovering_native_drag());
            // Bubble phase visits innermost element first, then outer ancestors.
            claim_drop_op(DropOp::None);
            claim_drop_op(DropOp::Move);
            assert_eq!(HOVERED_DROP_OP.get(), Some(DropOp::None));
        }
        assert!(!is_hovering_native_drag());
        {
            let _guard = HoverGuard::enter();
            claim_drop_op(DropOp::Copy);
            claim_drop_op(DropOp::Move);
            assert_eq!(HOVERED_DROP_OP.get(), Some(DropOp::Copy));
        }
        DROP_ACCEPTED.set(false);
        accept_drop();
        assert!(DROP_ACCEPTED.get());
        DROP_ACCEPTED.set(false);
    }
}
