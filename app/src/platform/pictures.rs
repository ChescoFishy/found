//! Pictures from macOS as ready pixels. They are drawn once, at the size they
//! are shown, so gpui neither decodes nor scales anything while scrolling.
use super::*;
use objc2::{AnyThread, ClassType, rc::autoreleasepool};
use objc2_app_kit::{
    NSBitmapFormat, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
    NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSGraphicsContext, NSImage,
    NSImageSymbolConfiguration,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quick_look_thumbnailing::{
    QLThumbnailGenerationRequest, QLThumbnailGenerationRequestRepresentationTypes,
    QLThumbnailGenerator, QLThumbnailRepresentation,
};
use std::cell::RefCell;

/// Every screen Found is likely to be on has two pixels per point.
const SCALE: f32 = 2.;

/// A picture and the size in points it was drawn for.
#[derive(Clone)]
pub struct Picture {
    pub image: Arc<RenderImage>,
    pub width: f32,
    pub height: f32,
    /// Not see-through, so it needs an edge to stand out from the window.
    pub is_page: bool,
}
impl Picture {
    pub fn bytes(&self) -> usize {
        self.image.as_bytes(0).map_or(0, <[u8]>::len)
    }
    #[cfg(test)]
    pub fn blank(side: u32) -> Self {
        let frame = ::image::Frame::new(::image::RgbaImage::new(side, side));
        Self {
            image: Arc::new(RenderImage::new(smallvec::smallvec![frame])),
            width: side as f32,
            height: side as f32,
            is_page: false,
        }
    }
    pub fn show(&self) -> Img {
        img(self.image.clone())
            .w(px(self.width))
            .h(px(self.height))
            .flex_shrink_0()
    }
}

/// Draw into memory of our own. gpui wants blue first and colors that are not
/// multiplied by their transparency, the opposite of what AppKit produces.
/// With a tint only the shape of the picture is used, as macOS does with symbols.
fn pixels(image: &NSImage, width: f32, height: f32, tint: Option<Rgba>) -> Option<Picture> {
    let (wide, high) = (
        (width * SCALE).round().max(1.) as usize,
        (height * SCALE).round().max(1.) as usize,
    );
    // Null planes ask AppKit to own the memory; it lives as long as `rep`.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), wide as isize, high as isize, 8, 4,
            true, false, NSDeviceRGBColorSpace, NSBitmapFormat::empty(), (wide * 4) as isize, 32,
        )
    }?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    image.drawInRect_fromRect_operation_fraction(
        NSRect::new(NSPoint::ZERO, NSSize::new(wide as f64, high as f64)),
        NSRect::ZERO,
        NSCompositingOperation::Copy,
        1.,
    );
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    let data = rep.bitmapData();
    if data.is_null() {
        return None;
    }
    // The buffer has exactly the rows asked for above.
    let mut bytes = unsafe { std::slice::from_raw_parts(data, wide * high * 4) }.to_vec();
    for p in bytes.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = (u32::from(*c) * 255 / a).min(255) as u8
            }
        }
        p.swap(0, 2);
    }
    if let Some(c) = tint {
        let [b, g, r] = [c.b, c.g, c.r].map(|v| (v * 255.).round() as u8);
        for p in bytes.as_chunks_mut::<4>().0 {
            *p = [b, g, r, (f32::from(p[3]) * c.a).round() as u8]
        }
    }
    let corners = [0, wide - 1, wide * (high - 1), wide * high - 1];
    let is_page = corners.iter().all(|i| bytes[i * 4 + 3] > 250);
    let frame = ::image::Frame::new(::image::RgbaImage::from_raw(
        wide as u32,
        high as u32,
        bytes,
    )?);
    Some(Picture {
        image: Arc::new(RenderImage::new(smallvec::smallvec![frame])),
        width,
        height,
        is_page,
    })
}
fn fitted(image: &NSImage, side: f32) -> Option<Picture> {
    let size = image.size();
    if size.width <= 0. || size.height <= 0. {
        return None;
    }
    let scale = f64::from(side) / size.width.max(size.height);
    pixels(
        image,
        (size.width * scale) as f32,
        (size.height * scale) as f32,
        None,
    )
}

