use super::*;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{NSPasteboard, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSFileManager, NSURL};
use std::process::Command;
pub fn file_url(path: &Path, dir: bool) -> Option<Retained<NSURL>> {
    Some(NSURL::fileURLWithPath_isDirectory(
        &NSString::from_str(path.to_str()?),
        dir,
    ))
}
pub fn trash(path: &Path) -> Result<PathBuf, String> {
    let url = file_url(path, false).ok_or("Invalid path")?;
    let mut out = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut out))
        .map_err(|e| e.to_string())?;
    out.and_then(|u| u.path())
        .map(|s| PathBuf::from(s.to_string()))
        .ok_or_else(|| "Trash did not return a restore path".into())
}
pub fn put_files(files: Vec<(PathBuf, bool)>, cut: bool) -> isize {
    let pb = NSPasteboard::generalPasteboard();
    let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = files
        .iter()
        .filter_map(|(p, d)| file_url(p, *d).map(ProtocolObject::from_retained))
        .collect();
    if items.is_empty() {
        return -1;
    }
    pb.clearContents();
    if pb.writeObjects(&NSArray::from_retained_slice(&items)) && cut {
        pb.setString_forType(
            &NSString::from_str("1"),
            &NSString::from_str("app.found.cut"),
        );
    }
    pb.changeCount()
}
#[derive(Default, Clone, Copy)]
pub struct Clipboard {
    pub stamp: isize,
    pub cut: bool,
    pub files: bool,
}
pub fn clipboard() -> Clipboard {
    let pb = NSPasteboard::generalPasteboard();
    let types = pb.types();
    let has = |s: &str| {
        types
            .as_ref()
            .is_some_and(|types| types.containsObject(&NSString::from_str(s)))
    };
    Clipboard {
        stamp: pb.changeCount(),
        files: has("public.file-url"),
        cut: has("app.found.cut"),
    }
}
pub fn finish_cut(stamp: isize) {
    let pb = NSPasteboard::generalPasteboard();
    if stamp == pb.changeCount() {
        pb.clearContents();
    }
}
pub fn pasted() -> Vec<PathBuf> {
    let pb = NSPasteboard::generalPasteboard();
    let Some(items) = pb.pasteboardItems() else {
        return vec![];
    };
    items
        .iter()
        .filter_map(|x| {
            let text = x.stringForType(&NSString::from_str("public.file-url"))?;
            url::Url::parse(&text.to_string()).ok()?.to_file_path().ok()
        })
        .collect()
}
pub fn preview(paths: Vec<PathBuf>) {
    std::thread::spawn(move || {
        let _ = Command::new("/usr/bin/qlmanage")
            .arg("-p")
            .args(paths)
            .output();
    });
}
pub fn terminal(path: PathBuf) {
    std::thread::spawn(move || {
        let _ = Command::new("/usr/bin/open")
            .args(["-a", "Terminal"])
            .arg(path)
            .status();
    });
}
pub fn compress(files: &[PathBuf]) -> Result<PathBuf, String> {
    let parent = files[0].parent().ok_or("No parent")?;
    if files.iter().any(|p| p.parent() != Some(parent)) {
        return Err("Choose items in one folder".into());
    }
    let base = if files.len() == 1 {
        files[0].file_name().unwrap().to_string_lossy().into_owned()
    } else {
        "Archive".into()
    };
    // Archive into an exclusively created file. zip never opens an existing
    // archive by name and cannot update or replace a different user's file.
    let mut path = parent.join(format!("{base}.zip"));
    let mut n = 1;
    let output = loop {
        match std::fs::File::create_new(&path) {
            Ok(f) => break f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                n += 1;
                path = parent.join(format!("{base} {n}.zip"));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let status = Command::new("/usr/bin/zip")
        .current_dir(parent)
        .args(["-qry", "-"])
        .args(
            files
                .iter()
                .map(|p| Path::new(".").join(p.file_name().unwrap())),
        )
        .stdout(output)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("Archive incomplete: {}", path.display()));
    }
    Ok(path)
}
