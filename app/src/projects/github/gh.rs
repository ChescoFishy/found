//! The only way to GitHub: its own program, `gh`, with the login it keeps.
//! Found never sees a token. What someone typed goes in as JSON through the
//! standard input, so no title and no branch can become an option.
use super::*;
use archive::Stop;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    os::unix::process::{CommandExt, ExitStatusExt},
    process::{Command, ExitStatus, Stdio},
};

/// How long an answer may take, and how much of one is read.
const PATIENCE: Duration = Duration::from_secs(30);
const MOST: usize = 8 * 1024 * 1024;
/// Uploading or downloading a whole repository.
pub const TRANSFER: Duration = Duration::from_secs(60 * 60);
/// Where to get `gh`, and what to write in Terminal to sign in.
pub const DOWNLOAD: &str = "https://cli.github.com";
pub const SIGN_IN: &str = "gh auth login --hostname github.com --web";

/// Why GitHub did not do it.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// There is no `gh` on this Mac.
    Missing,
    SignedOut,
    /// It is not there, or this account may not see it. GitHub does not tell.
    Hidden,
    /// Seen, but not allowed. With what GitHub said.
    Forbidden(String),
    Offline,
    Limited,
    Slow,
    /// A change was asked for and nobody knows whether it was made.
    Unsure,
    /// Whoever asked has gone away.
    Stopped,
    Said(String),
}
impl Trouble {
    pub fn title(&self) -> String {
        tr(match self {
            Self::Missing => "GitHub CLI is not installed",
            Self::SignedOut => "Not signed in to GitHub",
            Self::Hidden => "GitHub does not show this to your account",
            Self::Forbidden(_) => "Your GitHub account is not allowed to do this",
            Self::Offline => "GitHub can’t be reached",
            Self::Limited => "GitHub asks to wait a while",
            Self::Slow => "GitHub took too long to answer",
            Self::Unsure => "GitHub did not confirm it",
            Self::Stopped => "Stopped",
            Self::Said(_) => "GitHub could not do this",
        })
    }
    pub fn detail(&self) -> String {
        match self {
            Self::Missing => tr(
                "Found talks to GitHub through its command line tool, gh, and uses the account you sign in with there. Install it and try again.",
            ),
            Self::SignedOut => tr(
                "Sign in once in Terminal with GitHub’s own tool. Found never sees your password or token.",
            ),
            Self::Hidden => tr(
                "The repository is private, was renamed or does not exist. Check which account you are signed in with, or open it in the browser.",
            ),
            Self::Forbidden(said) | Self::Said(said) => said.clone(),
            Self::Offline => tr("Check your internet connection and try again."),
            Self::Limited => {
                tr("Too many requests in a short time. This usually passes within the hour.")
            }
            Self::Slow => tr("The connection may be slow, or GitHub may be having problems."),
            Self::Unsure => {
                tr("It may have been done anyway. Look on GitHub before you try again.")
            }
            Self::Stopped => String::new(),
        }
    }
    pub fn icon(&self) -> &'static str {
        match self {
            Self::Missing => "shippingbox",
            Self::SignedOut => "person.crop.circle",
            Self::Hidden | Self::Forbidden(_) => "lock",
            Self::Offline => "wifi.slash",
            Self::Limited | Self::Slow | Self::Unsure => "clock",
            Self::Stopped | Self::Said(_) => "exclamationmark.triangle",
        }
    }
    /// In one text, for where there is only room for that.
    pub fn told(&self) -> String {
        match self {
            Self::Said(said) if !said.is_empty() => said.clone(),
            _ => [self.title(), self.detail()].join("\n").trim().to_owned(),
        }
    }
}

