//! Pictures from macOS as ready pixels. They are drawn once, at the size they
//! are shown, so gpui neither decodes nor scales anything while scrolling.
use super::*;
use objc2::{AnyThread, ClassType, rc::autoreleasepool};
use objc2_app_kit::{
    NSBitmapFormat, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
    NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSGraphicsContext, NSImage,
    NSImageSymbolConfiguration,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSURL};
use objc2_quick_look_thumbnailing::{
    QLThumbnailGenerationRequest, QLThumbnailGenerationRequestRepresentationTypes,
    QLThumbnailGenerator, QLThumbnailRepresentation,
};
use std::cell::RefCell;

/// Every screen Found is likely to be on has two pixels per point.
const SCALE: f32 = 2.;
/// The side of a sign of ours for each point of a symbol. It has some empty
/// space around it, and its lines are then about as thick as those of macOS.
const SIGN: f32 = 1.2;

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
    /// A page with nothing on it. A picture of one color is not that, and the
    /// edge may be drawn.
    pub fn is_empty(&self) -> bool {
        let bytes = self.image.as_bytes(0).unwrap_or_default();
        is_blank(bytes, self.image.size(0).width.0 as usize)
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
    pub fn show(&self) -> Canvas<()> {
        paint(self.image.clone())
            .w(px(self.width))
            .h(px(self.height))
            .flex_shrink_0()
    }
    pub fn show_round(&self, side: f32) -> Canvas<()> {
        let image = self.image.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, w, _| {
                if image.frame_count() == 0 {
                    return;
                }
                let new_bounds = ObjectFit::Cover.get_bounds(bounds, image.size(0));
                let radius = px(side / 2.);
                let _ = w.paint_image(
                    bounds,
                    new_bounds,
                    Corners::all(radius),
                    image,
                    0,
                    false,
                );
            },
        )
        .w(px(side))
        .h(px(side))
        .flex_shrink_0()
    }
}

/// Draw ready pixels directly through `Window::paint_image` without pulling in
/// gpui's `img()` loader (which links every image format decoder and `resvg`).
pub fn paint(image: Arc<RenderImage>) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, w, _| {
            if image.frame_count() == 0 {
                return;
            }
            let new_bounds = ObjectFit::Contain.get_bounds(bounds, image.size(0));
            let _ = w.paint_image(bounds, new_bounds, Corners::default(), image, 0, false);
        },
    )
}

/// White or clear, as far as anybody can tell, but for two dots at the edge.
fn is_blank(bytes: &[u8], wide: usize) -> bool {
    let rows = bytes.chunks_exact((wide * 4).max(4));
    let high = rows.len();
    rows.skip(2).take(high.saturating_sub(4)).all(|row| {
        let dots = row.as_chunks::<4>().0;
        dots.iter()
            .skip(2)
            .take(dots.len().saturating_sub(4))
            .all(|[b, g, r, a]| *a < 8 || *b.min(g).min(r) > 245)
    })
}

/// Precomputed 16.16 fixed-point reciprocals for exact alpha unpremultiplication:
/// `(c * UNPREMUL[a]) >> 16 == (c * 255 / a).min(255)` for all `c in 0..=255, a in 1..=254`.
const UNPREMUL: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut a = 1u32;
    while a < 256 {
        t[a as usize] = (255u32 * 65536).div_ceil(a);
        a += 1;
    }
    t
};

#[inline]
fn unpremul(c: u8, a: u8) -> u8 {
    ((u32::from(c) * UNPREMUL[a as usize]) >> 16).min(255) as u8
}

/// Draw into raw RGBA bitmap memory (premultiplied, AppKit order).
fn render_bitmap(image: &NSImage, wide: usize, high: usize) -> Option<Vec<u8>> {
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
    Some(unsafe { std::slice::from_raw_parts(data, wide * high * 4) }.to_vec())
}

