//! The side of this Mac: what a branch, its remotes and its commits are, and
//! the few things Git does here on the way to GitHub. Names of branches come
//! from anywhere, so they are checked and only used as whole references.
use super::gh::{self, Slug, Trouble};
use super::*;
use archive::Stop;
use git::{command, output, passive};

fn said(e: String) -> Trouble {
    gh::judge_git(&e)
}
fn words(raw: Vec<u8>) -> String {
    String::from_utf8_lossy(&raw).trim().to_owned()
}
fn ask(root: &Path, args: &[&str]) -> git::Result<String> {
    output(passive(root).args(args)).map(words)
}
/// A branch nobody could mistake for an option, as Git itself sees it.
pub fn is_branch(root: &Path, name: &str) -> bool {
    !name.starts_with('-')
        && !name.is_empty()
        && ask(root, &["check-ref-format", &format!("refs/heads/{name}")]).is_ok()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub name: String,
    /// The first is the one to read from.
    pub urls: Vec<String>,
    /// Other addresses to send to.
    pub sends: Vec<String>,
}
impl Remote {
    pub fn slug(&self) -> Option<Slug> {
        Slug::of(self.urls.first()?)
    }
    /// Without the password someone may have left in it.
    pub fn shown(&self) -> String {
        let url = self.urls.first().map_or("", String::as_str);
        data::clean(&gh::hide_secrets(url), 400)
    }
}
pub fn remotes(root: &Path) -> Vec<Remote> {
    let mut all: Vec<Remote> = vec![];
    // As they are written down, before “insteadOf” makes others of them.
    let raw = output(passive(root).args(["config", "-z", "--get-regexp", r"^remote\..*\.(url|pushurl)$"]))
        .unwrap_or_default();
    for entry in raw.split(|b| *b == 0) {
        let entry = String::from_utf8_lossy(entry);
        let Some((key, url)) = entry.split_once('\n') else {
            continue;
        };
        let Some((name, what)) = key
            .strip_prefix("remote.")
            .and_then(|rest| rest.rsplit_once('.'))
        else {
            continue;
        };
        let at = all.iter().position(|r| r.name == name).unwrap_or_else(|| {
            all.push(Remote {
                name: name.to_owned(),
                urls: vec![],
                sends: vec![],
            });
            all.len() - 1
        });
        if what == "url" {
            all[at].urls.push(url.to_owned())
        } else {
            all[at].sends.push(url.to_owned())
        }
    }
    all
}