/// A repository on GitHub. Both halves are known to be harmless in a path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Slug {
    pub owner: String,
    pub name: String,
}
impl Slug {
    pub fn new(owner: &str, name: &str) -> Option<Self> {
        (is_login(owner) && is_name(name)).then(|| Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }
    /// From “owner/name”, as GitHub writes it.
    pub fn full(text: &str) -> Option<Self> {
        let (owner, name) = text.split_once('/')?;
        Self::new(owner, name)
    }
    /// From the address of a remote, in any of the ways Git takes it.
    pub fn of(remote: &str) -> Option<Self> {
        let web = git::web_url(remote.trim())?;
        let url = url::Url::parse(&web).ok()?;
        let host = url.host_str()?.to_ascii_lowercase();
        if !matches!(
            host.as_str(),
            "github.com" | "www.github.com" | "ssh.github.com"
        ) {
            return None;
        }
        let mut parts = url.path_segments()?.filter(|s| !s.is_empty());
        let (owner, name) = (parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        Self::new(owner, name.strip_suffix(".git").unwrap_or(name))
    }
    pub fn api(&self) -> String {
        format!("repos/{}/{}", self.owner, self.name)
    }
    pub fn web(&self) -> String {
        format!("https://github.com/{}/{}", self.owner, self.name)
    }
    /// As a remote, the way this Mac talks to GitHub.
    pub fn remote(&self, ssh: bool) -> String {
        if ssh {
            format!("git@github.com:{}/{}.git", self.owner, self.name)
        } else {
            format!("{}.git", self.web())
        }
    }
    /// GitHub does not tell large from small letters.
    pub fn is(&self, other: &Self) -> bool {
        self.owner.eq_ignore_ascii_case(&other.owner) && self.name.eq_ignore_ascii_case(&other.name)
    }
}
impl std::fmt::Display for Slug {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}
/// The name of a person or an organization.
pub fn is_login(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
/// What GitHub takes as the name of a repository.
pub fn is_name(s: &str) -> bool {
    (1..=100).contains(&s.len())
        && !matches!(s, "." | "..")
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Where `gh` is. Apps opened from Finder do not have the PATH of the shell.
pub fn find() -> Option<PathBuf> {
    // Tests and pictures never get to the account of whoever runs them.
    #[cfg(any(test, feature = "snapshots"))]
    return std::env::var_os("FOUND_GH")
        .map(PathBuf::from)
        .filter(|p| is_program(p));
    #[cfg(not(any(test, feature = "snapshots")))]
    {
        let usual = [
            "/opt/homebrew/bin/gh".into(),
            "/usr/local/bin/gh".into(),
            home().join(".local/bin/gh"),
            home().join("bin/gh"),
            "/opt/local/bin/gh".into(),
            "/run/current-system/sw/bin/gh".into(),
            home().join(".nix-profile/bin/gh"),
        ];
        let path = std::env::var_os("PATH").unwrap_or_default();
        let named = std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("gh"));
        usual.into_iter().chain(named).find(|p| is_program(p))
    }
}
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// `gh`, once it is found.
#[derive(Clone, Debug)]
pub struct Hub {
    pub program: PathBuf,
}
impl Hub {
    pub fn here() -> Result<Self, Trouble> {
        find()
            .map(|program| Self { program })
            .ok_or(Trouble::Missing)
    }
    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        // From a folder without a repository, whose settings `gh` would read.
        cmd.current_dir("/")
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
            .env("NO_COLOR", "1");
        // What would say more than wanted, or go somewhere else.
        for key in ["GH_DEBUG", "DEBUG", "GH_HOST", "GH_REPO", "CLICOLOR_FORCE"] {
            cmd.env_remove(key);
        }
        cmd
    }
    fn api(&self, args: &[&str], body: Option<&Value>, stop: &Stop) -> Result<Answer, Trouble> {
        let mut cmd = self.command();
        cmd.args(["api", "--hostname", "github.com"]).args(args);
        let input = body.map(|b| b.to_string().into_bytes());
        if input.is_some() {
            cmd.args(["--input", "-"]);
        }
        match drive(&mut cmd, input, MOST, PATIENCE, stop) {
            Ok(done) if done.cut => Err(Trouble::Said(tr("GitHub’s answer was too long."))),
            Ok(done) => Ok(Answer {
                json: serde_json::from_slice(&done.out).ok(),
                fine: done.status.success(),
                code: done.status.code().unwrap_or(-1),
                err: String::from_utf8_lossy(&done.err).into_owned(),
            }),
            Err(End::Stopped) => Err(Trouble::Stopped),
            Err(End::Slow) => Err(Trouble::Slow),
            Err(End::Broken(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(Trouble::Missing)
            }
            Err(End::Broken(e)) => Err(Trouble::Said(e.to_string())),
        }
    }
    /// One question or change at an address that Found made itself.
    pub fn rest(
        &self,
        method: &'static str,
        path: &str,
        body: Option<&Value>,
        stop: &Stop,
    ) -> Result<Value, Trouble> {
        if !is_address(path) {
            return Err(Trouble::Said(tr("This is not a name GitHub knows.")));
        }
        let args = [
            "--method",
            method,
            "--header",
            "Accept: application/vnd.github+json",
            path,
        ];
        if stop.is_asked() {
            return Err(Trouble::Stopped);
        }
        // Once it is on its way nobody can take it back.
        let unsure = |e| match e {
            Trouble::Slow | Trouble::Stopped if method != "GET" => Trouble::Unsure,
            e => e,
        };
        let answer = self.api(&args, body, stop).map_err(unsure)?;
        if answer.fine {
            return Ok(answer.json.unwrap_or(Value::Null));
        }
        Err(unsure(answer.trouble()))
    }
    /// A question with values of its own. If a part of the answer is missing
    /// the rest still counts, as long as `part` is there.
    pub fn ask(
        &self,
        query: &str,
        values: Value,
        part: &str,
        stop: &Stop,
    ) -> Result<Value, Trouble> {
        let body = json!({ "query": query, "variables": values });
        let answer = self.api(&["graphql"], Some(&body), stop)?;
        let data = answer.json.as_ref().and_then(|v| v.get("data"));
        if let Some(data) = data
            && data.get(part).is_some_and(|v| !v.is_null())
        {
            return Ok(data.clone());
        }
        Err(answer.trouble())
    }
    /// Whether this account talks to GitHub with SSH.
    pub fn uses_ssh(&self, stop: &Stop) -> bool {
        let mut cmd = self.command();
        cmd.args(["config", "get", "git_protocol", "--host", "github.com"]);
        drive(&mut cmd, None, 4096, Duration::from_secs(5), stop)
            .is_ok_and(|done| done.status.success() && done.out.trim_ascii() == b"ssh")
    }
}
/// Only what is put together here, never a branch or a title.
fn is_address(path: &str) -> bool {
    path.starts_with(|c: char| c.is_ascii_lowercase())
        && !path.contains("..")
        && !path.contains("//")
        && !path.split('/').any(|part| part == ".")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

struct Answer {
    json: Option<Value>,
    fine: bool,
    code: i32,
    err: String,
}
impl Answer {
    fn trouble(&self) -> Trouble {
        let empty = Value::Null;
        judge(self.code, &self.err, self.json.as_ref().unwrap_or(&empty))
    }
}
/// What went wrong, from how `gh` ended, what it said and what GitHub did.
pub fn judge(code: i32, err: &str, json: &Value) -> Trouble {
    let said = plain(json, err);
    let low = format!("{err}\n{said}").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let status = low
        .split_once("(http ")
        .or_else(|| low.split_once("http "))
        .and_then(|(_, rest)| rest.get(..3)?.parse::<u16>().ok());
    let kind = |name: &str| {
        let errors = json.get("errors").and_then(Value::as_array);
        errors.is_some_and(|all| {
            all.iter()
                .any(|e| e.get("type").and_then(Value::as_str) == Some(name))
        })
    };
    if code == 4 || status == Some(401) || has(&["gh auth login", "bad credentials"]) {
        Trouble::SignedOut
    } else if status == Some(429)
        || kind("RATE_LIMITED")
        || has(&["rate limit exceeded", "secondary rate limit"])
    {
        Trouble::Limited
    } else if has(&[
        "error connecting to",
        "no such host",
        "network is unreachable",
        "connection refused",
        "connection reset",
        "no route to host",
    ]) {
        Trouble::Offline
    } else if has(&["timeout", "timed out", "deadline exceeded"])
        || matches!(status, Some(502..=504))
    {
        Trouble::Slow
    } else if status == Some(404) || kind("NOT_FOUND") {
        Trouble::Hidden
    } else if status == Some(403)
        || kind("FORBIDDEN")
        || kind("INSUFFICIENT_SCOPES")
        || has(&["saml"])
    {
        Trouble::Forbidden(said)
    } else {
        Trouble::Said(said)
    }
}
/// The words of GitHub, without what only a program needs.
fn plain(json: &Value, err: &str) -> String {
    let mut all: Vec<String> = vec![];
    let mut add = |text: &str| {
        let text = data::clean(&hide_secrets(text), 400).trim().to_owned();
        if !text.is_empty() && !all.contains(&text) {
            all.push(text)
        }
    };
    let errors = json.get("errors").and_then(Value::as_array);
    for e in errors.into_iter().flatten().take(6) {
        let word = |key: &str| e.get(key).and_then(Value::as_str);
        match (word("message"), word("field"), word("code")) {
            (Some(message), ..) => add(message),
            (None, Some(field), Some(code)) => add(&format!("{field}: {}", code.replace('_', " "))),
            _ => add(e.as_str().unwrap_or_default()),
        }
    }
    let message = json.get("message").and_then(Value::as_str);
    // With reasons this one only says that there are some.
    if let Some(message) = message
        && (all.is_empty() || !matches!(message, "Validation Failed"))
    {
        let text = data::clean(&hide_secrets(message), 400);
        if !all.contains(&text) {
            all.insert(0, text)
        }
    }
    if all.is_empty() {
        let text = err.trim().trim_start_matches("gh: ");
        all.push(data::clean(&hide_secrets(text), 400));
    }
    all.join("\n")
}
/// Neither `gh` nor Git should say a token, and nobody would want it in a
/// picture of an error.
pub fn hide_secrets(text: &str) -> String {
    let mut all = String::with_capacity(text.len());
    let mut rest = text;
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    while let Some(c) = rest.chars().next() {
        let begins = !all.ends_with(is_part);
        let token = begins
            && ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"]
                .iter()
                .any(|p| rest.starts_with(p));
        if token {
            all.push_str("•••");
            rest = rest.trim_start_matches(is_part);
            continue;
        }
        // The name and password of an address.
        if let Some(after) = rest.strip_prefix("://") {
            all.push_str("://");
            let end = after
                .find(|c: char| {
                    matches!(c, '/' | '?' | '#' | '\'' | '"') || c.is_whitespace()
                })
                .unwrap_or(after.len());
            rest = match after[..end].rfind('@') {
                Some(at) => &after[at + 1..],
                None => after,
            };
            continue;
        }
        all.push(c);
        rest = &rest[c.len_utf8()..];
    }
    all
}

pub struct Done {
    pub status: ExitStatus,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    /// There was more than anyone wants to read.
    pub cut: bool,
}
pub enum End {
    Stopped,
    Slow,
    Broken(std::io::Error),
}
/// Run something that talks to a server: it ends when it is told to, when it
/// takes too long, and with everything it began.
pub fn drive(
    cmd: &mut Command,
    input: Option<Vec<u8>>,
    most: usize,
    limit: Duration,
    stop: &Stop,
) -> Result<Done, End> {
    if stop.is_asked() {
        return Err(End::Stopped);
    }
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(End::Broken)?;
    let group = child.id() as i32;
    if let (Some(mut to), Some(input)) = (child.stdin.take(), input) {
        std::thread::spawn(move || to.write_all(&input));
    }
    // Both are read to the end, or whoever writes would wait for ever.
    let read = |from: Option<Box<dyn Read + Send>>, most: usize| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut kept, mut cut) = (vec![], false);
            let mut part = [0u8; 16 * 1024];
            if let Some(mut from) = from {
                loop {
                    match from.read(&mut part) {
                        Ok(0) => break,
                        Ok(n) => {
                            let room = (most - kept.len()).min(n);
                            kept.extend_from_slice(&part[..room]);
                            cut |= room < n;
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
            }
            let _ = tx.send((kept, cut));
        });
        rx
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _), most);
    let err = read(child.stderr.take().map(|p| Box::new(p) as _), 16 * 1024);
    let began = Instant::now();
    let mut nap = Duration::from_millis(4);
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if stop.is_asked() => break Err(End::Stopped),
            Ok(None) if began.elapsed() > limit => break Err(End::Slow),
            Ok(None) => std::thread::sleep(nap),
            Err(e) => break Err(End::Broken(e)),
        }
        nap = (nap * 2).min(Duration::from_millis(40));
    };
    let status = match ended {
        Ok(status) => status,
        Err(end) => {
            // SAFETY: the child began a group of its own above, and was not
            // waited for, so its number belongs to nobody else.
            unsafe { libc::kill(-group, libc::SIGKILL) };
            let _ = child.wait();
            return Err(end);
        }
    };
    // Something it left behind can still hold on to the other end.
    let wait = Duration::from_secs(3);
    let (out, cut) = out.recv_timeout(wait).unwrap_or_default();
    let (err, _) = err.recv_timeout(wait).unwrap_or_default();
    Ok(Done {
        status,
        out,
        err,
        cut,
    })
}