/// Gives a shape one color, which replaces any that it has.
fn dye(bytes: &mut [u8], c: Rgba) {
    // No need to undo the multiplication or to swap what is thrown away.
    let [b, g, r] = [c.b, c.g, c.r].map(|v| (v * 255.).round() as u8);
    if c.a >= 0.999 {
        for p in bytes.as_chunks_mut::<4>().0 {
            *p = [b, g, r, p[3]];
        }
    } else {
        for p in bytes.as_chunks_mut::<4>().0 {
            *p = [b, g, r, (f32::from(p[3]) * c.a).round() as u8];
        }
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
    let mut bytes = render_bitmap(image, wide, high)?;
    if let Some(c) = tint {
        dye(&mut bytes, c)
    } else {
        for p in bytes.as_chunks_mut::<4>().0 {
            let a = p[3];
            if a > 0 && a < 255 {
                let r = unpremul(p[0], a);
                let g = unpremul(p[1], a);
                let b = unpremul(p[2], a);
                p[0] = b;
                p[1] = g;
                p[2] = r;
            } else {
                p.swap(0, 2);
            }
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
pub fn application_icon(side: f32) -> Option<Picture> {
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new()?);
    fitted(&*app.applicationIconImage()?, side)
}

fn fitted(image: &NSImage, side: f32) -> Option<Picture> {
    let size = image.size();
    if !size.width.is_finite() || !size.height.is_finite() || size.width <= 0. || size.height <= 0.
    {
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

/// Reads a regular non-symlink file up to `limit` bytes without following links
/// or blocking on special files.
fn read_regular_capped(path: &Path, limit: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;

    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

/// Parse an SVG length attribute in user units (`"64"`, `"64px"`).
fn svg_length(raw: &str) -> Option<f32> {
    let s = raw.trim();
    let num = s.strip_suffix("px").unwrap_or(s);
    num.parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.)
}

/// Reject obviously extreme SVG aspect ratios before rasterizing so a tiny file
/// like `viewBox="0 0 1 10000"` cannot allocate a giant bitmap first.
fn svg_ratio_ok(root: roxmltree::Node<'_, '_>) -> bool {
    if let Some(vb) = root.attribute("viewBox") {
        let mut nums = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok());
        if let (Some(_), Some(_), Some(w), Some(h)) =
            (nums.next(), nums.next(), nums.next(), nums.next())
        {
            return w.is_finite()
                && h.is_finite()
                && w > 0.
                && h > 0.
                && h <= w * 2.
                && w <= h * 20.;
        }
    }
    if let (Some(w), Some(h)) = (
        root.attribute("width").and_then(svg_length),
        root.attribute("height").and_then(svg_length),
    ) {
        return h <= w * 2. && w <= h * 20.;
    }
    true
}

/// macOS puts the letters in a drawing where they don't belong. Only for a
/// small one with letters, and with nothing in it that is somewhere else.
fn lettered(path: &Path, side: f32, svg: &SvgRenderer) -> Option<Picture> {
    let bytes = read_regular_capped(path, 64 << 10)?;
    let text = String::from_utf8(bytes).ok()?;
    if ["<!ENTITY", "url(\"", "url('"]
        .iter()
        .any(|part| text.contains(part))
    {
        return None;
    }
    // By their real names, as a tag can have any prefix. What draws it would
    // open the files that these name or run expensive raster filters.
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let parts = roxmltree::Document::parse_with_options(&text, options).ok()?;
    let has = |names: &[&str]| {
        parts
            .descendants()
            .any(|n| names.contains(&n.tag_name().name()))
    };
    if !has(&["text"])
        || has(&["image", "feImage", "use", "filter", "mask", "pattern"])
        || !svg_ratio_ok(parts.root_element())
    {
        return None;
    }
    let drawing = svg.parse_svg(text.as_bytes()).ok()?;
    let most = DevicePixels((side * SCALE).round() as i32);
    let image = svg.render_parsed(&drawing, SvgSize::Size(size(most, most))).ok()?;
    let pixels = image.size(0);
    let points = |n: DevicePixels| i32::from(n) as f32 / SCALE;
    let (width, height) = (points(pixels.width), points(pixels.height));
    // One that is much higher than wide would not fit.
    (width > 0. && height > 0. && height <= side + 1.).then_some(Picture {
        image,
        width,
        height,
        is_page: false,
    })
}

/// Validate all frame dimensions inside already-loaded image bytes using a
/// single `CGImageSource` so the validated bytes are the exact bytes decoded.
fn all_frames_modest(bytes: &[u8]) -> bool {
    use core_foundation::{
        base::{CFType, CFTypeRef, TCFType},
        data::{CFData, CFDataRef},
        dictionary::{CFDictionary, CFDictionaryRef},
        number::CFNumber,
        string::CFString,
    };
    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" {
        fn CGImageSourceCreateWithData(data: CFDataRef, options: CFDictionaryRef) -> CFTypeRef;
        fn CGImageSourceGetCount(source: CFTypeRef) -> usize;
        fn CGImageSourceCopyPropertiesAtIndex(
            source: CFTypeRef,
            index: usize,
            options: CFDictionaryRef,
        ) -> CFDictionaryRef;
    }
    let data = CFData::from_buffer(bytes);
    // SAFETY: Create/Copy follow the CF create rule and are wrapped immediately.
    unsafe {
        let source = CGImageSourceCreateWithData(data.as_concrete_TypeRef(), std::ptr::null());
        if source.is_null() {
            return false;
        }
        let source = CFType::wrap_under_create_rule(source);
        let count = CGImageSourceGetCount(source.as_CFTypeRef());
        if !(1..=64).contains(&count) {
            return false;
        }
        for index in 0..count {
            let facts =
                CGImageSourceCopyPropertiesAtIndex(source.as_CFTypeRef(), index, std::ptr::null());
            if facts.is_null() {
                return false;
            }
            let facts: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_create_rule(facts);
            let number = |key: &'static str| {
                facts
                    .find(CFString::from_static_string(key))?
                    .downcast::<CFNumber>()?
                    .to_i64()
            };
            let (Some(w), Some(h)) = (number("PixelWidth"), number("PixelHeight")) else {
                return false;
            };
            if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
                return false;
            }
        }
        true
    }
}

/// What is in the file of a picture, drawn as it is. Reads the disk.
pub fn image(path: &Path, side: f32, letters: &SvgRenderer) -> Option<Picture> {
    let drawn = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    if drawn {
        return lettered(path, side, letters).or_else(|| thumbnail(path, side));
    }
    // A small file can hold a picture that takes gigabytes to draw. An icon is
    // often several, and NSImage may take any of them. Read once without
    // following symlinks so validation and decoding see the exact same bytes.
    let bytes = read_regular_capped(path, 12 << 20)?;
    if !all_frames_modest(&bytes) {
        return None;
    }
    autoreleasepool(|_| {
        let data = objc2_foundation::NSData::with_bytes(&bytes);
        let image = NSImage::initWithData(NSImage::alloc(), &data)?;
        let picture = fitted(&image, side)?;
        (!picture.is_empty()).then_some(picture)
    })
}

/// Decodes an in-memory avatar image (PNG, JPEG, WebP, etc.) into a square `Picture`.
pub fn avatar(bytes: &[u8], side: f32) -> Option<Picture> {
    if bytes.is_empty() || bytes.len() > 2 << 20 || !all_frames_modest(bytes) {
        return None;
    }
    autoreleasepool(|_| {
        let data = objc2_foundation::NSData::with_bytes(bytes);
        let image = NSImage::initWithData(NSImage::alloc(), &data)?;
        let size = image.size();
        if !size.width.is_finite()
            || !size.height.is_finite()
            || size.width <= 0.
            || size.height <= 0.
        {
            return None;
        }
        pixels(&image, side, side, None)
    })
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn huge_pictures_are_no_icons() {
    let svg = SvgRenderer::new(Arc::new(()));
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/AppIcon.icns");
    assert!(image(&icon, 16., &svg).is_some());
    // Only the header of a PNG, which says that it is 60000 wide and high.
    let file = std::env::temp_dir().join(format!("found huge {}.png", std::process::id()));
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(60000u32.to_be_bytes());
    png.extend(60000u32.to_be_bytes());
    png.extend([1, 0, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&file, png).unwrap();
    assert!(image(&file, 16., &svg).is_none());
    // The same in an icon of two, the first of which is as it should be, and
    // with a name that says it is a drawing.
    let png = std::fs::read(&file).unwrap();
    let mut ico = vec![0, 0, 1, 0, 2, 0];
    for (size, at) in [(40u32 + 8, 38u32), (png.len() as u32, 86)] {
        ico.extend([1, 1, 0, 0, 1, 0, 32, 0]);
        ico.extend(size.to_le_bytes());
        ico.extend(at.to_le_bytes())
    }
    ico.extend(40u32.to_le_bytes());
    ico.extend(1u32.to_le_bytes());
    ico.extend(2u32.to_le_bytes());
    ico.extend([1, 0, 32, 0]);
    ico.extend([0; 24]);
    ico.extend([9, 9, 9, 255, 0, 0, 0, 0]);
    ico.extend(png);
    let icon = file.with_extension("ico");
    std::fs::write(&icon, ico).unwrap();
    assert!(image(&icon, 16., &svg).is_none());
    let named = file.with_extension("svg");
    std::fs::rename(&file, &named).unwrap();
    assert!(image(&named, 16., &svg).is_none());
    // Letters are in the middle, and only drawings without files in them count.
    let text = |more: &str| {
        let text = "<text x=\"8\" y=\"8\" dy=\"0.35em\" text-anchor=\"middle\" font-size=\"9\">M</text>";
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\">{text}{more}</svg>")
    };
    std::fs::write(&named, text("")).unwrap();
    let drawn = lettered(&named, 16., &svg).unwrap();
    let bytes = drawn.image.as_bytes(0).unwrap();
    let rows = bytes.chunks(bytes.len() / 32).enumerate();
    let inked = rows.filter(|(_, row)| row.chunks(4).any(|p| p[3] > 100)).map(|(n, _)| n);
    let inked: Vec<_> = inked.collect();
    assert!((14..=18).contains(&((inked[0] + inked[inked.len() - 1]) / 2)));
    let space = "xmlns:s=\"http://www.w3.org/2000/svg\" href=\"/tmp/a.png\"";
    for part in ["image", "feImage", "use", "s:image", "s:feImage", "s:use"] {
        let inside = format!("<filter id=\"f\"><{part} {space}/></filter>");
        for more in [format!("<{part} {space}/>"), inside] {
            std::fs::write(&named, text(&more)).unwrap();
            assert!(lettered(&named, 16., &svg).is_none(), "{more}");
        }
    }
    // Reject expensive SVG filter/mask/pattern tags and extreme aspect ratios.
    std::fs::write(&named, text("<filter id=\"b\"><feGaussianBlur stdDeviation=\"500\"/></filter>")).unwrap();
    assert!(lettered(&named, 16., &svg).is_none());
    std::fs::write(
        &named,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 10000\"><text>x</text></svg>",
    )
    .unwrap();
    assert!(lettered(&named, 16., &svg).is_none());
    // Reject symlinks in both lettered() and image().
    std::fs::write(&named, text("")).unwrap();
    let link = file.with_extension("link.svg");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&named, &link).unwrap();
    assert!(lettered(&link, 16., &svg).is_none());
    let _ = std::fs::remove_file(&link);
    std::fs::remove_file(icon).unwrap();
    std::fs::remove_file(named).unwrap();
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
        if !path.is_dir() {
            return Some((fitted(&image, side)?, Folder::Own));
        }
        let picture = finder_folder(path, side).or_else(|| fitted(&image, side))?;
        // 16 by 16 pixels are enough to tell folders apart. The upper part of
        // one with a symbol or a badge on it is still that of the plain one.
        let this = small(&image)?;
        let plain = plain_small()?;
        let near = |(a, b): (&u8, &u8)| a.abs_diff(*b) <= 4;
        let folder = if !this.iter().zip(plain).take(6 * 16 * 4).all(near) {
            Folder::Own
        } else if this.as_slice() != plain && !can_enter(path) {
            Folder::Locked
        } else {
            Folder::Plain
        };
        Some((picture, folder))
    })
}
/// A folder as Finder draws it: with paper in it unless it is empty, and in the
/// color of its tag. NSWorkspace only knows the empty blue one. Nothing for
/// links and packages, which it does know.
fn finder_folder(path: &Path, side: f32) -> Option<Picture> {
    let real = path.symlink_metadata().is_ok_and(|m| m.is_dir());
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if !real || found_core::name::is_package_name(&name) || !is_allowed(path) {
        return None;
    }
    let kinds = QLThumbnailGenerationRequestRepresentationTypes::Icon;
    // Only as a directory does it keep the symbol of Downloads and the like.
    quick_look(&*file_url(path, true)?, side, kinds, 5)
}
/// Whether macOS lets Found look inside. This never makes it ask you, which
/// drawing an icon must not do; Quick Look would.
pub fn is_allowed(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn sandbox_check(
            process: libc::pid_t,
            action: *const libc::c_char,
            filter: libc::c_int,
            ...
        ) -> libc::c_int;
    }
    /// The filter is a path, and a refusal is not written to the system's log.
    const PATH_QUIETLY: libc::c_int = 1 | 0x4000_0000;
    std::ffi::CString::new(path.as_os_str().as_bytes()).is_ok_and(|p| {
        let action = c"file-read-data".as_ptr();
        unsafe { sandbox_check(libc::getpid(), action, PATH_QUIETLY, p.as_ptr()) == 0 }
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
    render_bitmap(image, 16, 16)
}
fn plain_small() -> Option<&'static [u8]> {
    static PLAIN: std::sync::LazyLock<Option<Vec<u8>>> =
        std::sync::LazyLock::new(|| autoreleasepool(|_| small(&*plain()?)));
    PLAIN.as_deref()
}
/// What every folder looks like until its own icon has been read. Most are not
/// empty, so it is that of one every Mac has with something in it.
pub fn plain_folder(side: f32) -> Option<Picture> {
    autoreleasepool(|_| {
        finder_folder(Path::new("/usr/share"), side).or_else(|| fitted(&*plain()?, side))
    })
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
    let kinds = QLThumbnailGenerationRequestRepresentationTypes::Thumbnail;
    let page = autoreleasepool(|_| quick_look(&*file_url(path, false)?, side, kinds, 20))?;
    // Its icon says more than an empty page.
    (!page.is_empty()).then_some(page)
}
fn quick_look(
    url: &NSURL,
    side: f32,
    kinds: QLThumbnailGenerationRequestRepresentationTypes,
    seconds: u64,
) -> Option<Picture> {
    use block2::RcBlock;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let request = unsafe {
        QLThumbnailGenerationRequest::initWithFileAtURL_size_scale_representationTypes(
            QLThumbnailGenerationRequest::alloc(),
            url,
            NSSize::new(side.into(), side.into()),
            SCALE.into(),
            kinds,
        )
    };
    let done = RcBlock::new(
        move |found: *mut QLThumbnailRepresentation, _: *mut objc2_foundation::NSError| {
            let picture = autoreleasepool(|_| {
                // Quick Look passes either a live object or nil.
                unsafe { found.as_ref() }.and_then(|r| fitted(&*unsafe { r.NSImage() }, side))
            });
            let _ = tx.try_send(picture);
        },
    );
    unsafe {
        QLThumbnailGenerator::sharedGenerator()
            .generateBestRepresentationForRequest_completionHandler(&request, &done)
    };
    // A broken plug-in must not keep this thread for good.
    match rx.recv_timeout(std::time::Duration::from_secs(seconds)) {
        Ok(picture) => picture,
        Err(_) => {
            unsafe { QLThumbnailGenerator::sharedGenerator().cancelRequest(&request) };
            None
        }
    }
}

