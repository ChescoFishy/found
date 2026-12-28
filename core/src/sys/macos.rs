use std::ffi::{c_char, c_int, c_uint, c_void, CString, OsStr};
use std::fs::Metadata;
use std::io;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

const UF_HIDDEN: u32 = 0x8000;
const SF_FIRMLINK: u32 = 0x0080_0000;
const RENAME_EXCL: c_uint = 0x4;

const O_RDONLY: c_int = 0x0000;
const O_DIRECTORY: c_int = 0x0010_0000;
const O_CLOEXEC: c_int = 0x0100_0000;

const ATTR_BIT_MAP_COUNT: u16 = 5;
const ATTR_CMN_NAME: u32 = 0x0000_0001;
const ATTR_CMN_DEVID: u32 = 0x0000_0002;
const ATTR_CMN_OBJTYPE: u32 = 0x0000_0008;
const ATTR_CMN_CRTIME: u32 = 0x0000_0200;
const ATTR_CMN_MODTIME: u32 = 0x0000_0400;
const ATTR_CMN_CHGTIME: u32 = 0x0000_0800;
const ATTR_CMN_ACCTIME: u32 = 0x0000_1000;
const ATTR_CMN_FLAGS: u32 = 0x0004_0000;
const ATTR_CMN_FILEID: u32 = 0x0200_0000;
const ATTR_CMN_ERROR: u32 = 0x2000_0000;
const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;

const ATTR_DIR_MOUNTSTATUS: u32 = 0x0000_0004;
const DIR_MNTSTATUS_MNTPOINT: u32 = 0x0000_0001;

const ATTR_FILE_LINKCOUNT: u32 = 0x0000_0001;
const ATTR_FILE_DATALENGTH: u32 = 0x0000_0200;

const VREG: u32 = 1;
const VDIR: u32 = 2;
const VLNK: u32 = 5;

const COPYFILE_METADATA: u32 = 0b0111; // ACLs, permissions and dates, extended attributes
const COPYFILE_NOFOLLOW_SRC: u32 = 1 << 18;
const COPYFILE_NOFOLLOW_DST: u32 = 1 << 19;
/// Clone when the volume can (instant, no extra space), else a full copy.
/// Implies "fail if the destination exists" and "do not follow links".
const COPYFILE_CLONE: u32 = 1 << 24;
const COPYFILE_STATE_STATUS_CB: u32 = 6;
const COPYFILE_STATE_STATUS_CTX: u32 = 7;
const COPYFILE_STATE_COPIED: u32 = 8;
const COPYFILE_COPY_DATA: c_int = 4;
const COPYFILE_PROGRESS: c_int = 4;
const COPYFILE_CONTINUE: c_int = 0;
const COPYFILE_QUIT: c_int = 2;

const ENOTSUP: i32 = 45;
const EINVAL: i32 = 22;
const EOPNOTSUPP: i32 = 102;
const ENOTTY: i32 = 25;

#[repr(C)]
struct AttrList {
    bitmapcount: u16,
    reserved: u16,
    commonattr: u32,
    volattr: u32,
    dirattr: u32,
    fileattr: u32,
    forkattr: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AttributeSet {
    commonattr: u32,
    volattr: u32,
    dirattr: u32,
    fileattr: u32,
    forkattr: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AttrReference {
    data_offset: i32,
    length: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}

type StatusCallback = extern "C" fn(
    c_int,
    c_int,
    *mut c_void,
    *const c_char,
    *const c_char,
    *mut c_void,
) -> c_int;

extern "C" {
    fn open(path: *const c_char, oflag: c_int, ...) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn getattrlistbulk(
        dirfd: c_int,
        attr_list: *mut AttrList,
        attr_buf: *mut c_void,
        attr_buf_size: usize,
        options: u64,
    ) -> c_int;
    fn getattrlist(
        path: *const c_char,
        attr_list: *mut AttrList,
        attr_buf: *mut c_void,
        attr_buf_size: usize,
        options: u32,
    ) -> c_int;
    fn copyfile(from: *const c_char, to: *const c_char, state: *mut c_void, flags: u32) -> c_int;
    fn copyfile_state_alloc() -> *mut c_void;
    fn copyfile_state_free(state: *mut c_void) -> c_int;
    fn copyfile_state_set(state: *mut c_void, flag: u32, value: *const c_void) -> c_int;
    fn copyfile_state_get(state: *mut c_void, flag: u32, value: *mut c_void) -> c_int;
    fn setiopolicy_np(what: c_int, scope: c_int, policy: c_int) -> c_int;
    fn getiopolicy_np(what: c_int, scope: c_int) -> c_int;
    fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    fn getxattr(
        path: *const c_char,
        name: *const c_char,
        value: *mut c_void,
        size: usize,
        position: u32,
        options: c_int,
    ) -> isize;
    fn setxattr(
        path: *const c_char,
        name: *const c_char,
        value: *const c_void,
        size: usize,
        position: u32,
        options: c_int,
    ) -> c_int;
    fn removexattr(path: *const c_char, name: *const c_char, options: c_int) -> c_int;
}

const XATTR_NOFOLLOW: c_int = 0x0001;

/// Which attributes a directory scan needs. Asking only for what we use keeps
/// kernel work minimal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScanMode {
    /// Names, types, flags, sizes and dates with a large reused buffer (single-dir listing).
    Listing,
    /// Same attributes as Listing, using a stack buffer (multi-threaded search).
    Search,
    /// Names, types, device/inode, link counts and sizes (for folder sizing).
    Size,
}

/// One entry yielded by [`read_dir_bulk`]. `is_dir` reflects the entry itself
/// (not symlink targets).
pub struct BulkItem<'a> {
    pub name: &'a [u8],
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_hidden: bool,
    pub size: u64,
    pub modified: i64,
    pub created: i64,
    pub changed: i64,
    pub accessed: i64,
    pub dev: u64,
    pub ino: u64,
    pub link_count: u64,
    pub is_mountpoint: bool,
}

