//! With FOUND_TIMING set to a number of milliseconds, every turn of the main
//! thread that takes longer is printed, in the same words as the Swift app
//! uses, so the same scripts can read both. Otherwise nothing is installed.
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_core_foundation::{
    CFRunLoop, CFRunLoopActivity, CFRunLoopObserver, kCFRunLoopCommonModes,
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant, SystemTime},
};

fn cpu() -> Duration {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `t` outlives the call.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}
fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.
}
fn say(what: std::fmt::Arguments) {
    let now = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default();
    eprintln!("[timing] @{:.4} {what}", now.as_secs_f64())
}
static ON: AtomicBool = AtomicBool::new(false);
/// Run `work` and, while timing, say how long this part of a turn took.
pub fn part<T>(name: &str, work: impl FnOnce() -> T) -> T {
    if !ON.load(Relaxed) {
        return work();
    }
    let since = Instant::now();
    let done = work();
    say(format_args!("{name}: {:.2} ms", ms(since.elapsed())));
    done
}
pub fn start() {
    let Some(least) = std::env::var("FOUND_TIMING")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
    else {
        return;
    };
    ON.store(true, Relaxed);
    let began = Instant::now();
    let turn = Rc::new(Cell::new(Some((began, cpu()))));
    let wake = {
        let turn = turn.clone();
        move |_: *mut CFRunLoopObserver, _: CFRunLoopActivity| {
            if turn.get().is_none() {
                turn.set(Some((Instant::now(), cpu())))
            }
        }
    };
    let seen = Cell::new(false);
    let sleep = move |_: *mut CFRunLoopObserver, _: CFRunLoopActivity| {
        if let Some((since, used)) = turn.take() {
            let took = ms(since.elapsed());
            let used = ms(cpu().saturating_sub(used));
            if took >= least {
                say(format_args!(
                    "turn: {took:.2} ms (cpu={used:.2} work={took:.2} commit=0.00)"
                ))
            }
        }
        if !seen.get()
            && let Some(main) = MainThreadMarker::new()
            && NSApplication::sharedApplication(main)
                .windows()
                .iter()
                .any(|w| w.isVisible() && w.frame().size.width > 200.)
        {
            seen.set(true);
            say(format_args!(
                "LaunchToFirstWindow: {:.2} ms",
                ms(began.elapsed())
            ))
        }
    };
    let waking = CFRunLoopActivity::AfterWaiting
        | CFRunLoopActivity::BeforeTimers
        | CFRunLoopActivity::BeforeSources;
    observe(waking, isize::MIN, wake);
    observe(CFRunLoopActivity::BeforeWaiting, isize::MAX, sleep);
}
fn observe(
    when: CFRunLoopActivity,
    order: isize,
    act: impl Fn(*mut CFRunLoopObserver, CFRunLoopActivity) + 'static,
) {
    let block = RcBlock::new(act);
    // SAFETY: the observer keeps its own copy of the block and, being added to
    // the main run loop, calls it on the main thread only, where it was made.
    let observer =
        unsafe { CFRunLoopObserver::with_handler(None, when.0, true, order, Some(&block)) };
    if let Some(main) = CFRunLoop::main() {
        // SAFETY: a constant of the system.
        main.add_observer(observer.as_deref(), unsafe { kCFRunLoopCommonModes })
    }
}