/// How many pixels a picture has, upright. Only the beginning of the file is
/// read, and nothing is said about files that are no picture.
pub fn dimensions(path: &Path) -> Option<[i64; 2]> {
    dimensions_of(path, 0)
}
fn dimensions_of(path: &Path, index: usize) -> Option<[i64; 2]> {
    use core_foundation::{
        base::{CFType, CFTypeRef, TCFType},
        dictionary::{CFDictionary, CFDictionaryRef},
        number::CFNumber,
        string::CFString,
        url::{CFURL, CFURLRef},
    };
    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" {
        fn CGImageSourceCreateWithURL(url: CFURLRef, options: CFDictionaryRef) -> CFTypeRef;
        fn CGImageSourceCopyPropertiesAtIndex(
            source: CFTypeRef,
            index: usize,
            options: CFDictionaryRef,
        ) -> CFDictionaryRef;
    }
    let url = CFURL::from_path(path, false)?;
    // SAFETY: both follow the create rule, so what they give is owned here.
    let facts: CFDictionary<CFString, CFType> = unsafe {
        let source = CGImageSourceCreateWithURL(url.as_concrete_TypeRef(), std::ptr::null());
        if source.is_null() {
            return None;
        }
        let source = CFType::wrap_under_create_rule(source);
        let facts = CGImageSourceCopyPropertiesAtIndex(source.as_CFTypeRef(), index, std::ptr::null());
        if facts.is_null() {
            return None;
        }
        CFDictionary::wrap_under_create_rule(facts)
    };
    let number = |key: &'static str| {
        facts
            .find(CFString::from_static_string(key))?
            .downcast::<CFNumber>()?
            .to_i64()
    };
    let (wide, high) = (number("PixelWidth")?, number("PixelHeight")?);
    // From the fifth on, the camera was held on its side.
    let turned = number("Orientation").is_some_and(|way| way >= 5);
    Some(if turned { [high, wide] } else { [wide, high] })
}