// Single shared listing buffer: avoids retaining 256 KiB per GCD worker thread
// while keeping the common single-listing path allocation-free.
static LISTING_BUF: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// 256 KiB, 8-byte aligned (32768 * 8). Fits ~2,000+ entries per syscall.
const LISTING_BUF_U64S: usize = 32_768;
/// 16 KiB stack buffer for multi-threaded tree walks (zero heap/page-fault cost).
const WALK_BUF_U64S: usize = 2_048;

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

struct Fd(c_int);
impl Drop for Fd {
    fn drop(&mut self) {
        unsafe { close(self.0) };
    }
}

#[inline]
fn timespec_to_millis(ts: Timespec) -> i64 {
    if ts.tv_sec >= 0 {
        ts.tv_sec.wrapping_mul(1000).wrapping_add(ts.tv_nsec / 1_000_000)
    } else if ts.tv_nsec == 0 {
        ts.tv_sec.wrapping_mul(1000)
    } else {
        // Match SystemTime::duration_since truncation toward zero for pre-1970 dates.
        (ts.tv_sec + 1).wrapping_mul(1000) - ((1_000_000_000 - ts.tv_nsec) / 1_000_000)
    }
}

#[inline]
fn timespec_to_nanos(ts: Timespec) -> i64 {
    ts.tv_sec.wrapping_mul(1_000_000_000).wrapping_add(ts.tv_nsec)
}

#[inline]
fn timespec_to_system_time(ts: Timespec) -> Option<std::time::SystemTime> {
    if ts.tv_nsec < 0 || ts.tv_nsec >= 1_000_000_000 {
        return None;
    }
    if ts.tv_sec >= 0 {
        UNIX_EPOCH.checked_add(std::time::Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32))
    } else if ts.tv_nsec == 0 {
        UNIX_EPOCH.checked_sub(std::time::Duration::new(ts.tv_sec.unsigned_abs(), 0))
    } else {
        let secs = (ts.tv_sec + 1).unsigned_abs();
        let nanos = (1_000_000_000 - ts.tv_nsec) as u32;
        UNIX_EPOCH.checked_sub(std::time::Duration::new(secs, nanos))
    }
}

pub fn system_time_to_millis(t: io::Result<std::time::SystemTime>) -> i64 {
    match t {
        Ok(t) => match t.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_millis() as i64,
            Err(e) => -(e.duration().as_millis() as i64),
        },
        Err(_) => 0,
    }
}

fn bulk_item_from_meta<'a>(name: &'a [u8], meta: &Metadata) -> BulkItem<'a> {
    let is_symlink = meta.is_symlink();
    let is_dir = !is_symlink && meta.is_dir();
    let is_hidden = name.first() == Some(&b'.') || (meta.st_flags() & UF_HIDDEN != 0);
    BulkItem {
        name,
        is_dir,
        is_symlink,
        is_hidden,
        size: if is_dir { 0 } else { meta.len() },
        modified: system_time_to_millis(meta.modified()),
        created: system_time_to_millis(meta.created()),
        changed: meta.ctime().wrapping_mul(1_000_000_000).wrapping_add(meta.ctime_nsec()),
        accessed: system_time_to_millis(meta.accessed()),
        dev: meta.dev(),
        ino: meta.ino(),
        link_count: meta.nlink(),
        is_mountpoint: false,
    }
}

