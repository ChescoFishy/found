//! The C interface. `include/found_core.h` declares and documents it; keep the
//! two in step.

// What a caller has to keep to is in the header, where callers look.
#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void, CStr, CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use crate::batch_rename::{self, BatchMode, PlannedRename};
use crate::fuzzy::{self, FuzzyMatch};
use crate::job::{error_code, Job, Notifier};
use crate::listing::{self, Entry, Order, SortBy};
use crate::ops::{self, Action, Conflict};
use crate::search::Search;
use crate::size;

pub type FdNotifyFn = extern "C" fn(*mut c_void);

#[repr(C)]
pub struct FdEntry {
    pub path: *const c_char,
    pub name: *const c_char,
    pub path_len: u32,
    pub name_len: u32,
    pub size: i64,
    pub modified: i64,
    pub created: i64,
    pub changed: i64,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_hidden: bool,
    pub is_package: bool,
}

pub struct FdListing {
    entries: Vec<FdEntry>,
    /// Shared directory prefix (for `fd_list`), or None (for `fd_search_results`).
    dir: Option<CString>,
    /// Single contiguous arena holding NUL-terminated names (for `fd_list`) or
    /// full paths (for `fd_search_results`).
    _arena: Box<[u8]>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FdOrder {
    pub by: u32,
    pub ascending: bool,
    pub folders_first: bool,
}

impl FdOrder {
    pub fn default_name() -> Self {
        Self { by: 0, ascending: true, folders_first: true }
    }
}

#[repr(C)]
pub struct FdProgress {
    bytes_done: u64,
    bytes_total: u64,
    items_done: u64,
    items_total: u64,
    failures: usize,
    results: usize,
    finished: bool,
}

impl From<FdOrder> for Order {
    fn from(order: FdOrder) -> Order {
        Order {
            by: match order.by {
                1 => SortBy::Modified,
                2 => SortBy::Created,
                3 => SortBy::Size,
                4 => SortBy::Kind,
                _ => SortBy::Name,
            },
            ascending: order.ascending,
            folders_first: order.folders_first,
        }
    }
}

fn strip_nul(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|&b| b == 0) {
        Some(end) => &bytes[..end],
        None => bytes,
    }
}

impl From<Vec<Entry>> for FdListing {
    fn from(source: Vec<Entry>) -> FdListing {
        // Compute exact arena size first so it never reallocates while writing pointers.
        let mut total = 0usize;
        for e in &source {
            let p = strip_nul(e.path.as_os_str().as_bytes());
            let n = strip_nul(e.name.as_bytes());
            total += p.len() + 1;
            if !p.ends_with(n) {
                total += n.len() + 1;
            }
        }

        let mut arena = Vec::with_capacity(total);
        let mut offsets = Vec::with_capacity(source.len());
        for e in &source {
            let p = strip_nul(e.path.as_os_str().as_bytes());
            let n = strip_nul(e.name.as_bytes());
            let p_off = arena.len();
            arena.extend_from_slice(p);
            arena.push(0);
            let n_off = if p.ends_with(n) {
                p_off + (p.len() - n.len())
            } else {
                let off = arena.len();
                arena.extend_from_slice(n);
                arena.push(0);
                off
            };
            offsets.push((p_off, p.len() as u32, n_off, n.len() as u32));
        }

        let arena = arena.into_boxed_slice();
        let base = arena.as_ptr() as *const c_char;
        let entries = source
            .iter()
            .zip(offsets)
            .map(|(e, (p_off, p_len, n_off, n_len))| unsafe {
                FdEntry {
                    path: base.add(p_off),
                    name: base.add(n_off),
                    path_len: p_len,
                    name_len: n_len,
                    size: e.size.map_or(-1, |s| s as i64),
                    modified: e.modified,
                    created: e.created,
                    changed: e.changed,
                    is_dir: e.is_dir,
                    is_symlink: e.is_symlink,
                    is_hidden: e.is_hidden,
                    is_package: e.is_package,
                }
            })
            .collect();
        FdListing { entries, dir: None, _arena: arena }
    }
}

/// Paths from the system never contain NUL, so nothing is really cut.
fn c_string(bytes: &[u8]) -> CString {
    CString::new(strip_nul(bytes)).unwrap()
}

fn give_path(path: &Path) -> *mut c_char {
    c_string(path.as_os_str().as_bytes()).into_raw()
}

