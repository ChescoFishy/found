//! Work that takes a while. A job runs on its own thread; the app can subscribe
//! to push notifications or inspect progress, and cancel it at any time. Dropping
//! the handle cancels it.

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Our own error codes, kept clear of the operating system's (which are > 0).
pub const ERROR_UNKNOWN: i32 = -1;
pub const ERROR_INTO_ITSELF: i32 = -2;
pub const ERROR_REPLACES_SOURCE: i32 = -3;
pub const ERROR_UNSUPPORTED_FILE: i32 = -4;
/// Something else is there now than when it was asked for.
pub const ERROR_CHANGED: i32 = -5;

/// Push callback into the host app, with an explicit release hook so what it
/// holds lives exactly as long as the job needs it.
pub struct Notifier {
    notify: extern "C" fn(*mut c_void),
    release: extern "C" fn(*mut c_void),
    ctx: *mut c_void,
}

unsafe impl Send for Notifier {}
unsafe impl Sync for Notifier {}

impl Notifier {
    /// # Safety
    /// Both functions may be called from any thread, `notify` as often as the
    /// job likes and `release` once, after which `ctx` is not used again.
    pub unsafe fn new(
        notify: extern "C" fn(*mut c_void),
        release: extern "C" fn(*mut c_void),
        ctx: *mut c_void,
    ) -> Self {
        Self { notify, release, ctx }
    }

    pub fn fire(&self) {
        (self.notify)(self.ctx);
    }
}

impl Drop for Notifier {
    fn drop(&mut self) {
        (self.release)(self.ctx);
    }
}

/// The number that crosses to the app: the system's own when there is one.
pub fn error_code(error: &std::io::Error) -> i32 {
    const EEXIST: i32 = 17;
    error.raw_os_error().unwrap_or(match error.kind() {
        std::io::ErrorKind::AlreadyExists => EEXIST,
        _ => ERROR_UNKNOWN,
    })
}

#[derive(Clone, Debug)]
pub struct Failure {
    pub path: PathBuf,
    pub code: i32,
}

#[derive(Clone, Debug)]
pub struct Done {
    pub from: PathBuf,
    pub to: PathBuf,
    /// Something else was overwritten, so this cannot be undone by moving back.
    pub replaced: bool,
}

pub struct State {
    pub cancelled: AtomicBool,
    pub finished: AtomicBool,
    pub bytes_done: AtomicU64,
    pub bytes_total: AtomicU64,
    pub items_done: AtomicU64,
    pub items_total: AtomicU64,
    pub current: Mutex<PathBuf>,
    pub failures: Mutex<Vec<Failure>>,
    pub results: Mutex<Vec<Done>>,
    /// Source folders removed after a merge. The destination already existed
    /// and must never be moved wholesale by undo.
    pub merged: Mutex<Vec<(PathBuf, PathBuf)>>,
    notifier: Mutex<(Option<Notifier>, Option<Instant>)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            bytes_done: AtomicU64::new(0),
            bytes_total: AtomicU64::new(0),
            items_done: AtomicU64::new(0),
            items_total: AtomicU64::new(0),
            current: Mutex::default(),
            failures: Mutex::default(),
            results: Mutex::default(),
            merged: Mutex::default(),
            notifier: Mutex::new((None, None)),
        }
    }
}

impl State {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Relaxed)
    }

    /// Once true, everything else in the state is final.
    pub fn is_finished(&self) -> bool {
        self.finished.load(Acquire)
    }

    pub fn fail(&self, path: &Path, error: &std::io::Error) {
        self.fail_with(path, error_code(error));
    }

    pub fn fail_with(&self, path: &Path, code: i32) {
        self.failures.lock().unwrap().push(Failure { path: path.to_owned(), code });
    }

    pub fn set_notifier(&self, notifier: Notifier) {
        let mut guard = self.notifier.lock().unwrap();
        let already_finished = self.is_finished();
        if already_finished {
            notifier.fire();
        }
        guard.0 = Some(notifier);
    }

    /// Notify at most once per `min_interval` to coalesce high-frequency ticks.
    pub fn notify_throttled(&self, min_interval: Duration) {
        let mut guard = self.notifier.lock().unwrap();
        let (ref notifier, ref mut last_sent) = *guard;
        let now = Instant::now();
        if let Some(last) = *last_sent {
            if now.duration_since(last) < min_interval {
                return;
            }
        }
        if let Some(notifier) = notifier {
            *last_sent = Some(now);
            notifier.fire();
        }
    }

    /// Notify immediately (used on completion and item milestones).
    pub fn notify_now(&self) {
        let mut guard = self.notifier.lock().unwrap();
        let (ref notifier, ref mut last_sent) = *guard;
        if let Some(notifier) = notifier {
            *last_sent = Some(Instant::now());
            notifier.fire();
        }
    }
}

pub struct Job(pub Arc<State>);

impl Job {
    pub fn start(work: impl FnOnce(&State) + Send + 'static) -> Job {
        let state = Arc::new(State::default());
        let shared = state.clone();
        std::thread::spawn(move || {
            if catch_unwind(AssertUnwindSafe(|| work(&shared))).is_err() {
                shared.fail_with(Path::new(""), ERROR_UNKNOWN);
            }
            shared.finished.store(true, Release);
            shared.notify_now();
        });
        Job(state)
    }

    pub fn set_notifier(&self, notifier: Notifier) {
        self.0.set_notifier(notifier);
    }

    #[cfg(test)]
    pub fn wait(&self) {
        while !self.0.is_finished() {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.0.cancelled.store(true, Relaxed);
    }
}