/// Git that talks to GitHub and can be stopped. What it says is in plain words
/// if they are known.
pub fn transfer(cmd: &mut Command, stop: &Stop) -> Result<Vec<u8>, Trouble> {
    cmd.env("LC_ALL", "C");
    match drive(cmd, None, 4 * 1024 * 1024, TRANSFER, stop) {
        Ok(done) if done.status.success() => Ok(done.out),
        Ok(done) => {
            let said = if done.err.is_empty() {
                done.out
            } else {
                done.err
            };
            let said = String::from_utf8_lossy(&said);
            Err(match done.status.signal() {
                Some(_) if said.trim().is_empty() => Trouble::Stopped,
                _ => judge_git(&said),
            })
        }
        Err(End::Stopped) => Err(Trouble::Stopped),
        Err(End::Slow) => Err(Trouble::Slow),
        Err(End::Broken(e)) => Err(Trouble::Said(format!("Git • {e}"))),
    }
}
pub fn judge_git(said: &str) -> Trouble {
    let low = said.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    if has(&["could not resolve host", "failed to connect", "network is unreachable"]) {
        return Trouble::Offline;
    }
    if has(&["repository not found"]) {
        return Trouble::Hidden;
    }
    if has(&[
        "could not read username",
        "authentication failed",
        "permission denied (publickey",
        "invalid username or",
    ]) {
        return Trouble::Said(tr(
            "GitHub did not accept the login Git used. Run “gh auth setup-git” in Terminal, or add your SSH key to GitHub, and try again.",
        ));
    }
    if has(&["gh007", "publish a private email"]) {
        return Trouble::Said(tr(
            "GitHub refused because the commits have your private email address. Choose another one for Git, or allow it in your GitHub settings.",
        ));
    }
    if has(&["gh013", "secret scanning", "push cannot contain secrets"]) {
        return Trouble::Said(tr(
            "GitHub refused because there is a password or key in the commits. Take it out of the history and try again.",
        ));
    }
    if has(&["gh001", "exceeds github's file size limit"]) {
        return Trouble::Said(tr(
            "GitHub refused because a file is larger than 100 MB. Use Git LFS for it, or take it out of the history.",
        ));
    }
    let text = data::clean(&hide_secrets(said.trim()), 1600);
    Trouble::Said(text)
}