unsafe fn path<'a>(text: *const c_char) -> &'a Path {
    Path::new(OsStr::from_bytes(CStr::from_ptr(text).to_bytes()))
}

unsafe fn paths(list: *const *const c_char, count: usize) -> Vec<PathBuf> {
    (0..count).map(|i| path(*list.add(i)).to_owned()).collect()
}

fn give<T>(value: T) -> *mut T {
    Box::into_raw(Box::new(value))
}

unsafe fn take_back<T>(value: *mut T) {
    if !value.is_null() {
        drop(Box::from_raw(value));
    }
}

#[no_mangle]
pub unsafe extern "C" fn fd_list(
    dir: *const c_char,
    show_hidden: bool,
    order: FdOrder,
    error: *mut i32,
) -> *mut FdListing {
    let dir_path = path(dir);
    match listing::list_arena(dir_path, show_hidden, order.into()) {
        Ok((arena, records)) => {
            let base = arena.as_ptr() as *const c_char;
            let entries = records
                .into_iter()
                .map(|r| FdEntry {
                    path: std::ptr::null(),
                    name: base.add(r.name_off),
                    path_len: 0,
                    name_len: r.name_len,
                    size: r.size,
                    modified: r.modified,
                    created: r.created,
                    changed: r.changed,
                    is_dir: r.is_dir,
                    is_symlink: r.is_symlink,
                    is_hidden: r.is_hidden,
                    is_package: r.is_package,
                })
                .collect();
            let dir_c = c_string(dir_path.as_os_str().as_bytes());
            give(FdListing { entries, dir: Some(dir_c), _arena: arena })
        }
        Err(e) => {
            *error = error_code(&e);
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn fd_listing_dir(listing: *const FdListing) -> *const c_char {
    (*listing).dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn fd_listing_entries(
    listing: *const FdListing,
    count: *mut usize,
) -> *const FdEntry {
    *count = (*listing).entries.len();
    (*listing).entries.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn fd_listing_free(listing: *mut FdListing) {
    take_back(listing);
}

#[no_mangle]
pub unsafe extern "C" fn fd_search_start(
    root: *const c_char,
    query: *const c_char,
    show_hidden: bool,
) -> *mut Search {
    let query = CStr::from_ptr(query).to_string_lossy();
    give(Search::start(path(root), &query, show_hidden))
}

#[no_mangle]
pub unsafe extern "C" fn fd_search_set_callback(
    search: *const Search,
    notify: FdNotifyFn,
    release: FdNotifyFn,
    ctx: *mut c_void,
) {
    (*search).set_notifier(Notifier::new(notify, release, ctx));
}

#[no_mangle]
pub unsafe extern "C" fn fd_search_finished(search: *const Search) -> bool {
    (*search).is_finished()
}

#[no_mangle]
pub unsafe extern "C" fn fd_search_count(search: *const Search) -> usize {
    (*search).count()
}

#[no_mangle]
pub unsafe extern "C" fn fd_search_results(search: *const Search, order: FdOrder) -> *mut FdListing {
    let mut entries = (*search).results();
    listing::sort(&mut entries, order.into());
    give(entries.into())
}

#[no_mangle]
pub unsafe extern "C" fn fd_search_free(search: *mut Search) {
    take_back(search);
}

#[no_mangle]
pub unsafe extern "C" fn fd_rename(from: *const c_char, to: *const c_char) -> i32 {
    ops::rename(path(from), path(to)).map_or_else(|e| error_code(&e), |()| 0)
}

#[no_mangle]
pub unsafe extern "C" fn fd_create(
    wanted: *const c_char,
    folder: bool,
    created: *mut *mut c_char,
) -> i32 {
    match ops::create(path(wanted), folder) {
        Ok(made) => {
            *created = give_path(&made);
            0
        }
        Err(e) => error_code(&e),
    }
}

#[no_mangle]
pub unsafe extern "C" fn fd_transfer(
    action: u32,
    from: *const *const c_char,
    to: *const *const c_char,
    count: usize,
    conflict: u32,
    copy_suffix: *const c_char,
) -> *mut Job {
    let action = if action == 1 { Action::Move } else { Action::Copy };
    let conflict = match conflict {
        1 => Conflict::Replace,
        2 => Conflict::Skip,
        3 => Conflict::Merge,
        _ => Conflict::KeepBoth,
    };
    let items = paths(from, count).into_iter().zip(paths(to, count)).collect();
    let suffix = CStr::from_ptr(copy_suffix).to_string_lossy().into_owned();
    give(ops::transfer(action, items, conflict, suffix))
}

#[no_mangle]
pub unsafe extern "C" fn fd_delete(list: *const *const c_char, count: usize) -> *mut Job {
    give(ops::delete(paths(list, count)))
}

#[no_mangle]
pub unsafe extern "C" fn fd_measure(list: *const *const c_char, count: usize) -> *mut Job {
    give(size::start(paths(list, count)))
}

#[no_mangle]
pub unsafe extern "C" fn fd_measured_size(dir: *const c_char) -> i64 {
    size::cached(path(dir)).map_or(-1, |s| s as i64)
}

#[no_mangle]
pub unsafe extern "C" fn fd_job_set_callback(
    job: *const Job,
    notify: FdNotifyFn,
    release: FdNotifyFn,
    ctx: *mut c_void,
) {
    (*job).set_notifier(Notifier::new(notify, release, ctx));
}

#[no_mangle]
pub unsafe extern "C" fn fd_job_progress(job: *const Job) -> FdProgress {
    let state = &(*job).0;
    // Read first: once it is true the other numbers are final.
    let finished = state.is_finished();
    let failures = state.failures.lock().unwrap().len();
    let results = state.results.lock().unwrap().len();
    FdProgress {
        bytes_done: state.bytes_done.load(Relaxed),
        bytes_total: state.bytes_total.load(Relaxed),
        items_done: state.items_done.load(Relaxed),
        items_total: state.items_total.load(Relaxed),
        failures,
        results,
        finished,
    }
}

#[no_mangle]
pub unsafe extern "C" fn fd_job_current(job: *const Job) -> *mut c_char {
    give_path(&(*job).0.current.lock().unwrap())
}

#[no_mangle]
pub unsafe extern "C" fn fd_job_failure(
    job: *const Job,
    index: usize,
    code: *mut i32,
) -> *mut c_char {
    let failures = (*job).0.failures.lock().unwrap();
    *code = failures[index].code;
    give_path(&failures[index].path)
}

#[no_mangle]
pub unsafe extern "C" fn fd_job_result(
    job: *const Job,
    index: usize,
    from: *mut *mut c_char,
    replaced: *mut bool,
) -> *mut c_char {
    let results = (*job).0.results.lock().unwrap();
    *from = give_path(&results[index].from);
    *replaced = results[index].replaced;
    give_path(&results[index].to)
}

#[no_mangle]
pub unsafe extern "C" fn fd_job_cancel(job: *const Job) {
    (*job).0.cancelled.store(true, Relaxed);
}

#[no_mangle]
pub unsafe extern "C" fn fd_job_free(job: *mut Job) {
    take_back(job);
}

#[no_mangle]
pub unsafe extern "C" fn fd_string_free(string: *mut c_char) {
    if !string.is_null() {
        drop(CString::from_raw(string));
    }
}

// MARK: Fuzzy matching & frecency (Command Palette)

#[repr(C)]
pub struct FdFuzzyMatch {
    pub index: usize,
    pub score: i32,
    pub positions: *const u32,
    pub positions_len: usize,
}

pub struct FdFuzzyResults {
    matches: Vec<FdFuzzyMatch>,
    _positions: Box<[u32]>,
}

#[no_mangle]
pub unsafe extern "C" fn fd_fuzzy_rank(
    query: *const c_char,
    candidates: *const *const c_char,
    base_scores: *const i32,
    count: usize,
    max_results: usize,
) -> *mut FdFuzzyResults {
    let query_str = CStr::from_ptr(query).to_string_lossy();
    let owned: Vec<std::borrow::Cow<'_, str>> = (0..count)
        .map(|i| CStr::from_ptr(*candidates.add(i)).to_string_lossy())
        .collect();
    let refs: Vec<&str> = owned.iter().map(|s| s.as_ref()).collect();
    let scores = if base_scores.is_null() || count == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(base_scores, count)
    };
    let ranked: Vec<FuzzyMatch> = fuzzy::rank(&query_str, &refs, scores, max_results);

    let total_pos: usize = ranked.iter().map(|m| m.positions.len()).sum();
    let mut pos_arena = Vec::with_capacity(total_pos);
    let mut ranges = Vec::with_capacity(ranked.len());
    for m in &ranked {
        let start = pos_arena.len();
        pos_arena.extend_from_slice(&m.positions);
        ranges.push((start, m.positions.len()));
    }
    let pos_arena = pos_arena.into_boxed_slice();
    let base_ptr = pos_arena.as_ptr();
    let matches = ranked
        .into_iter()
        .zip(ranges)
        .map(|(m, (start, len))| FdFuzzyMatch {
            index: m.index,
            score: m.score,
            positions: if len == 0 { std::ptr::null() } else { base_ptr.add(start) },
            positions_len: len,
        })
        .collect();
    give(FdFuzzyResults { matches, _positions: pos_arena })
}

#[no_mangle]
pub unsafe extern "C" fn fd_fuzzy_results_entries(
    results: *const FdFuzzyResults,
    count: *mut usize,
) -> *const FdFuzzyMatch {
    *count = (*results).matches.len();
    (*results).matches.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn fd_fuzzy_results_free(results: *mut FdFuzzyResults) {
    take_back(results);
}

#[no_mangle]
pub extern "C" fn fd_frecency_score(visits: u32, age_seconds: i64) -> i32 {
    fuzzy::frecency_score(visits, age_seconds)
}

// MARK: Batch rename planning & execution

#[repr(C)]
pub struct FdBatchRenameOptions {
    pub mode: u32, // 0 = replace, 1 = add, 2 = format
    pub primary: *const c_char,
    pub secondary: *const c_char,
    pub start_number: i64,
    pub padding: u32,
    pub after_name: bool,
    pub case_sensitive: bool,
}

#[repr(C)]
pub struct FdPlannedRename {
    pub from: *const c_char,
    pub to: *const c_char,
    pub new_name: *const c_char,
    pub unchanged: bool,
    pub conflict: u32,
}

pub struct FdBatchPlan {
    entries: Vec<FdPlannedRename>,
    _strings: Vec<CString>,
}

fn c_str_opt(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
    }
}

#[no_mangle]
pub unsafe extern "C" fn fd_batch_rename_plan(
    list: *const *const c_char,
    is_dirs: *const bool,
    count: usize,
    options: FdBatchRenameOptions,
) -> *mut FdBatchPlan {
    let items: Vec<(PathBuf, bool)> = (0..count)
        .map(|i| (path(*list.add(i)).to_owned(), *is_dirs.add(i)))
        .collect();
    let mode = match options.mode {
        1 => BatchMode::Add {
            text: c_str_opt(options.primary),
            after_name: options.after_name,
        },
        2 => BatchMode::Format {
            base_name: c_str_opt(options.primary),
            start_number: options.start_number,
            padding: options.padding,
            after_name: options.after_name,
        },
        _ => BatchMode::Replace {
            find: c_str_opt(options.primary),
            replace: c_str_opt(options.secondary),
            case_sensitive: options.case_sensitive,
        },
    };

    let planned: Vec<PlannedRename> = batch_rename::plan(&items, &mode);
    let mut strings = Vec::with_capacity(planned.len() * 3);
    let entries = planned
        .into_iter()
        .map(|p| {
            let from_c = c_string(p.from.as_os_str().as_bytes());
            let to_c = c_string(p.to.as_os_str().as_bytes());
            let name_c = c_string(p.new_name.as_bytes());
            let entry = FdPlannedRename {
                from: from_c.as_ptr(),
                to: to_c.as_ptr(),
                new_name: name_c.as_ptr(),
                unchanged: p.unchanged,
                conflict: p.conflict as u32,
            };
            strings.push(from_c);
            strings.push(to_c);
            strings.push(name_c);
            entry
        })
        .collect();
    give(FdBatchPlan { entries, _strings: strings })
}

#[no_mangle]
pub unsafe extern "C" fn fd_batch_plan_entries(
    plan: *const FdBatchPlan,
    count: *mut usize,
) -> *const FdPlannedRename {
    *count = (*plan).entries.len();
    (*plan).entries.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn fd_batch_plan_free(plan: *mut FdBatchPlan) {
    take_back(plan);
}

#[no_mangle]
pub unsafe extern "C" fn fd_batch_rename_apply(
    from: *const *const c_char,
    to: *const *const c_char,
    count: usize,
    failed_path: *mut *mut c_char,
) -> i32 {
    let pairs: Vec<(PathBuf, PathBuf)> = paths(from, count)
        .into_iter()
        .zip(paths(to, count))
        .collect();
    match batch_rename::apply(&pairs) {
        Ok(_) => 0,
        Err((path, err)) => {
            if !failed_path.is_null() {
                *failed_path = give_path(&path);
            }
            error_code(&err)
        }
    }
}