/// One of our own signs, as large and as strong as a symbol of that size.
fn sign(name: &str, size: f32, color: Rgba) -> Option<Picture> {
    let data = vector::sign_bytes(name)?;
    // Whole pixels, or the lines would be blurred by the scaling.
    let pixels = (size * SIGN * SCALE).round().max(1.);
    let mut bytes = vector::bitmap(data, pixels as usize, pixels as usize);
    dye(&mut bytes, color);
    let image = ::image::RgbaImage::from_raw(pixels as u32, pixels as u32, bytes)?;
    Some(Picture {
        image: Arc::new(RenderImage::new(smallvec::smallvec![::image::Frame::new(image)])),
        width: pixels / SCALE,
        height: pixels / SCALE,
        is_page: false,
    })
}

/// One of our own signs for macOS to draw with, `side` points wide.
pub fn stencil(name: &str, side: f64) -> Option<Retained<NSImage>> {
    let pixels = (side * f64::from(SCALE)).round() as usize;
    let bytes = vector::bitmap(vector::sign_bytes(name)?, pixels, pixels);
    // Null planes ask AppKit to own the memory, which has just these rows.
    let rep = unsafe {
        let rep = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), pixels as isize, pixels as isize, 8, 4,
            true, false, NSDeviceRGBColorSpace, NSBitmapFormat::empty(), (pixels * 4) as isize, 32,
        )?;
        let to = rep.bitmapData();
        if to.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
        rep
    };
    let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(side, side));
    image.addRepresentation(&rep);
    Some(image)
}
/// A system symbol or one of our own signs in one color. Main thread; each is
/// drawn once and kept.
pub fn symbol(name: &str, size: f32, color: Rgba) -> Option<Picture> {
    type Variant = (u32, u32, Option<Picture>);
    struct Cache {
        by_name: HashMap<String, smallvec::SmallVec<[Variant; 4]>>,
        total: usize,
    }
    thread_local! {
        static DRAWN: RefCell<Cache> = RefCell::new(Cache {
            by_name: HashMap::new(),
            total: 0,
        });
    }
    let key = (size.to_bits(), u32::from(color));
    if let Some(known) = DRAWN.with_borrow(|cache| {
        cache
            .by_name
            .get(name)
            .and_then(|list| list.iter().find(|v| (v.0, v.1) == key).map(|v| v.2.clone()))
    }) {
        return known;
    }
    let drawn = autoreleasepool(|_| {
        let ours = sign(name, size, color);
        if ours.is_some() {
            return ours;
        }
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
    DRAWN.with_borrow_mut(|cache| {
        if cache.total >= 2048 {
            cache.by_name.clear();
            cache.total = 0;
        }
        cache
            .by_name
            .entry(name.to_owned())
            .or_default()
            .push((key.0, key.1, drawn.clone()));
        cache.total += 1;
    });
    drawn
}
/// Whether macOS has a symbol of this name, or Found a sign.
pub fn has_symbol(name: &str) -> bool {
    if vector::sign_bytes(name).is_some() {
        return true;
    }
    let _ = NSImage::class();
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// White pixels in the upper half, where the paper looks out.
    fn paper(p: &Picture) -> usize {
        let bytes = p.image.as_bytes(0).unwrap();
        let upper = &bytes[..bytes.len() / 2];
        let white = |c: &&[u8; 4]| c.iter().all(|v| *v > 245);
        upper.as_chunks::<4>().0.iter().filter(white).count()
    }
    #[::core::prelude::v1::test]
    fn pictures_say_how_large_they_are() {
        let dir = std::env::temp_dir().join(format!("found-sizes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The smallest there is: one pixel, transparent.
        let gif = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\0\0\0!\xF9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";
        std::fs::write(dir.join("dot.gif"), gif).unwrap();
        std::fs::write(dir.join("not.gif"), b"words").unwrap();
        assert_eq!(dimensions(&dir.join("dot.gif")), Some([1, 1]));
        assert_eq!(dimensions(&dir.join("not.gif")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[::core::prelude::v1::test]
    fn only_white_pages_are_empty() {
        let page = |dot: [u8; 4]| dot.repeat(64);
        let mut white = page([255; 4]);
        assert!(is_blank(&white, 8) && is_blank(&page([0; 4]), 8));
        assert!(!is_blank(&page([0, 0, 0, 255]), 8));
        // An edge is not something on it, a letter is.
        white[..32].fill(90);
        assert!(is_blank(&white, 8));
        white[4 * (8 * 4 + 4)] = 90;
        assert!(!is_blank(&white, 8));
    }
    /// Whole, in the color asked for, and as large as the symbols beside them.
    #[::core::prelude::v1::test]
    fn signs_are_drawn_like_symbols() {
        let ink = rgb(0x336699);
        for (name, _) in crate::svg_art::signs() {
            assert!(has_symbol(name), "{name}");
            for size in [10., 11., 12., 14., 16.] {
                let picture = symbol(name, size, ink).unwrap();
                let bytes = picture.image.as_bytes(0).unwrap();
                let side = (picture.width * SCALE) as usize;
                assert_eq!(bytes.len(), side * side * 4, "{name} {size}");
                let mut strongest = 0;
                for (i, p) in bytes.as_chunks::<4>().0.iter().enumerate() {
                    assert_eq!(p[..3], [0x99, 0x66, 0x33], "{name} {size}");
                    strongest = strongest.max(p[3]);
                    let edge = [i % side, i / side].iter().any(|v| [0, side - 1].contains(v));
                    assert!(!edge || p[3] < 128, "{name} {size} is cut off");
                }
                assert!(strongest > 230, "{name} {size}: {strongest}");
            }
        }
        assert!(symbol("no-such-sign", 12., ink).is_none());
        assert!(!has_symbol("no-such-sign"));
    }
    #[::core::prelude::v1::test]
    fn unpremul_matches_exact_division() {
        for a in 1u8..=254 {
            for c in 0u8..=255 {
                let expected = (u32::from(c) * 255 / u32::from(a)).min(255) as u8;
                assert_eq!(unpremul(c, a), expected, "c={c} a={a}");
            }
        }
    }
    #[::core::prelude::v1::test]
    fn folders_have_paper_in_them_unless_empty() {
        let dir = std::env::temp_dir().join(format!("found-icons-{}", std::process::id()));
        let [empty, full] = ["empty", "full"].map(|n| dir.join(n));
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::create_dir_all(full.join("inside")).unwrap();
        std::os::unix::fs::symlink(&full, dir.join("link")).unwrap();
        for side in [16., 24., 32., 128.] {
            let (picture, kind) = icon_of(&full, side).unwrap();
            assert!(paper(&picture) > 0 && kind == Folder::Plain, "{side}");
            assert_eq!((picture.width, picture.height), (side, side));
            assert_eq!(paper(&icon_of(&empty, side).unwrap().0), 0, "{side}");
            assert!(paper(&plain_folder(side).unwrap()) > 0, "{side}");
        }
        // A link keeps its arrow, and what is refused is never looked into.
        assert!(finder_folder(&dir.join("link"), 32.).is_none());
        assert!(icon_of(&dir.join("link"), 32.).is_some());
        assert!(is_allowed(&full));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
