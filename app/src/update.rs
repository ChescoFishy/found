//! Found keeps itself up to date: once a day it looks for a new release on
//! GitHub, and with a click it fetches, checks and installs it. One state for
//! all windows; the sheet and the card in the corner only show it.
use super::*;
use std::{
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
};
mod feed;
pub use feed::bundle;
mod sheet;
use feed::{Release, Trouble};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The sheet, as `panel` calls it.
pub const PANEL: &str = "Software Update";
const DAY: u64 = 24 * 60 * 60;

#[derive(Clone, Default)]
enum State {
    #[default]
    Idle,
    Asking,
    /// There is nothing newer.
    Newest,
    /// Local developer build: never auto-updates over itself.
    Developer,
    Found(Release),
    /// How many bytes are here.
    Loading(Release, u64),
    /// Fetched and checked: the new app, and the one it takes the place of.
    Ready(Release, PathBuf, PathBuf),
    Failed(Trouble, Option<Release>),
}
#[derive(Default)]
pub struct Updates {
    state: State,
    /// Someone waits for the answer. When it is only the daily look, there is
    /// nothing to say unless there is something new.
    asked: bool,
    /// Whether the corner of the windows mentions it.
    card: bool,
    /// An answer that comes after the next question is not one to it.
    turn: u64,
    stop: Arc<AtomicBool>,
}
impl Global for Updates {}

/// A state of an update that nobody released, for pictures.
#[cfg(feature = "snapshots")]
pub fn pretend(what: &str, cx: &mut App) {
    let release = feed::pretend();
    let half = release.size / 2;
    let all = cx.global_mut::<Updates>();
    all.card = what == "card";
    all.state = match what {
        "update" | "card" => State::Found(release),
        "loading" => State::Loading(release, half),
        "ready" => State::Ready(release, PathBuf::new(), PathBuf::new()),
        "failed" => State::Failed(Trouble::Silence(String::new()), Some(release)),
        _ => State::Newest,
    }
}

