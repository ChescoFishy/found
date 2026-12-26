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
pub fn date(ms: i64, style: usize) -> String {
    let seconds = ms / 1000;
    // localtime_r fills our own storage and has no shared result buffer.
    unsafe {
        let mut tm = std::mem::zeroed();
        if libc::localtime_r(&seconds, &mut tm).is_null() {
            return String::new();
        }
        if style == 1 {
            return format!(
                "{:02}/{:02}/{:02}",
                tm.tm_mday,
                tm.tm_mon + 1,
                tm.tm_year % 100
            );
        }
        if style == 2 {
            return format!(
                "{} {} {}",
                tm.tm_mday,
                [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec"
                ][tm.tm_mon as usize],
                tm.tm_year + 1900
            );
        }
        if style == 0 {
            let mut now = std::mem::zeroed();
            libc::localtime_r(&libc::time(std::ptr::null_mut()), &mut now);
            if now.tm_year == tm.tm_year && now.tm_yday == tm.tm_yday {
                return format!("Today at {:02}:{:02}", tm.tm_hour, tm.tm_min);
            }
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

pub fn import_settings() -> Settings {
    use objc2::AnyThread;
    use objc2_foundation::NSUserDefaults;
    let mut s = Settings::default();
    if std::env::var_os("FOUND_GPUI_DATA").is_some() {
        return s;
    }
    let Some(d) = NSUserDefaults::initWithSuiteName(
        NSUserDefaults::alloc(),
        Some(&NSString::from_str("app.found.Found")),
    ) else {
        return s;
    };
    let read = |key: &str| d.integerForKey(&NSString::from_str(key));
    if d.objectForKey(&NSString::from_str("viewMode")).is_some() {
        s.base.mode = read("viewMode").clamp(0, 2) as usize
    }
    s.base.sort = (
        read("sortKey").clamp(0, 4) as usize,
        read("sortDescending") == 0,
    );
    s.base.first = read("foldersMixed") == 0;
    s.base.hidden = read("showHidden") != 0;
    if read("iconSize") > 0 {
        s.base.size = read("iconSize").clamp(40, 200) as f32
    }
    s.density = read("rowDensity").clamp(-1, 1) as i8;
    s.hide_extensions = read("hideExtensions") != 0;
    s.still = read("animationsOff") != 0;
    s.dates = read("dateStyle").clamp(0, 3) as usize;
    s.everywhere = read("viewChanges") != 0;
    s
}
pub mod watch;
pub type Cancellation = std::os::unix::net::UnixStream;
mod services;
pub use services::*;
pub mod tags;
