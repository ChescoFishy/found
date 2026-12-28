//! The sounds Finder makes. They are part of macOS, which plays them as loud as
//! alerts, and not at all if someone turned off the sounds of the interface.
use super::*;
use objc2_foundation::NSURL;
use std::{ffi::c_void, sync::OnceLock};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sound {
    /// Something went to the Trash.
    Trash,
    /// Something was deleted for good.
    Empty,
}
const FILES: [&str; 2] = ["move to trash", "empty trash"];

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioServicesCreateSystemSoundID(file: *const c_void, id: *mut u32) -> i32;
    fn AudioServicesPlaySystemSound(id: u32);
}
fn file(name: &str) -> PathBuf {
    let folder = "/System/Library/Components/CoreAudio.component/Contents/SharedSupport/SystemSounds/finder";
    Path::new(folder).join(format!("{name}.aif"))
}
/// Nothing if this macOS keeps it elsewhere: then it is just quiet.
fn read(name: &str) -> Option<u32> {
    objc2::rc::autoreleasepool(|_| {
        let file = file(name);
        if !file.exists() {
            return None;
        }
        let url = file_url(&file, false)?;
        let mut id = 0;
        // SAFETY: an NSURL is a CFURL, and it outlives the call.
        let error = unsafe {
            AudioServicesCreateSystemSoundID((&raw const *url).cast::<NSURL>().cast(), &mut id)
        };
        (error == 0).then_some(id)
    })
}
fn known() -> &'static [Option<u32>; 2] {
    static KNOWN: OnceLock<[Option<u32>; 2]> = OnceLock::new();
    KNOWN.get_or_init(|| FILES.map(read))
}
/// Reading them the first time takes a moment, so that is never waited for.
pub fn play(sound: Sound) {
    // Pictures are drawn while someone uses the Mac.
    if cfg!(any(test, feature = "snapshots")) {
        return;
    }
    std::thread::spawn(move || {
        if let Some(id) = known()[sound as usize] {
            // SAFETY: made above and never given back.
            unsafe { AudioServicesPlaySystemSound(id) }
        }
    });
}
/// Have them at hand for what is being deleted now.
pub fn prepare() {
    if !cfg!(any(test, feature = "snapshots")) {
        std::thread::spawn(known);
    }
}

#[::core::prelude::v1::test]
fn macos_has_the_sounds() {
    assert!(FILES.iter().all(|name| read(name).is_some()));
}