/// Fallback directory scan using `std::fs::read_dir` + `lstat`. Used on volumes
/// that do not support `getattrlistbulk`, and in tests to verify parity.
pub fn read_dir_fallback(dir: &Path, mut on_item: impl FnMut(&BulkItem<'_>) -> bool) -> io::Result<()> {
    for item in std::fs::read_dir(dir)? {
        let item = item?;
        let Ok(meta) = item.metadata() else { continue };
        let name = item.file_name();
        let bulk = bulk_item_from_meta(name.as_bytes(), &meta);
        if !on_item(&bulk) {
            break;
        }
    }
    Ok(())
}

/// Read every entry of `dir` with `getattrlistbulk`, falling back to
/// `std::fs::read_dir` when the volume does not support bulk reads.
/// Returning `false` from `on_item` stops iteration early.
pub fn read_dir_bulk(
    dir: &Path,
    mode: ScanMode,
    mut on_item: impl FnMut(&BulkItem<'_>) -> bool,
) -> io::Result<()> {
    read_dir_bulk_batched(dir, mode, |item, _| on_item(item))
}

/// Same as [`read_dir_bulk`], passing `batch_hint > 0` on the first item of
/// each kernel batch so callers can reserve capacity once per syscall without
/// extra indirection.
pub fn read_dir_bulk_batched(
    dir: &Path,
    mode: ScanMode,
    on_item: impl FnMut(&BulkItem<'_>, usize) -> bool,
) -> io::Result<()> {
    let c_dir = c_path(dir)?;
    let raw_fd = unsafe { open(c_dir.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC) };
    if raw_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = Fd(raw_fd);

    match mode {
        ScanMode::Listing => {
            let mut attr_list = AttrList {
                bitmapcount: ATTR_BIT_MAP_COUNT,
                reserved: 0,
                commonattr: ATTR_CMN_RETURNED_ATTRS
                    | ATTR_CMN_ERROR
                    | ATTR_CMN_NAME
                    | ATTR_CMN_OBJTYPE
                    | ATTR_CMN_CRTIME
                    | ATTR_CMN_MODTIME
                    | ATTR_CMN_CHGTIME
                    | ATTR_CMN_ACCTIME
                    | ATTR_CMN_FLAGS,
                volattr: 0,
                dirattr: 0,
                fileattr: ATTR_FILE_DATALENGTH,
                forkattr: 0,
            };
            let mut shared = LISTING_BUF.try_lock().ok();
            let mut local = Vec::new();
            let buf = match shared.as_mut() {
                Some(guard) => &mut **guard,
                None => &mut local,
            };
            if buf.len() < LISTING_BUF_U64S {
                buf.resize(LISTING_BUF_U64S, 0);
            }
            let buf_ptr = buf.as_mut_ptr() as *mut u8;
            let buf_size = buf.len() * std::mem::size_of::<u64>();
            scan_bulk_loop::<false>(dir, fd, &mut attr_list, buf_ptr, buf_size, on_item)
        }
        ScanMode::Search => {
            let mut attr_list = AttrList {
                bitmapcount: ATTR_BIT_MAP_COUNT,
                reserved: 0,
                commonattr: ATTR_CMN_RETURNED_ATTRS
                    | ATTR_CMN_ERROR
                    | ATTR_CMN_NAME
                    | ATTR_CMN_OBJTYPE
                    | ATTR_CMN_CRTIME
                    | ATTR_CMN_MODTIME
                    | ATTR_CMN_CHGTIME
                    | ATTR_CMN_ACCTIME
                    | ATTR_CMN_FLAGS,
                volattr: 0,
                dirattr: 0,
                fileattr: ATTR_FILE_DATALENGTH,
                forkattr: 0,
            };
            let mut stack_buf = std::mem::MaybeUninit::<[u64; WALK_BUF_U64S]>::uninit();
            let buf_ptr = stack_buf.as_mut_ptr() as *mut u8;
            let buf_size = std::mem::size_of::<[u64; WALK_BUF_U64S]>();
            scan_bulk_loop::<false>(dir, fd, &mut attr_list, buf_ptr, buf_size, on_item)
        }
        ScanMode::Size => {
            let mut attr_list = AttrList {
                bitmapcount: ATTR_BIT_MAP_COUNT,
                reserved: 0,
                commonattr: ATTR_CMN_RETURNED_ATTRS
                    | ATTR_CMN_ERROR
                    | ATTR_CMN_NAME
                    | ATTR_CMN_DEVID
                    | ATTR_CMN_OBJTYPE
                    | ATTR_CMN_FLAGS
                    | ATTR_CMN_FILEID,
                volattr: 0,
                dirattr: ATTR_DIR_MOUNTSTATUS,
                fileattr: ATTR_FILE_LINKCOUNT | ATTR_FILE_DATALENGTH,
                forkattr: 0,
            };
            let mut stack_buf = std::mem::MaybeUninit::<[u64; WALK_BUF_U64S]>::uninit();
            let buf_ptr = stack_buf.as_mut_ptr() as *mut u8;
            let buf_size = std::mem::size_of::<[u64; WALK_BUF_U64S]>();
            scan_bulk_loop::<true>(dir, fd, &mut attr_list, buf_ptr, buf_size, on_item)
        }
    }
}

fn scan_bulk_loop<const IS_SIZE: bool>(
    dir: &Path,
    fd: Fd,
    attr_list: &mut AttrList,
    buf_ptr: *mut u8,
    buf_size: usize,
    mut on_item: impl FnMut(&BulkItem<'_>, usize) -> bool,
) -> io::Result<()> {
    let mut saw_any = false;
    loop {
        let count = unsafe {
            getattrlistbulk(fd.0, attr_list, buf_ptr as *mut c_void, buf_size, 0)
        };
        if count < 0 {
            let err = io::Error::last_os_error();
            if !saw_any
                && matches!(err.raw_os_error(), Some(ENOTSUP | EINVAL | EOPNOTSUPP | ENOTTY))
            {
                drop(fd);
                return read_dir_fallback(dir, |item| on_item(item, 0));
            }
            return Err(err);
        }
        if count == 0 {
            return Ok(());
        }
        saw_any = true;
        let mut batch_hint = count as usize;

        let mut entry_off = 0usize;
        for _ in 0..count {
            if entry_off + 4 > buf_size {
                break;
            }
            let entry_len =
                unsafe { std::ptr::read_unaligned(buf_ptr.add(entry_off) as *const u32) } as usize;
            if entry_len < 4 + std::mem::size_of::<AttributeSet>()
                || entry_off + entry_len > buf_size
            {
                break;
            }
            let entry_end = entry_off + entry_len;
            let mut cursor = entry_off + 4;
            entry_off = entry_end;

            let returned =
                unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const AttributeSet) };
            cursor += std::mem::size_of::<AttributeSet>();

            // Per getattrlistbulk(2), ATTR_CMN_ERROR comes immediately after RETURNED_ATTRS.
            if returned.commonattr & ATTR_CMN_ERROR != 0 {
                let entry_err =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u32) };
                cursor += 4;
                if entry_err != 0 {
                    continue;
                }
            }

            // Name is mandatory in getattrlistbulk.
            if returned.commonattr & ATTR_CMN_NAME == 0 {
                continue;
            }
            let name_ref_off = cursor;
            let name_ref =
                unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const AttrReference) };
            cursor += std::mem::size_of::<AttrReference>();

            let name_start = name_ref_off.wrapping_add(name_ref.data_offset as isize as usize);
            let name_end = name_start.saturating_add(name_ref.length as usize);
            if name_start > entry_end || name_end > entry_end {
                continue;
            }
            let raw_name = unsafe {
                std::slice::from_raw_parts(buf_ptr.add(name_start), name_end - name_start)
            };
            let mut len = raw_name.len();
            while len > 0 && raw_name[len - 1] == 0 {
                len -= 1;
            }
            let name = &raw_name[..len];
            if name.is_empty() || name == b"." || name == b".." {
                continue;
            }

            let mut dev = 0u64;
            if IS_SIZE && returned.commonattr & ATTR_CMN_DEVID != 0 {
                let raw_dev =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const i32) };
                cursor += 4;
                dev = raw_dev as u64;
            }

            let mut obj_type = None;
            if returned.commonattr & ATTR_CMN_OBJTYPE != 0 {
                obj_type =
                    Some(unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u32) });
                cursor += 4;
            }

            let mut created = 0i64;
            if !IS_SIZE && returned.commonattr & ATTR_CMN_CRTIME != 0 {
                let ts =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const Timespec) };
                cursor += std::mem::size_of::<Timespec>();
                created = timespec_to_millis(ts);
            }

            let mut modified = 0i64;
            if !IS_SIZE && returned.commonattr & ATTR_CMN_MODTIME != 0 {
                let ts =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const Timespec) };
                cursor += std::mem::size_of::<Timespec>();
                modified = timespec_to_millis(ts);
            }

            let mut changed = 0i64;
            if !IS_SIZE && returned.commonattr & ATTR_CMN_CHGTIME != 0 {
                let ts =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const Timespec) };
                cursor += std::mem::size_of::<Timespec>();
                changed = timespec_to_nanos(ts);
            }

            let mut accessed = 0i64;
            if !IS_SIZE && returned.commonattr & ATTR_CMN_ACCTIME != 0 {
                let ts =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const Timespec) };
                cursor += std::mem::size_of::<Timespec>();
                accessed = timespec_to_millis(ts);
            }

            let mut flags = 0u32;
            if returned.commonattr & ATTR_CMN_FLAGS != 0 {
                flags = unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u32) };
                cursor += 4;
            }

            let mut ino = 0u64;
            if IS_SIZE && returned.commonattr & ATTR_CMN_FILEID != 0 {
                ino = unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u64) };
                cursor += 8;
            }

            let mut is_mountpoint = false;
            if IS_SIZE && returned.dirattr & ATTR_DIR_MOUNTSTATUS != 0 {
                let status = unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u32) };
                cursor += 4;
                is_mountpoint = (status & DIR_MNTSTATUS_MNTPOINT) != 0;
            }

            let mut link_count = 1u64;
            if IS_SIZE && returned.fileattr & ATTR_FILE_LINKCOUNT != 0 {
                link_count =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u32) } as u64;
                cursor += 4;
            }

            let mut size = None;
            if returned.fileattr & ATTR_FILE_DATALENGTH != 0 {
                let raw_size =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const i64) };
                size = Some(raw_size.max(0) as u64);
            }

            // Firmlinks report attributes of the firmlink itself rather than its target,
            // and non-file objects (like symlinks or FIFOs) may omit ATTR_FILE_DATALENGTH.
            let is_firmlink = (flags & SF_FIRMLINK) != 0;
            let needs_lstat =
                is_firmlink || obj_type.is_none() || (obj_type != Some(VDIR) && size.is_none());

            if needs_lstat {
                let full = dir.join(OsStr::from_bytes(name));
                let Ok(meta) = full.symlink_metadata() else { continue };
                let mut bulk = bulk_item_from_meta(name, &meta);
                bulk.is_mountpoint = is_mountpoint;
                let hint = std::mem::take(&mut batch_hint);
                if !on_item(&bulk, hint) {
                    return Ok(());
                }
                continue;
            }

            let obj = obj_type.unwrap();
            let is_dir = obj == VDIR;
            let is_symlink = obj == VLNK;
            let is_hidden = name[0] == b'.' || (flags & UF_HIDDEN != 0);

            let bulk = BulkItem {
                name,
                is_dir,
                is_symlink,
                is_hidden,
                size: if is_dir { 0 } else { size.unwrap_or(0) },
                modified,
                created,
                changed,
                accessed,
                dev,
                ino,
                link_count,
                is_mountpoint,
            };
            let hint = std::mem::take(&mut batch_hint);
            if !on_item(&bulk, hint) {
                return Ok(());
            }
        }
    }
}

