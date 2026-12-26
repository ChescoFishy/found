//! Keep filesystem services and Cocoa objects on this side of the boundary.
use super::*;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{NSDictionary, NSString};
pub fn open(path: PathBuf) {
    std::thread::spawn(move || {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg(path)
            .status();
    });
}
pub fn icon(path: &Path) -> Option<Arc<Image>> {
    objc2::rc::autoreleasepool(|_| {
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path.to_str()?));
        let rep = NSBitmapImageRep::imageRepWithData(icon.TIFFRepresentation()?.as_ref())?;
        // No untyped options are passed through the NSDictionary.
        let png = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }?;
        Some(Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec())))
    })
}
pub fn date(ms: i64) -> String {
    let seconds = ms / 1000;
    // localtime_r fills our own storage and has no shared result buffer.
    unsafe {
        let mut tm = std::mem::zeroed();
        if libc::localtime_r(&seconds, &mut tm).is_null() {
            return String::new();
        }
        format!(
            "{:04}-{:02}-{:02}  {:02}:{:02}",
            1900 + tm.tm_year,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min
        )
    }
}
