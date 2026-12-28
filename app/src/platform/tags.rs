use super::*;
use found_core::sys;
use objc2_foundation::{
    NSArray, NSData, NSPropertyListFormat, NSPropertyListSerialization as Plist,
};
const TAGS: &str = "com.apple.metadata:_kMDItemUserTags";
const INFO: &str = "com.apple.FinderInfo";
pub const NAMES: [&str; 8] = [
    "Remove All Tags",
    "Gray",
    "Green",
    "Purple",
    "Blue",
    "Yellow",
    "Red",
    "Orange",
];
pub const COLORS: [u32; 8] = [
    0x999999, 0x999999, 0x46bb57, 0xba70ee, 0x2989ee, 0xffcc35, 0xfb4941, 0xff8e30,
];
/// As Finder lists them.
pub const ORDER: [usize; 7] = [6, 7, 5, 2, 4, 3, 1];
pub fn index(tag: &str) -> usize {
    tag.rsplit_once('\n')
        .and_then(|(_, s)| s.parse().ok())
        .filter(|i: &usize| *i < 8)
        .unwrap_or_else(|| {
            NAMES
                .iter()
                .position(|n| tag.eq_ignore_ascii_case(n))
                .unwrap_or(0)
        })
}
pub fn read(path: &Path) -> Result<Vec<String>, String> {
    if let Some(b) = sys::get_xattr(path, TAGS).map_err(|e| e.to_string())? {
        return objc2::rc::autoreleasepool(|_| {
            // The plist may have been written by another program. Check both
            // the container and each value before treating them as strings.
            let data = NSData::with_bytes(&b);
            let obj = unsafe {
                Plist::propertyListWithData_options_format_error(
                    &data,
                    objc2_foundation::NSPropertyListMutabilityOptions::empty(),
                    std::ptr::null_mut(),
                )
            }
            .map_err(|e| e.to_string())?;
            let list = obj.downcast_ref::<NSArray>().ok_or("Invalid tag data")?;
            list.iter()
                .map(|o| {
                    o.downcast_ref::<NSString>()
                        .map(|s| s.to_string())
                        .ok_or_else(|| "Invalid tag".into())
                })
                .collect()
        });
    }
    let mut v = vec![];
    if let Some(b) = sys::get_xattr(path, INFO).map_err(|e| e.to_string())?
        && b.len() >= 10
    {
        let i = ((b[9] >> 1) & 7) as usize;
        if i > 0 {
            v.push(format!("{}\n{i}", NAMES[i]))
        }
    }
    Ok(v)
}
pub fn write(path: &Path, tags: &[String]) -> Result<(), String> {
    objc2::rc::autoreleasepool(|_| write_list(path, tags))
}
fn write_list(path: &Path, tags: &[String]) -> Result<(), String> {
    if tags.is_empty() {
        sys::remove_xattr(path, TAGS).map_err(|e| e.to_string())?
    } else {
        let list = NSArray::from_retained_slice(
            &tags
                .iter()
                .map(|s| NSString::from_str(s))
                .collect::<Vec<_>>(),
        );
        // An array of NSStrings is a valid binary property list.
        let data = unsafe {
            Plist::dataWithPropertyList_format_options_error(
                &list,
                NSPropertyListFormat::BinaryFormat_v1_0,
                0,
            )
        }
        .map_err(|e| e.to_string())?;
        sys::set_xattr(path, TAGS, &data.to_vec()).map_err(|e| e.to_string())?
    }
    let label = tags
        .iter()
        .rev()
        .map(|s| index(s))
        .find(|i| *i > 0)
        .unwrap_or(0) as u8;
    if let Ok(info) = sys::get_xattr(path, INFO)
        && (info.is_some() || label != 0)
    {
        let mut b = info.unwrap_or_else(|| vec![0; 32]);
        if b.len() == 32 {
            b[9] = (b[9] & !14) | (label << 1);
            let _ = sys::set_xattr(path, INFO, &b);
        }
    }
    Ok(())
}