fn now() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs())
}
/// A clock that was set back must not put the next look off for years.
fn is_due(last: u64, now: u64) -> bool {
    last > now || now - last >= DAY
}
/// Run what waits on a thread of its own; gpui needs its threads for drawing.
fn aside<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> async_channel::Receiver<T> {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || drop(tx.try_send(objc2::rc::autoreleasepool(|_| work()))));
    rx
}
/// Developer builds never install release updates over themselves unless an
/// explicit local feed (`FOUND_UPDATE_FEED` in debug builds) is configured.
pub fn is_disabled() -> bool {
    platform::is_developer_build() && feed::elsewhere().is_none()
}
/// Look once a day for as long as Found is open.
pub fn start(cx: &mut App) {
    // Neither a test, a developer build, nor an app that is only being built
    // should ask GitHub.
    let apart = (std::env::var_os("FOUND_DATA").is_some() || platform::is_developer_build())
        && feed::elsewhere().is_none();
    if apart || feed::bundle().is_err() {
        return;
    }
    cx.spawn(async move |cx| {
        let mut pause = Duration::from_secs(8);
        loop {
            cx.background_executor().timer(pause).await;
            pause = Duration::from_secs(60 * 60);
            cx.update(|cx| {
                let s = cx.global::<Settings>();
                if !s.no_updates && s.welcome.is_none() && is_due(s.looked, now()) {
                    check(false, cx)
                }
            })
        }
    })
    .detach()
}
/// What is known about updates, in a few words.
pub enum Standing {
    /// One waits for a click.
    New(String),
    Newest,
    Unknown,
}
pub fn standing(cx: &App) -> Standing {
    match &cx.global::<Updates>().state {
        State::Found(r) => Standing::New(locale::trf("Found %@ is available", &[&r.version])),
        State::Ready(r, ..) => Standing::New(locale::trf("Found %@ is ready", &[&r.version])),
        State::Loading(r, _) => Standing::New(locale::trf("Downloading Found %@", &[&r.version])),
        State::Newest => Standing::Newest,
        _ => Standing::Unknown,
    }
}
/// Whether what is newest should be offered to someone who did not ask.
fn is_wanted(release: &Release, skipped: &str, macos: &str, asked: bool) -> bool {
    feed::is_newer(&release.version, VERSION)
        && !feed::is_newer(&release.macos, macos)
        && (asked || release.version != skipped)
}
fn check(asked: bool, cx: &mut App) {
    if is_disabled() {
        let all = cx.global_mut::<Updates>();
        all.asked = asked;
        all.card = false;
        all.state = if asked { State::Developer } else { State::Idle };
        return;
    }
    let all = cx.global_mut::<Updates>();
    all.asked |= asked;
    match all.state {
        // It is already at it, or already knows.
        State::Asking | State::Loading(..) | State::Ready(..) => return,
        _ => {}
    }
    all.asked = asked;
    all.card &= !asked;
    all.turn += 1;
    all.state = State::Asking;
    let turn = all.turn;
    let answer = aside(feed::latest);
    cx.spawn(async move |cx| {
        let answer = answer.recv().await;
        cx.update(|cx| {
            if cx.global::<Updates>().turn != turn {
                return;
            }
            let Ok(answer) = answer else {
                let all = cx.global_mut::<Updates>();
                all.state = if all.asked {
                    State::Failed(Trouble::Nonsense, None)
                } else {
                    State::Idle
                };
                return;
            };
            if answer.is_ok() {
                let s = cx.global_mut::<Settings>();
                s.looked = now();
                s.store()
            }
            let skipped = cx.global::<Settings>().skipped.clone();
            let watched = is_watched(cx);
            let all = cx.global_mut::<Updates>();
            all.state = match answer {
                Ok(r) if is_wanted(&r, &skipped, &platform::macos(), all.asked) => {
                    all.card = !watched;
                    State::Found(r)
                }
                Err(e) if all.asked => State::Failed(e, None),
                Ok(_) if all.asked => State::Newest,
                _ => State::Idle,
            }
        })
    })
    .detach()
}
/// Fetch the release that was found.
fn fetch(cx: &mut App) {
    if is_disabled() {
        return;
    }
    let app = feed::bundle();
    let all = cx.global_mut::<Updates>();
    let release = match &all.state {
        State::Found(r) | State::Failed(_, Some(r)) => r.clone(),
        _ => return,
    };
    all.card = false;
    let app = match app {
        Ok(app) => app,
        Err(e) => return all.state = State::Failed(e, Some(release)),
    };
    all.turn += 1;
    all.state = State::Loading(release.clone(), 0);
    all.stop = Default::default();
    let (turn, stop) = (all.turn, all.stop.clone());
    let (tx, progress) = async_channel::bounded(1);
    let result = aside({
        let (release, app) = (release.clone(), app.clone());
        move || {
            feed::fetch(&release, &app, &stop, |n| {
                let _ = tx.force_send(n);
            })
        }
    });
    cx.spawn(async move |cx| {
        while let Ok(n) = progress.recv().await {
            cx.update(|cx| {
                if let State::Loading(_, got) = &mut cx.global_mut::<Updates>().state {
                    *got = n
                }
            })
        }
        let result = result.recv().await;
        cx.update(|cx| {
            let all = cx.global_mut::<Updates>();
            if all.turn != turn {
                return;
            }
            all.state = match result {
                Ok(Ok(new)) => State::Ready(release, new, app),
                Ok(Err(Trouble::Stopped)) => State::Found(release),
                Ok(Err(e)) => State::Failed(e, Some(release)),
                Err(_) => State::Failed(Trouble::Fake, Some(release)),
            };
            // Who looks at it wants it to go on; anybody else is asked first.
            if is_watched(cx) && !is_busy(cx) {
                install(cx)
            } else if !is_watched(cx) {
                cx.global_mut::<Updates>().card = true
            }
        })
    })
    .detach()
}
fn any(cx: &mut App, test: impl Fn(&Browser) -> bool) -> bool {
    let windows = cx.windows().into_iter();
    let mut windows = windows.filter_map(|w| w.downcast::<Browser>());
    windows.any(|w| w.read(cx).is_ok_and(&test))
}
fn is_watched(cx: &mut App) -> bool {
    any(cx, |app| app.panel == PANEL)
}
/// Files are on their way, or a question about them is open.
fn is_busy(cx: &mut App) -> bool {
    cx.global::<jobs::Jobs>().is_busy()
        || projects::is_busy(cx)
        || any(cx, |app| app.panel == "Confirm")
}
/// Put the new app in the place of this one, quit, and open it.
fn install(cx: &mut App) {
    if is_disabled() || is_busy(cx) {
        return;
    }
    let all = cx.global_mut::<Updates>();
    let State::Ready(release, new, app) = all.state.clone() else {
        return;
    };
    // `new` is in the folder it was unpacked to, in the one for all of this.
    let folder = new.ancestors().nth(2).expect("it was made there");
    let done = feed::swap(&new, &app).and_then(|()| {
        feed::reopen(&app, folder).map_err(|e| {
            // Better the old app that is open than none.
            let _ = feed::swap(&new, &app);
            Trouble::Refused(e.to_string())
        })
    });
    match done {
        Ok(()) => menu::quit(cx),
        Err(e) => {
            feed::clear(folder);
            all.state = State::Failed(e, Some(release))
        }
    }
}