/// What a theme may do with the icon of a folder.
#[derive(Clone, Copy, PartialEq)]
pub enum Folder {
    Plain,
    /// The usual one with a badge, for a folder that can't be opened.
    Locked,
    /// Chosen by someone, so it stays.
    Own,
}
/// The icon Finder shows. Reads the disk: never call it on the main thread.
pub fn icon(path: &Path, side: f32) -> Option<Picture> {
    icon_of(path, side).map(|(picture, _)| picture)
}
pub fn icon_of(path: &Path, side: f32) -> Option<(Picture, Folder)> {
    autoreleasepool(|_| {
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path.to_str()?));
        let picture = fitted(&image, side)?;
        if !path.is_dir() {
            return Some((picture, Folder::Own));
        }
        // 16 by 16 pixels are enough to tell folders apart. The upper part of
        // one with a symbol or a badge on it is still that of the plain one.
        let (this, plain) = (small(&image)?, small(&*plain()?)?);
        let near = |(a, b): (&u8, &u8)| a.abs_diff(*b) <= 4;
        let folder = if !this.iter().zip(&plain).take(6 * 16 * 4).all(near) {
            Folder::Own
        } else if this != plain && !can_enter(path) {
            Folder::Locked
        } else {
            Folder::Plain
        };
        Some((picture, folder))
    })
}
/// Asks without opening the folder, which could make macOS ask you first.
fn can_enter(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes())
        .is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::R_OK | libc::X_OK) } == 0)
}
fn plain() -> Option<Retained<NSImage>> {
    // A type constant from the system, valid for the whole run.
    let folder = unsafe { objc2_uniform_type_identifiers::UTTypeFolder };
    Some(NSWorkspace::sharedWorkspace().iconForContentType(folder))
}
fn small(image: &NSImage) -> Option<Vec<u8>> {
    let picture = pixels(image, 16. / SCALE, 16. / SCALE, None)?;
    picture.image.as_bytes(0).map(<[u8]>::to_vec)
}
/// What every folder looks like until its own icon has been read.
pub fn plain_folder(side: f32) -> Option<Picture> {
    autoreleasepool(|_| fitted(&*plain()?, side))
}
/// The icon files of a type share, by the ending of the name alone.
pub fn type_icon(extension: &str, side: f32) -> Option<Picture> {
    use objc2_uniform_type_identifiers::{UTType, UTTypeData};
    autoreleasepool(|_| {
        let kind = UTType::typeWithFilenameExtension(&NSString::from_str(extension));
        let any = unsafe { UTTypeData };
        let image =
            NSWorkspace::sharedWorkspace().iconForContentType(kind.as_deref().unwrap_or(any));
        fitted(&image, side)
    })
}

/// A picture of what is inside, as Quick Look draws it, or nothing for files
/// that only have an icon. Blocks until it is there.
pub fn thumbnail(path: &Path, side: f32) -> Option<Picture> {
    use block2::RcBlock;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    autoreleasepool(|_| {
        let url = file_url(path, false)?;
        let request = unsafe {
            QLThumbnailGenerationRequest::initWithFileAtURL_size_scale_representationTypes(
                QLThumbnailGenerationRequest::alloc(),
                &url,
                NSSize::new(side.into(), side.into()),
                SCALE.into(),
                QLThumbnailGenerationRequestRepresentationTypes::Thumbnail,
            )
        };
        let done = RcBlock::new(
            move |found: *mut QLThumbnailRepresentation, _: *mut objc2_foundation::NSError| {
                // Quick Look passes either a live object or nil.
                let picture =
                    unsafe { found.as_ref() }.and_then(|r| fitted(&*unsafe { r.NSImage() }, side));
                let _ = tx.try_send(picture);
            },
        );
        unsafe {
            QLThumbnailGenerator::sharedGenerator()
                .generateBestRepresentationForRequest_completionHandler(&request, &done)
        };
        Some(())
    })?;
    // A broken plug-in must not keep this thread for good.
    rx.recv_timeout(std::time::Duration::from_secs(20))
        .ok()
        .flatten()
}

/// A system symbol in one color. Main thread; each is drawn once and kept.
pub fn symbol(name: &str, size: f32, color: Rgba) -> Option<Picture> {
    type Key = (String, u32, u32);
    thread_local! {
        static DRAWN: RefCell<HashMap<Key, Option<Picture>>> = RefCell::default();
    }
    let key = (name.to_owned(), size.to_bits(), u32::from(color));
    if let Some(known) = DRAWN.with_borrow(|all| all.get(&key).cloned()) {
        return known;
    }
    let drawn = autoreleasepool(|_| {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(name),
            None,
        )?;
        let weight = unsafe {
            // The small arrows are drawn stronger, as in the system's own lists.
            if (8.5..10.).contains(&size) {
                NSFontWeightSemibold
            } else if size < 13. {
                NSFontWeightMedium
            } else {
                NSFontWeightRegular
            }
        };
        let look =
            NSImageSymbolConfiguration::configurationWithPointSize_weight(size.into(), weight);
        let image = image.imageWithSymbolConfiguration(&look)?;
        let size = image.size();
        pixels(&image, size.width as f32, size.height as f32, Some(color))
    });
    DRAWN.with_borrow_mut(|all| all.insert(key, drawn.clone()));
    drawn
}
/// Whether macOS has a symbol of this name.
pub fn has_symbol(name: &str) -> bool {
    let _ = NSImage::class();
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
        .is_some()
}