/// Fast bulk directory scan yielding every entry's raw name, along with an
/// exact [`super::Identity`] (nanosecond `modified`/`created`, `dev`/`ino`,
/// `len`) for visible regular files. Non-file or hidden entries receive `None`
/// so callers can still inspect all names (e.g. for partial-download sidecars).
/// Falls back to `std::fs::read_dir` on volumes without `getattrlistbulk`.
pub fn read_dir_identities(
    dir: &Path,
    mut on_entry: impl FnMut(&[u8], Option<super::Identity>),
) -> io::Result<()> {
    let c_dir = c_path(dir)?;
    let raw_fd = unsafe { open(c_dir.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC) };
    if raw_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = Fd(raw_fd);
    let mut attr_list = AttrList {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: ATTR_CMN_RETURNED_ATTRS
            | ATTR_CMN_ERROR
            | ATTR_CMN_NAME
            | ATTR_CMN_DEVID
            | ATTR_CMN_OBJTYPE
            | ATTR_CMN_CRTIME
            | ATTR_CMN_MODTIME
            | ATTR_CMN_FLAGS
            | ATTR_CMN_FILEID,
        volattr: 0,
        dirattr: 0,
        fileattr: ATTR_FILE_DATALENGTH,
        forkattr: 0,
    };
    let mut stack_buf = std::mem::MaybeUninit::<[u64; WALK_BUF_U64S]>::uninit();
    let buf_ptr = stack_buf.as_mut_ptr() as *mut u8;
    let buf_size = std::mem::size_of::<[u64; WALK_BUF_U64S]>();
    let mut saw_any = false;
    loop {
        let count = unsafe {
            getattrlistbulk(fd.0, &mut attr_list, buf_ptr as *mut c_void, buf_size, 0)
        };
        if count < 0 {
            let err = io::Error::last_os_error();
            if !saw_any
                && matches!(err.raw_os_error(), Some(ENOTSUP | EINVAL | EOPNOTSUPP | ENOTTY))
            {
                drop(fd);
                for item in std::fs::read_dir(dir)? {
                    let item = item?;
                    let name = item.file_name();
                    let bytes = name.as_bytes();
                    let id = item.path().symlink_metadata().ok().and_then(|meta| {
                        let hidden =
                            bytes.first() == Some(&b'.') || (meta.st_flags() & UF_HIDDEN != 0);
                        (meta.is_file() && !hidden).then(|| super::Identity::of(&meta))
                    });
                    on_entry(bytes, id);
                }
                return Ok(());
            }
            return Err(err);
        }
        if count == 0 {
            return Ok(());
        }
        saw_any = true;

        let mut entry_off = 0usize;
        for _ in 0..count {
            if entry_off + 4 > buf_size {
                break;
            }
            let entry_len =
                unsafe { std::ptr::read_unaligned(buf_ptr.add(entry_off) as *const u32) } as usize;
            if entry_len < 4 + std::mem::size_of::<AttributeSet>()
                || entry_off + entry_len > buf_size
            {
                break;
            }
            let entry_end = entry_off + entry_len;
            let mut cursor = entry_off + 4;
            entry_off = entry_end;

            let returned =
                unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const AttributeSet) };
            cursor += std::mem::size_of::<AttributeSet>();

            if returned.commonattr & ATTR_CMN_ERROR != 0 {
                let entry_err =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u32) };
                cursor += 4;
                if entry_err != 0 {
                    continue;
                }
            }

            if returned.commonattr & ATTR_CMN_NAME == 0 {
                continue;
            }
            let name_ref_off = cursor;
            let name_ref =
                unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const AttrReference) };
            cursor += std::mem::size_of::<AttrReference>();

            let name_start = name_ref_off.wrapping_add(name_ref.data_offset as isize as usize);
            let name_end = name_start.saturating_add(name_ref.length as usize);
            if name_start > entry_end || name_end > entry_end {
                continue;
            }
            let raw_name = unsafe {
                std::slice::from_raw_parts(buf_ptr.add(name_start), name_end - name_start)
            };
            let mut len = raw_name.len();
            while len > 0 && raw_name[len - 1] == 0 {
                len -= 1;
            }
            let name = &raw_name[..len];
            if name.is_empty() || name == b"." || name == b".." {
                continue;
            }

            let mut dev = None;
            if returned.commonattr & ATTR_CMN_DEVID != 0 {
                let raw_dev =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const i32) };
                cursor += 4;
                dev = Some(raw_dev as u64);
            }

            let mut obj_type = None;
            if returned.commonattr & ATTR_CMN_OBJTYPE != 0 {
                obj_type =
                    Some(unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u32) });
                cursor += 4;
            }

            let mut created = None;
            if returned.commonattr & ATTR_CMN_CRTIME != 0 {
                let ts =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const Timespec) };
                cursor += std::mem::size_of::<Timespec>();
                created = timespec_to_system_time(ts);
            }

            let mut modified = None;
            if returned.commonattr & ATTR_CMN_MODTIME != 0 {
                let ts =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const Timespec) };
                cursor += std::mem::size_of::<Timespec>();
                modified = timespec_to_system_time(ts);
            }

            let mut flags = 0u32;
            if returned.commonattr & ATTR_CMN_FLAGS != 0 {
                flags = unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u32) };
                cursor += 4;
            }

            let mut ino = None;
            if returned.commonattr & ATTR_CMN_FILEID != 0 {
                ino = Some(unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const u64) });
                cursor += 8;
            }

            let mut size = None;
            if returned.fileattr & ATTR_FILE_DATALENGTH != 0 {
                let raw_size =
                    unsafe { std::ptr::read_unaligned(buf_ptr.add(cursor) as *const i64) };
                size = Some(raw_size.max(0) as u64);
            }

            let is_firmlink = (flags & SF_FIRMLINK) != 0;
            let is_hidden = name[0] == b'.' || (flags & UF_HIDDEN != 0);
            let needs_lstat = is_firmlink
                || obj_type.is_none()
                || (obj_type == Some(VREG)
                    && !is_hidden
                    && (dev.is_none() || ino.is_none() || size.is_none()));

            if needs_lstat {
                let full = dir.join(OsStr::from_bytes(name));
                let id = full.symlink_metadata().ok().and_then(|meta| {
                    let hidden =
                        name[0] == b'.' || (meta.st_flags() & UF_HIDDEN != 0);
                    (meta.is_file() && !hidden).then(|| super::Identity::of(&meta))
                });
                on_entry(name, id);
                continue;
            }

            if obj_type == Some(VREG) && !is_hidden {
                let id = super::Identity::from_parts(
                    (dev.unwrap(), ino.unwrap()),
                    super::EntryKind::File,
                    size.unwrap(),
                    modified,
                    created,
                );
                on_entry(name, Some(id));
            } else {
                on_entry(name, None);
            }
        }
    }
}