impl Browser {
    /// The commands about updates. False if this is not one of them.
    pub fn update_command(&mut self, cmd: &str, w: &mut Window, cx: &mut Cx) -> bool {
        match cmd {
            "Check for Updates" => {
                self.leave_field(w, cx);
                self.panel = PANEL;
                check(true, cx)
            }
            "See Update" => {
                self.leave_field(w, cx);
                self.panel = PANEL;
                cx.global_mut::<Updates>().card = false
            }
            // Until the next day, or until someone asks.
            "Hide Update" => cx.global_mut::<Updates>().card = false,
            "Skip This Version" => {
                let all = cx.global_mut::<Updates>();
                if let State::Found(r) = all.state.clone() {
                    all.state = State::Idle;
                    all.card = false;
                    self.set(cx, |s| s.skipped = r.version)
                }
                self.dismiss(w, cx)
            }
            "Install and Relaunch" => fetch(cx),
            "Relaunch Now" => cx.defer(install),
            "Stop Update" => cx.global::<Updates>().stop.store(true, Relaxed),
            "Open Download Page" => {
                platform::visit(feed::PAGE);
                self.dismiss(w, cx)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release(version: &str, macos: &str) -> Release {
        let json = serde_json::json!({"version": version, "macos": macos, "notes": {},
            "url": "", "size": 1, "sha256": "", "signature": ""});
        serde_json::from_value(json).unwrap()
    }
    #[::core::prelude::v1::test]
    fn a_look_is_due_once_a_day() {
        assert!(is_due(0, 1_800_000_000));
        assert!(!is_due(1000, 1000 + DAY - 1) && is_due(1000, 1000 + DAY));
        assert!(is_due(2000, 1000), "the clock was set back");
    }
    #[::core::prelude::v1::test]
    fn only_what_is_new_and_runs_here_is_offered() {
        let new = release("99.0.0", "14.0");
        assert!(is_wanted(&new, "", "14.0.0", false));
        assert!(!is_wanted(&new, "", "13.7.1", true));
        assert!(!is_wanted(&release(VERSION, "14.0"), "", "26.1.0", true));
        assert!(!is_wanted(&release("0.0.1", "14.0"), "", "26.1.0", true));
        // Skipped is skipped, until someone asks or there is a newer one.
        assert!(!is_wanted(&new, "99.0.0", "14.0.0", false));
        assert!(is_wanted(&new, "99.0.0", "14.0.0", true));
        assert!(is_wanted(&new, "98.0.0", "14.0.0", false));
    }
}
