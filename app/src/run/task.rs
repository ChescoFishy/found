//! A command that runs in the shell of the user, in a terminal of its own that
//! nobody sees. That way it says things as they happen, and all of it ends
//! when the terminal is closed, also if Found is gone.
use super::log::{COLUMNS, Log};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::{CommandExt, ExitStatusExt},
    },
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

/// Said while it runs, and once at the end.
pub enum News {
    More,
    /// The number it ended with, or nothing if a signal ended it.
    Over(Option<i32>),
}
pub struct Task {
    leader: libc::pid_t,
    terminal: File,
    /// Its number may belong to another process from then on.
    over: Arc<Mutex<bool>>,
}
fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}
/// Both ends of a terminal: the one Found reads and the one of the command.
fn terminal() -> io::Result<(File, OwnedFd)> {
    let (mut ours, mut theirs) = (-1, -1);
    let mut size = libc::winsize {
        ws_row: 40,
        ws_col: COLUMNS as u16,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let none = std::ptr::null_mut();
    // SAFETY: both numbers and the size outlive the call. What it opens belongs
    // to nobody else yet.
    unsafe {
        check(libc::openpty(
            &mut ours,
            &mut theirs,
            none,
            std::ptr::null_mut(),
            &mut size,
        ))?;
        let ends = (File::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs));
        for end in [ours, theirs] {
            check(libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC))?;
        }
        Ok(ends)
    }
}
/// The shell and how it is told to run one command as if someone had typed it.
/// zsh only reads .zshrc, where tools like nvm are set up, if it is interactive.
fn shell(own: Option<OsString>) -> (OsString, &'static [&'static str]) {
    let own = own.unwrap_or_default();
    match Path::new(&own).file_name().and_then(OsStr::to_str) {
        Some("bash" | "fish") => (own, &["-l", "-c"]),
        Some("zsh") => (own, &["-l", "-i", "-c"]),
        _ => ("/bin/zsh".into(), &["-l", "-i", "-c"]),
    }
}
impl Task {
    pub fn start(
        command: &str,
        dir: &Path,
        log: Arc<Mutex<Log>>,
        news: async_channel::Sender<News>,
    ) -> io::Result<Self> {
        let (terminal, theirs) = terminal()?;
        let (shell, how) = shell(std::env::var_os("SHELL"));
        let mut all = Command::new(shell);
        all.args(how)
            .arg(command)
            .current_dir(dir)
            // It can't move around in what it has written, and doesn't try then.
            .env("TERM", "dumb")
            .env("NO_COLOR", "1")
            .env("TERM_PROGRAM", "Found")
            .stdin(Stdio::from(theirs.try_clone()?))
            .stdout(Stdio::from(theirs.try_clone()?))
            .stderr(Stdio::from(theirs));
        // SAFETY: only two calls that are allowed between fork and exec.
        unsafe {
            all.pre_exec(|| {
                check(libc::setsid())?;
                check(libc::ioctl(0, libc::TIOCSCTTY as libc::c_ulong, 0))?;
                Ok(())
            });
        }
        let mut child = all.spawn()?;
        // Its end is only open there from now on, so reading stops with it.
        drop(all);
        let leader = child.id() as libc::pid_t;
        let over = Arc::new(Mutex::new(false));
        let mut from = terminal.try_clone()?;
        let done = over.clone();
        std::thread::spawn(move || {
            let mut bytes = [0; 16 << 10];
            loop {
                match from.read(&mut bytes) {
                    Ok(0) => break,
                    Ok(n) => {
                        log.lock().unwrap().read(&bytes[..n]);
                        // One that is still waiting to be heard says it all.
                        let _ = news.try_send(News::More);
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            // Wait without taking its number away, which only then can be used
            // for another one.
            // SAFETY: zero is a value for all of its fields.
            let mut about: libc::siginfo_t = unsafe { std::mem::zeroed() };
            let how = libc::WEXITED | libc::WNOWAIT;
            loop {
                // SAFETY: `about` outlives the call.
                let result = unsafe { libc::waitid(libc::P_PID, leader as _, &mut about, how) };
                if result == 0 || io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                    break;
                }
            }
            let status = {
                let mut done = done.lock().unwrap();
                *done = true;
                child.wait()
            };
            log.lock().unwrap().close();
            let code = status.ok().filter(|s| s.signal().is_none());
            let _ = news.send_blocking(News::Over(code.and_then(|s| s.code())));
        });
        Ok(Self {
            leader,
            terminal,
            over,
        })
    }
    /// Tell it, and all it has started, to end: as ⌃C does, or harder.
    pub fn signal(&self, signal: libc::c_int) {
        let over = self.over.lock().unwrap();
        if *over {
            return;
        }
        // SAFETY: neither touches memory. While `over` is held the number of
        // the shell is still its own.
        unsafe {
            let front = libc::tcgetpgrp(self.terminal.as_raw_fd());
            if front > 1 {
                libc::killpg(front, signal);
            }
            // The shell would end before what it waits for.
            if front != self.leader && (front <= 1 || signal != libc::SIGINT) {
                libc::killpg(self.leader, signal);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    struct Going {
        task: Task,
        log: Arc<Mutex<Log>>,
        news: async_channel::Receiver<News>,
    }
    fn start(command: &str) -> Going {
        let log = Arc::new(Mutex::new(Log::default()));
        let (tx, news) = async_channel::bounded(2);
        let task = Task::start(command, Path::new("/private/tmp"), log.clone(), tx).unwrap();
        Going { task, log, news }
    }
    impl Going {
        fn until(&self, done: impl Fn(&str) -> bool) {
            let start = Instant::now();
            while !done(&self.log.lock().unwrap().text()) {
                assert!(start.elapsed() < Duration::from_secs(20), "too slow");
                std::thread::sleep(Duration::from_millis(10))
            }
        }
        fn end(&self) -> Option<i32> {
            let start = Instant::now();
            loop {
                match self.news.try_recv() {
                    Ok(News::Over(code)) => return code,
                    _ => assert!(start.elapsed() < Duration::from_secs(20), "never ends"),
                }
                std::thread::sleep(Duration::from_millis(10))
            }
        }
    }
    fn lives(pid: i32) -> bool {
        unsafe { libc::kill(pid, 0) == 0 }
    }
    #[::core::prelude::v1::test]
    fn it_runs_where_it_should_and_says_how_it_ended() {
        let one = start("pwd; test -t 1 && echo terminal; exit 3");
        assert_eq!(one.end(), Some(3));
        let text = one.log.lock().unwrap().text();
        assert!(text.contains("/private/tmp\nterminal\n"), "{text}");
        assert_eq!(start("true").end(), Some(0));
        assert_eq!(start("no-such-command-anywhere").end(), Some(127));
    }
    #[::core::prelude::v1::test]
    fn what_it_says_comes_as_it_is_said() {
        let one = start("echo one; sleep 30");
        one.until(|text| text.contains("one"));
        one.task.signal(libc::SIGKILL);
        one.end();
    }
    #[::core::prelude::v1::test]
    fn stopping_reaches_what_it_started() {
        let one = start("sh -c 'echo pid $$; sleep 300'; echo after");
        one.until(|text| text.contains("pid ") && text.ends_with('\n'));
        let text = one.log.lock().unwrap().text();
        let pid = text.split("pid ").nth(1).unwrap().trim().parse().unwrap();
        assert!(lives(pid));
        one.task.signal(libc::SIGINT);
        assert_ne!(one.end(), Some(0));
        assert!(!lives(pid), "{pid} is still there");
        // Nothing happens to whoever has the number now.
        one.task.signal(libc::SIGKILL);
    }
    #[::core::prelude::v1::test]
    fn one_that_will_not_stop_can_be_made_to() {
        let one = start("sh -c 'trap \"\" INT TERM; echo pid $$; while :; do sleep 1; done'");
        one.until(|text| text.contains("pid ") && text.ends_with('\n'));
        one.task.signal(libc::SIGINT);
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            one.news
                .try_recv()
                .map_or(true, |n| matches!(n, News::More))
        );
        one.task.signal(libc::SIGKILL);
        assert_ne!(one.end(), Some(0));
    }
    #[::core::prelude::v1::test]
    fn shells_that_are_not_known_are_left_alone() {
        let named = |s: &str| shell(Some(s.into())).0;
        assert_eq!(named("/opt/homebrew/bin/fish"), "/opt/homebrew/bin/fish");
        assert_eq!(named("/bin/tcsh"), "/bin/zsh");
        assert_eq!(shell(None).0, "/bin/zsh");
    }
}