/// Read an extended attribute without following symlinks. Returns `Ok(None)` if
/// the attribute is absent (`ENOATTR`).
pub fn get_xattr(path: &Path, attr: &str) -> io::Result<Option<Vec<u8>>> {
    let c_p = c_path(path)?;
    let c_attr = CString::new(attr).map_err(|_| io::ErrorKind::InvalidInput)?;
    const ENOATTR: i32 = 93;
    let len = unsafe { getxattr(c_p.as_ptr(), c_attr.as_ptr(), std::ptr::null_mut(), 0, 0, XATTR_NOFOLLOW) };
    if len < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(ENOATTR) {
            return Ok(None);
        }
        return Err(err);
    }
    let mut buf = vec![0u8; len as usize];
    if len > 0 {
        let got = unsafe {
            getxattr(
                c_p.as_ptr(),
                c_attr.as_ptr(),
                buf.as_mut_ptr() as *mut c_void,
                buf.len(),
                0,
                XATTR_NOFOLLOW,
            )
        };
        if got < 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(ENOATTR) {
                return Ok(None);
            }
            return Err(err);
        }
        buf.truncate(got as usize);
    }
    Ok(Some(buf))
}

/// Set an extended attribute without following symlinks.
pub fn set_xattr(path: &Path, attr: &str, value: &[u8]) -> io::Result<()> {
    let c_p = c_path(path)?;
    let c_attr = CString::new(attr).map_err(|_| io::ErrorKind::InvalidInput)?;
    let rc = unsafe {
        setxattr(
            c_p.as_ptr(),
            c_attr.as_ptr(),
            value.as_ptr() as *const c_void,
            value.len(),
            0,
            XATTR_NOFOLLOW,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Remove an extended attribute without following symlinks. Succeeds if already absent.
pub fn remove_xattr(path: &Path, attr: &str) -> io::Result<()> {
    let c_p = c_path(path)?;
    let c_attr = CString::new(attr).map_err(|_| io::ErrorKind::InvalidInput)?;
    const ENOATTR: i32 = 93;
    let rc = unsafe { removexattr(c_p.as_ptr(), c_attr.as_ptr(), XATTR_NOFOLLOW) };
    if rc != 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(ENOATTR) {
            return Ok(());
        }
        return Err(err);
    }
    Ok(())
}

/// Identifies a file regardless of the path or letter case used to reach it.
pub fn file_id(meta: &Metadata) -> (u64, u64) {
    (meta.dev(), meta.ino())
}

pub fn link_count(meta: &Metadata) -> u64 {
    meta.nlink()
}

pub fn device(meta: &Metadata) -> u64 {
    meta.dev()
}

/// Hidden in Finder: a leading dot, or the "hidden" flag that ~/Library has.
pub fn is_hidden(name: &str, meta: &Metadata) -> bool {
    name.starts_with('.') || meta.st_flags() & UF_HIDDEN != 0
}

/// Places that only repeat files already reachable elsewhere.
pub fn is_duplicate_mount(path: &Path) -> bool {
    path == Path::new("/System/Volumes") || path == Path::new("/dev")
}

/// Rename that fails instead of overwriting.
pub fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    let (c_from, c_to) = (c_path(from)?, c_path(to)?);
    if unsafe { renamex_np(c_from.as_ptr(), c_to.as_ptr(), RENAME_EXCL) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // Some network and FAT volumes cannot do it atomically.
    if matches!(error.raw_os_error(), Some(ENOTSUP | EINVAL)) {
        if to.symlink_metadata().is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        return std::fs::rename(from, to);
    }
    Err(error)
}

pub fn is_cross_device(error: &io::Error) -> bool {
    error.raw_os_error() == Some(18)
}

struct Progress<'a> {
    reported: u64,
    /// Receives newly copied bytes; returns false to stop.
    on_bytes: &'a mut dyn FnMut(u64) -> bool,
}

extern "C" fn copy_status(
    what: c_int,
    stage: c_int,
    state: *mut c_void,
    _from: *const c_char,
    _to: *const c_char,
    context: *mut c_void,
) -> c_int {
    if what != COPYFILE_COPY_DATA || stage != COPYFILE_PROGRESS {
        // Returning CONTINUE on an error stage makes copyfile stop and report it.
        return if stage == 3 { COPYFILE_QUIT } else { COPYFILE_CONTINUE };
    }
    let progress = unsafe { &mut *(context as *mut Progress) };
    let mut copied: i64 = 0;
    unsafe { copyfile_state_get(state, COPYFILE_STATE_COPIED, &mut copied as *mut _ as *mut c_void) };
    let new = (copied as u64).saturating_sub(progress.reported);
    progress.reported += new;
    if (progress.on_bytes)(new) {
        COPYFILE_CONTINUE
    } else {
        COPYFILE_QUIT
    }
}

/// Copy one file or symbolic link with all its metadata, never overwriting.
pub fn copy_file(from: &Path, to: &Path, on_bytes: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
    let (c_from, c_to) = (c_path(from)?, c_path(to)?);
    let mut progress = Progress { reported: 0, on_bytes };
    unsafe {
        let state = copyfile_state_alloc();
        copyfile_state_set(state, COPYFILE_STATE_STATUS_CB, copy_status as StatusCallback as *const c_void);
        copyfile_state_set(state, COPYFILE_STATE_STATUS_CTX, &mut progress as *mut _ as *const c_void);
        let failed = copyfile(c_from.as_ptr(), c_to.as_ptr(), state, COPYFILE_CLONE) != 0;
        let error = io::Error::last_os_error();
        copyfile_state_free(state);
        if failed {
            return Err(error);
        }
    }
    Ok(())
}

/// On disks without room for tags and other attributes, such as USB sticks with
/// FAT or exFAT, macOS keeps those of `name` in a file `._name`. It is written
/// and deleted together with `name`, so it is no item of its own there.
pub fn is_companion(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.as_bytes()).unwrap_or_default();
    let Some(owner) = name.strip_prefix(b"._").filter(|n| !n.is_empty()) else { return false };
    let owner = path.with_file_name(OsStr::from_bytes(owner));
    owner.symlink_metadata().is_ok() && !keeps_attributes(&owner)
}