/// The branch that is checked out, for a pull request from it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Branch {
    pub name: String,
    /// The name it has on GitHub, if that is another.
    pub there: Option<String>,
    pub head: String,
    pub subject: String,
    pub text: String,
}
pub fn branch(root: &Path) -> Result<Branch, Trouble> {
    let name = ask(root, &["symbolic-ref", "--quiet", "--short", "HEAD"]).map_err(|_| {
        Trouble::Said(tr(
            "No branch is checked out here. Switch to a branch first, then make the pull request from it.",
        ))
    })?;
    let last = ask(
        root,
        &["log", "-1", "--no-show-signature", "--format=%H%x00%s%x00%b"],
    )
    .map_err(|_| Trouble::Said(tr("There are no commits yet.")))?;
    let mut parts = last.splitn(3, '\0').map(str::to_owned);
    let mut part = || parts.next().unwrap_or_default();
    let there = ask(
        root,
        &["config", "--get", &format!("branch.{name}.merge")],
    )
    .ok()
    .and_then(|r| Some(r.strip_prefix("refs/heads/")?.to_owned()))
    .filter(|there| *there != name);
    Ok(Branch {
        name,
        there,
        head: part(),
        subject: part(),
        text: part().trim().to_owned(),
    })
}
/// The checked-out branch, if it has at least one commit.
pub fn head_branch(root: &Path) -> Option<String> {
    let branch = ask(root, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok()?;
    ask(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok()?;
    Some(branch)
}
/// How many commits of `head` GitHub does not have, if both are known here.
pub fn missing_there(root: &Path, there: &str, head: &str) -> Option<usize> {
    if there == head {
        return Some(0);
    }
    if !is_commit(there) || !is_commit(head) {
        return None;
    }
    let range = format!("{there}..{head}");
    ask(root, &["rev-list", "--count", &range, "--"]).ok()?.parse().ok()
}
fn is_commit(text: &str) -> bool {
    (40..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// What to give `git push`. A branch that follows none is made at the remote,
/// under its own name.
pub fn push_args(root: &Path) -> Vec<String> {
    let mut args = vec!["push".to_owned(), "--no-force".to_owned()];
    let Ok(name) = ask(root, &["symbolic-ref", "--quiet", "--short", "HEAD"]) else {
        return args;
    };
    if ask(root, &["rev-parse", "--verify", "--quiet", "@{upstream}"]).is_ok() {
        return args;
    }
    let all = remotes(root);
    let known = |name: &String| all.iter().any(|r| r.name == *name);
    let remote = [
        ask(root, &["config", "--get", &format!("branch.{name}.pushRemote")]).ok(),
        ask(root, &["config", "--get", "remote.pushDefault"]).ok(),
        Some("origin".to_owned()),
        (all.len() == 1).then(|| all[0].name.clone()),
    ]
    .into_iter()
    .flatten()
    .find(known);
    if let Some(remote) = remote.filter(|r| !r.starts_with('-')) {
        let whole = format!("refs/heads/{name}:refs/heads/{name}");
        args.extend(["--set-upstream".into(), remote, whole])
    }
    args
}

/// A copy that stays on this Mac sends to a remote that is not there yet, and
/// never to the original it gets from.
pub fn is_unpublished(root: &Path) -> bool {
    ask(root, &["config", "--get", "remote.pushDefault"])
        .is_ok_and(|to| to == "origin" && remotes(root).iter().all(|r| r.name != to))
}

/// Get the branch of a pull request and switch to it. `into` is its name here.
/// What is only on this Mac stays: Git refuses to switch over changes, and a
/// branch that went another way is not touched.
pub fn check_out(
    root: &Path,
    slug: &Slug,
    number: u64,
    pull: &data::Pull,
    stop: &Stop,
) -> Result<String, Trouble> {
    let own = !pull.crosses && pull.head != "HEAD" && is_branch(root, &pull.head);
    let into = if own {
        pull.head.clone()
    } else {
        format!("pr/{number}")
    };
    let remote = remotes(root)
        .into_iter()
        .find(|r| r.slug().is_some_and(|s| s.is(slug)) && !r.name.starts_with('-'));
    let from = match &remote {
        Some(r) => r.name.clone(),
        None => format!("{}.git", slug.web()),
    };
    let there = format!("refs/pull/{number}/head");
    let what = match &remote {
        Some(r) if own => format!("+refs/heads/{into}:refs/remotes/{}/{into}", r.name),
        _ => there.clone(),
    };
    let calm_args = [
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "gc.auto=0",
        "-c",
        "maintenance.auto=false",
    ];
    let mut fetch = gh::signed(command(root), true);
    fetch
        .args(calm_args)
        .args(["fetch", "--no-tags", "--", &from, &what]);
    if let Err(e) = gh::transfer(&mut fetch, stop) {
        // The branch can be gone while GitHub still has the pull request.
        if !own || matches!(e, Trouble::Stopped | Trouble::Offline) {
            return Err(e);
        }
        let mut fetch = gh::signed(command(root), true);
        fetch
            .args(calm_args)
            .args(["fetch", "--no-tags", "--", &from, &there]);
        gh::transfer(&mut fetch, stop)?;
    }
    let commit = ask(root, &["rev-parse", "--verify", "FETCH_HEAD^{commit}"]).map_err(said)?;
    if !is_commit(&commit) {
        return Err(Trouble::Said(tr("Unknown Git operation")));
    }
    let here = format!("refs/heads/{into}");
    // Never run repo-local hooks or untrusted repo-local filters when checking out a PR.
    let careful = git::Careful::load(root, false).map_err(said)?;
    let run = |args: &[&str]| {
        let mut cmd = careful.command(root);
        cmd.env("LC_ALL", "C").args(calm_args).args(args);
        output(&mut cmd).map_err(said)
    };
    if ask(root, &["show-ref", "--verify", "--quiet", &here]).is_err() {
        run(&["switch", "--no-track", "--create", &into, "--", &commit])?;
        if own && let Some(r) = &remote {
            // From now on Pull and Push know where it belongs.
            let follow = format!("--set-upstream-to={}/{into}", r.name);
            let _ = run(&["branch", &follow, "--", &into]);
        }
        return Ok(into);
    }
    if ask(root, &["symbolic-ref", "--quiet", "HEAD"]).ok() != Some(here) {
        run(&["switch", "--no-guess", "--", &into])?;
    }
    run(&["merge", "--ff-only", "--no-edit", &commit]).map_err(|e| {
        if let Trouble::Said(ref msg) = e
            && msg.to_lowercase().contains("not possible to fast-forward")
        {
            return Trouble::Said(trf(
                "“%@” is checked out, but it has commits of its own and was not updated. Nothing was lost.",
                &[&into],
            ));
        }
        e
    })?;
    Ok(into)
}

/// What there is to publish, counted before anyone is asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stock {
    pub branch: Option<String>,
    pub commits: usize,
    pub files: usize,
    pub bytes: u64,
    /// Changes that are in no commit, and so stay here.
    pub changes: usize,
    pub branches: usize,
    /// Names that look like passwords or keys.
    pub secrets: Vec<String>,
    /// One that GitHub does not take.
    pub huge: Option<(String, u64)>,
    pub remotes: Vec<String>,
}
const HUGE: u64 = 100 * 1024 * 1024;
const MOST_SECRETS: usize = 16;
pub fn stock(root: &Path, stop: &Stop) -> Stock {
    let count = |args: &[&str]| ask(root, args).ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut all = Stock {
        branch: ask(root, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok(),
        commits: count(&["rev-list", "--count", "HEAD", "--"]),
        remotes: remotes(root).into_iter().map(|r| r.name).collect(),
        ..Default::default()
    };
    if stop.is_asked() {
        return all;
    }
    all.branches = ask(root, &["for-each-ref", "--format=x", "refs/heads"])
        .map_or(0, |refs| refs.lines().count());
    if let Ok(mut status) = git::careful(root)
        && let Ok(raw) = output(status.args(["status", "--porcelain", "-z", "--no-renames"]))
    {
        all.changes = raw.split(|b| *b == 0).filter(|e| !e.is_empty()).count()
    }
    if stop.is_asked() {
        return all;
    }
    let mut seen_secrets = HashSet::new();
    let files = output(passive(root).args(["ls-tree", "-r", "-l", "-z", "HEAD"])).unwrap_or_default();
    for entry in files.split(|b| *b == 0) {
        let entry = String::from_utf8_lossy(entry);
        let Some((facts, path)) = entry.split_once('\t') else {
            continue;
        };
        let size = facts.split_whitespace().last().and_then(|n| n.parse().ok()).unwrap_or(0);
        all.files += 1;
        all.bytes += size;
        if size > HUGE && all.huge.as_ref().is_none_or(|(_, most)| size > *most) {
            all.huge = Some((data::clean(path, 200), size))
        }
        if looks_secret(path) && all.secrets.len() < MOST_SECRETS {
            let clean = data::clean(path, 200);
            if seen_secrets.insert(clean.clone()) {
                all.secrets.push(clean)
            }
        }
    }
    // The whole branch history is uploaded, so also check files committed earlier and later removed.
    if all.commits > 1 && all.secrets.len() < MOST_SECRETS && !stop.is_asked() {
        let mut cmd = passive(root);
        cmd.args([
            "log",
            "--format=",
            "--name-only",
            "-z",
            "--diff-filter=A",
            "--no-renames",
            "--max-count=2000",
            "HEAD",
        ]);
        if let Ok(done) = gh::drive(&mut cmd, None, 4 * 1024 * 1024, Duration::from_secs(5), stop) {
            for entry in done.out.split(|b| *b == 0) {
                if entry.is_empty() {
                    continue;
                }
                let path = String::from_utf8_lossy(entry);
                if looks_secret(&path) {
                    let clean = data::clean(&path, 200);
                    if seen_secrets.insert(clean.clone()) {
                        all.secrets.push(clean);
                        if all.secrets.len() >= MOST_SECRETS {
                            break;
                        }
                    }
                }
            }
        }
    }
    all
}
/// By its name alone, as a reminder. It proves nothing either way.
pub fn looks_secret(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let example = ["example", "sample", "template", "dist", ".pub"];
    if example.iter().any(|end| name.ends_with(end)) {
        return false;
    }
    let ends = [".pem", ".p12", ".pfx", ".key", ".keystore", ".jks", ".mobileprovision", ".kdbx"];
    name == ".env"
        || name.starts_with(".env.")
        || ends.iter().any(|end| name.ends_with(end))
        || matches!(
            name.as_str(),
            "id_rsa" | "id_ed25519" | "id_ecdsa" | "credentials.json" | "secrets.json"
                | "service-account.json" | ".npmrc" | ".netrc" | ".pypirc" | "secrets.yml"
        )
}
/// A name for a remote that none has yet.
pub fn free_name(taken: &[String], first: &str, then: &str) -> String {
    let is_free = |name: &str| !taken.iter().any(|t| t == name);
    if is_free(first) {
        return first.to_owned();
    }
    if is_free(then) {
        return then.to_owned();
    }
    (2..)
        .map(|n| format!("{then}-{n}"))
        .find(|name| is_free(name))
        .unwrap_or_default()
}
/// Send one branch, and nothing else, to a remote that was just made.
pub fn upload(root: &Path, remote: &str, branch: &str, stop: &Stop) -> Result<(), Trouble> {
    let whole = format!("refs/heads/{branch}:refs/heads/{branch}");
    let mut push = gh::signed(command(root), false);
    push.args(["push", "--no-force", "--set-upstream", "--", remote, &whole]);
    gh::transfer(&mut push, stop).map(|_| ())
}