/// Git with the login of `gh` for GitHub. After those the person set up if
/// `also`, or instead of them: what was just made there is only known to it.
pub fn signed(#[allow(unused_mut)] mut cmd: Command, also: bool) -> Command {
    // In pictures a folder is GitHub, for Git as well.
    #[cfg(feature = "snapshots")]
    if let Some(run) = std::env::var_os("FOUND_HUB") {
        let there = Path::new(&run).join("github.com");
        let there = format!("url.{}/.insteadOf=https://github.com/", there.display());
        cmd.args(["-c", &there]);
        return cmd;
    }
    // Tests have a folder too, and never get to a network.
    #[cfg(test)]
    {
        cmd.env("GIT_ALLOW_PROTOCOL", "file");
        if let Some(there) = tests::FOLDER.with_borrow(Clone::clone) {
            let there = format!("url.{}/.insteadOf=https://github.com/", there.display());
            cmd.args(["-c", &there]);
        }
    }
    let Some(program) = find() else { return cmd };
    sign_with(cmd, &program, also)
}
pub(super) fn sign_with(mut cmd: Command, program: &Path, also: bool) -> Command {
    let quoted = program.display().to_string().replace('\'', r"'\''");
    let helper = format!("credential.https://github.com.helper=!'{quoted}' auth git-credential");
    if !also {
        cmd.args(["-c", "credential.https://github.com.helper="]);
    }
    cmd.env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1");
    for key in ["GH_DEBUG", "DEBUG", "GH_HOST", "GH_REPO", "CLICOLOR_FORCE"] {
        cmd.env_remove(key);
    }
    cmd.args(["-c", &helper]);
    cmd
}