/// Whether `path` sits on a local disk (`MNT_LOCAL`). False for network mounts
/// like SMB or NFS; true if the check itself fails.
pub fn is_local_volume(path: &Path) -> bool {
    const ATTR_VOL_INFO: u32 = 0x8000_0000;
    const ATTR_VOL_MOUNTFLAGS: u32 = 0x0000_4000;
    const MNT_LOCAL: u32 = 0x0000_1000;
    #[repr(C)]
    #[derive(Default)]
    struct Answer {
        length: u32,
        flags: u32,
    }
    let Ok(path) = c_path(path) else { return true };
    let mut wanted = AttrList {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: ATTR_VOL_INFO | ATTR_VOL_MOUNTFLAGS,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut answer = Answer::default();
    let size = std::mem::size_of::<Answer>();
    // SAFETY: both structures live through the call and `size` is that of the answer.
    let failed = unsafe {
        getattrlist(path.as_ptr(), &mut wanted, std::ptr::from_mut(&mut answer).cast(), size, 0)
    } != 0;
    failed || answer.flags & MNT_LOCAL != 0
}

/// Cloud-backed macOS folders where recursive walks can trigger remote fetches.
pub fn is_cloud_storage(path: &Path) -> bool {
    let bytes = path.as_os_str().as_bytes();
    const CLOUD: &[u8] = b"/Library/CloudStorage";
    const ICLOUD: &[u8] = b"/Library/Mobile Documents";
    [CLOUD, ICLOUD].into_iter().any(|needle| {
        bytes.windows(needle.len()).enumerate().any(|(i, w)| {
            w == needle
                && (i + needle.len() == bytes.len() || bytes[i + needle.len()] == b'/')
        })
    })
}

/// Whether the disk itself has room for extended attributes. Yes if in doubt.
fn keeps_attributes(path: &Path) -> bool {
    const ATTR_VOL_INFO: u32 = 0x8000_0000;
    const ATTR_VOL_CAPABILITIES: u32 = 0x0002_0000;
    const INTERFACES: usize = 1;
    const EXTENDED_ATTRIBUTES: u32 = 0x4000;
    #[repr(C)]
    #[derive(Default)]
    struct Answer {
        length: u32,
        capabilities: [u32; 4],
        valid: [u32; 4],
    }
    let Ok(path) = c_path(path) else { return true };
    let mut wanted = AttrList {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: ATTR_VOL_INFO | ATTR_VOL_CAPABILITIES,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut answer = Answer::default();
    let size = std::mem::size_of::<Answer>();
    // SAFETY: both structures live through the call and `size` is that of the answer.
    let failed = unsafe {
        getattrlist(path.as_ptr(), &mut wanted, std::ptr::from_mut(&mut answer).cast(), size, 0)
    } != 0;
    failed
        || answer.valid[INTERFACES] & EXTENDED_ATTRIBUTES == 0
        || answer.capabilities[INTERFACES] & EXTENDED_ATTRIBUTES != 0
}

/// The name of an item as its disk has it, which a path with the same letters
/// written another way leads to just as well.
pub fn stored_name(path: &Path) -> Option<std::ffi::OsString> {
    const FSOPT_NOFOLLOW: u32 = 1;
    #[repr(C)]
    struct Answer {
        size: u32,
        name: AttrReference,
        // A name has at most 255 letters of three bytes, and a zero.
        bytes: [u8; 772],
    }
    let path = c_path(path).ok()?;
    let mut wanted = AttrList {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: ATTR_CMN_NAME,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut answer =
        Answer { size: 0, name: AttrReference { data_offset: 0, length: 0 }, bytes: [0; 772] };
    let size = std::mem::size_of::<Answer>();
    let to = std::ptr::from_mut(&mut answer).cast();
    // SAFETY: both structures live through the call and `size` is that of the answer.
    if unsafe { getattrlist(path.as_ptr(), &mut wanted, to, size, FSOPT_NOFOLLOW as _) } != 0 {
        return None;
    }
    // Counted from where the reference is, which is right before the bytes.
    let start = usize::try_from(answer.name.data_offset)
        .ok()?
        .checked_sub(std::mem::size_of::<AttrReference>())?;
    let end = start.checked_add(answer.name.length as usize)?;
    let name = answer.bytes.get(start..end)?.split(|b| *b == 0).next()?;
    Some(std::ffi::OsStr::from_bytes(name).to_owned())
}

/// While this is there, what this thread reads neither counts as opened nor is
/// fetched from iCloud.
pub struct Unnoticed([(c_int, c_int); 2]);

impl Unnoticed {
    const THREAD: c_int = 1;

    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        const ACCESS_TIMES: c_int = 2;
        const FETCH_MISSING: c_int = 3;
        const OFF: c_int = 1;
        Self([ACCESS_TIMES, FETCH_MISSING].map(|what| {
            // SAFETY: plain numbers, and only this thread is concerned.
            let before = unsafe { getiopolicy_np(what, Self::THREAD) };
            unsafe { setiopolicy_np(what, Self::THREAD, OFF) };
            (what, before.max(0))
        }))
    }
}

impl Drop for Unnoticed {
    fn drop(&mut self) {
        for (what, before) in self.0 {
            // SAFETY: as above.
            unsafe { setiopolicy_np(what, Self::THREAD, before) };
        }
    }
}

/// Give `to` the permissions, dates, tags and other attributes of `from`.
pub fn copy_metadata(from: &Path, to: &Path) -> io::Result<()> {
    let (c_from, c_to) = (c_path(from)?, c_path(to)?);
    let flags = COPYFILE_METADATA | COPYFILE_NOFOLLOW_SRC | COPYFILE_NOFOLLOW_DST;
    if unsafe { copyfile(c_from.as_ptr(), c_to.as_ptr(), std::ptr::null_mut(), flags) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
