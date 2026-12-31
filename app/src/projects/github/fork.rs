//! A copy of a repository in one's own account or only on this Mac, and what
//! becomes of the checkout that is already here.
use super::gh::{Hub, Slug, Trouble};
use super::local::Remote;
use super::*;
use archive::Stop;
use data::{Facts, Owner};
use git::{command, output};
use publish::Told;
use sheet::Progress;
use std::sync::Mutex;

pub struct Plan {
    pub root: PathBuf,
    pub of: Slug,
    /// It goes to GitHub, and not only to a folder.
    pub publish: bool,
    pub facts: Option<Result<Arc<Facts>, Trouble>>,
    pub owner: usize,
    /// This checkout goes on with the fork, instead of a new one next to it.
    pub point: bool,
    /// The folder a new checkout goes into.
    pub place: PathBuf,
    pub remotes: Vec<Remote>,
    pub made: Arc<Mutex<Made>>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Made {
    pub slug: Option<Slug>,
    pub folder: Option<PathBuf>,
}
/// Why there is nothing to fork, or what there is instead.
#[derive(Clone, Debug, PartialEq)]
pub enum Stand {
    Asking,
    Trouble(Trouble),
    /// It belongs to the only account there is.
    Own,
    Forbidden,
    /// There is one already, which GitHub would only hand out again.
    Have(Slug),
    Ready,
}
impl Plan {
    pub fn made(&self) -> Made {
        self.made.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// The accounts a fork can go to: a repository never goes to its own.
    pub fn owners(&self) -> Vec<&Owner> {
        let facts = self.facts.as_ref().and_then(|f| f.as_ref().ok());
        facts.map_or_default(|f| {
            f.owners
                .iter()
                .filter(|o| !o.login.eq_ignore_ascii_case(&self.of.owner))
                .collect()
        })
    }
    pub fn owner(&self) -> Option<&Owner> {
        self.owners().get(self.owner).copied()
    }
    pub fn stand(&self) -> Stand {
        let facts = match &self.facts {
            None => return Stand::Asking,
            Some(Err(e)) => return Stand::Trouble(e.clone()),
            Some(Ok(facts)) => facts,
        };
        let Some(owner) = self.owner() else {
            return Stand::Own;
        };
        let have = facts
            .forks
            .iter()
            .find(|f| f.owner.eq_ignore_ascii_case(&owner.login));
        match have {
            Some(fork) => Stand::Have(fork.clone()),
            None if !facts.can_fork => Stand::Forbidden,
            None => Stand::Ready,
        }
    }
}

/// A change of the remotes. None of them forgets an address that is not kept
/// under another name.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Rename(String, String),
    Add(String, String),
    Set(String, String),
}
/// So that `origin` is the fork, and the original is still there.
pub fn edits(remotes: &[Remote], of: &Slug, fork: &Slug, ssh: bool) -> Vec<Edit> {
    let names: Vec<_> = remotes.iter().map(|r| r.name.clone()).collect();
    let is = |r: &Remote, slug: &Slug| r.slug().is_some_and(|s| s.is(slug));
    let origin = remotes.iter().find(|r| r.name == "origin");
    let other = remotes.iter().find(|r| r.name != "origin" && is(r, of));
    let url = fork.remote(ssh);
    let keep = || local::free_name(&names, "upstream", "original");
    match (origin, other) {
        (Some(origin), _) if is(origin, fork) => match other {
            Some(_) => vec![],
            None => vec![Edit::Add(keep(), of.remote(ssh))],
        },
        // Its address has a name of its own already.
        (Some(origin), Some(_))
            if is(origin, of) && origin.urls.len() == 1 && origin.sends.is_empty() =>
        {
            vec![Edit::Set("origin".into(), url)]
        }
        (Some(_), _) => vec![
            Edit::Rename("origin".into(), keep()),
            Edit::Add("origin".into(), url),
        ],
        (None, Some(_)) => vec![Edit::Add("origin".into(), url)],
        (None, None) => vec![
            Edit::Add("origin".into(), url),
            Edit::Add(keep(), of.remote(ssh)),
        ],
    }
}
/// The remotes as they will be, to be shown before.
pub fn after(remotes: &[Remote], edits: &[Edit]) -> Vec<(String, String)> {
    let mut all: Vec<_> = remotes.iter().map(|r| (r.name.clone(), r.shown())).collect();
    for edit in edits {
        match edit {
            Edit::Rename(from, to) => {
                for r in all.iter_mut().filter(|r| r.0 == *from) {
                    r.0 = to.clone()
                }
            }
            Edit::Add(name, url) => all.push((name.clone(), url.clone())),
            Edit::Set(name, url) => {
                for r in all.iter_mut().filter(|r| r.0 == *name) {
                    r.1 = url.clone()
                }
            }
        }
    }
    all.sort();
    all
}
pub(super) fn point(root: &Path, edits: &[Edit]) -> Result<(), Trouble> {
    let run = |args: &[&str]| output(command(root).args(args)).map_err(|e| gh::judge_git(&e));
    enum Undo {
        Rename(String, String),
        Remove(String),
        Set(String, String),
    }
    let mut applied: Vec<Undo> = vec![];
    let rollback = |applied: &[Undo]| {
        for step in applied.iter().rev() {
            match step {
                Undo::Rename(from, to) => {
                    let _ = run(&["remote", "rename", "--no-progress", to, from]);
                }
                Undo::Remove(name) => {
                    let _ = run(&["remote", "remove", "--", name]);
                }
                Undo::Set(name, url) => {
                    let _ = run(&["remote", "set-url", "--", name, url]);
                }
            }
        }
    };
    for edit in edits {
        let undo = match edit {
            Edit::Rename(from, to) => run(&["remote", "rename", "--no-progress", from, to])
                .map(|_| Undo::Rename(from.clone(), to.clone())),
            Edit::Add(name, url) => run(&["remote", "add", "--", name, url])
                .map(|_| Undo::Remove(name.clone())),
            Edit::Set(name, url) => {
                let old = output(git::passive(root).args(["remote", "get-url", "--", name]))
                    .ok()
                    .map(|raw| String::from_utf8_lossy(&raw).trim().to_owned());
                run(&["remote", "set-url", "--", name, url]).map(|_| match old {
                    Some(old) => Undo::Set(name.clone(), old),
                    None => Undo::Remove(name.clone()),
                })
            }
        };
        match undo {
            Ok(step) => applied.push(step),
            Err(e) => {
                rollback(&applied);
                return Err(e);
            }
        }
    }
    // New commits go to the fork, also from branches that follow the original.
    if run(&["config", "--get", "remote.pushDefault"]).is_err()
        && let Err(e) = run(&["config", "--local", "remote.pushDefault", "origin"])
    {
        rollback(&applied);
        return Err(e);
    }
    Ok(())
}

/// What a new checkout is made of, before it is. `fork` is the one on GitHub.
pub fn tell(plan: &Plan, fork: Option<&Slug>, name: &str) -> Vec<Told> {
    let folder = paths::short(&plan.place.join(name));
    let there = match fork {
        None => tr("Nothing is created on GitHub."),
        Some(fork) if matches!(plan.stand(), Stand::Have(_)) => {
            trf("On GitHub: your fork github.com/%@, as it is.", &[fork])
        }
        Some(fork) => trf("On GitHub: a new fork, github.com/%@.", &[fork]),
    };
    let here = match fork {
        None => trf(
            "On this Mac: %1$@, a copy of what %2$@ has on GitHub now. What is only in this checkout is not in it.",
            &[&folder, &plan.of],
        ),
        Some(_) => trf("On this Mac: %@, a clone of your fork.", &[&folder]),
    };
    [here, there]
        .map(|text| Told { text, warns: false })
        .into()
}
/// Only on this Mac. The original is “upstream”, to get what is new there, and
/// nothing is sent to it: there is no “origin” until this one is published.
pub fn copy(
    root: &Path,
    of: &Slug,
    dest: &Path,
    step: &Progress,
    stop: &Stop,
) -> Result<(), Trouble> {
    if fs::symlink_metadata(dest).is_ok() {
        return Err(taken(dest));
    }
    let remotes = local::remotes(root);
    let origin = remotes.iter().find(|r| r.name == "origin");
    let ssh = origin
        .and_then(|r| r.urls.first())
        .is_some_and(|url| !url.starts_with("http"));
    step.begin(trf("Clone it to %@", &[&paths::short(dest)]));
    let how = ["--origin", "upstream", "--config", "remote.pushDefault=origin"];
    // Whoever is not signed in with `gh` has what Git itself knows.
    clone(&of.remote(ssh), dest, &how, true, stop)
}
fn taken(dest: &Path) -> Trouble {
    Trouble::Said(trf(
        "There is already something at %@. Choose another folder.",
        &[&paths::short(dest)],
    ))
}

pub struct Job {
    pub root: PathBuf,
    pub of: Slug,
    /// The one that is there already, or where and how to make one.
    pub have: Option<Slug>,
    pub owner: Owner,
    pub name: String,
    pub point: bool,
    pub place: PathBuf,
    /// How long GitHub gets to fill it.
    pub patience: Duration,
}
pub fn go(
    job: &Job,
    made: &Mutex<Made>,
    hub: &Hub,
    step: &Progress,
    stop: &Stop,
) -> Result<Slug, Trouble> {
    let so_far = || made.lock().unwrap_or_else(|e| e.into_inner());
    let known = so_far().slug.clone().or_else(|| job.have.clone());
    if known.is_none() && (!gh::is_name(&job.name) || !gh::is_login(&job.owner.login)) {
        return Err(Trouble::Said(tr("This is not a name GitHub knows.")));
    }
    let existing = so_far().folder.clone();
    let dest = existing
        .clone()
        .unwrap_or_else(|| job.place.join(known.as_ref().map_or(&job.name, |f| &f.name)));
    let cloned = existing.is_some();
    if !job.point && !cloned && fs::symlink_metadata(&dest).is_ok() {
        // Known before GitHub is asked for anything.
        return Err(taken(&dest));
    }
    let fork = match known {
        Some(fork) => {
            step.begin(trf("Use the fork %@", &[&fork]));
            fork
        }
        None => {
            let name = format!("{}/{}", job.owner.login, job.name);
            step.begin(trf("Create the fork %@", &[&name]));
            data::fork(hub, &job.of, &job.owner, &job.name, stop)?
        }
    };
    so_far().slug = Some(fork.clone());
    wait(hub, &fork, job.patience, step, stop)?;
    let remotes = local::remotes(&job.root);
    let origin = remotes.iter().find(|r| r.name == "origin");
    // The way this project already talks to GitHub, or else this Mac.
    let ssh = match origin.and_then(|r| r.urls.first()) {
        Some(url) => !url.starts_with("http"),
        None => hub.uses_ssh(stop),
    };
    if job.point {
        step.begin(tr("Change the remotes of this checkout"));
        point(&job.root, &edits(&remotes, &job.of, &fork, ssh))?;
        return Ok(fork);
    }
    step.begin(trf("Clone it to %@", &[&paths::short(&dest)]));
    if !cloned {
        clone(&fork.remote(ssh), &dest, &[], false, stop)?;
        so_far().folder = Some(dest.clone());
    }
    output(command(&dest).args(["remote", "add", "--", "upstream", &job.of.remote(ssh)]))
        .map_err(|e| gh::judge_git(&e))?;
    Ok(fork)
}
/// GitHub says yes at once and copies afterwards.
fn wait(
    hub: &Hub,
    fork: &Slug,
    patience: Duration,
    step: &Progress,
    stop: &Stop,
) -> Result<(), Trouble> {
    let path = format!("{}/branches", fork.api());
    let began = Instant::now();
    let mut told = false;
    let mut steps = 15usize;
    loop {
        match hub.rest("GET", &path, None, stop) {
            Ok(all) if all.as_array().is_some_and(|b| !b.is_empty()) => return Ok(()),
            // Not there yet is no trouble, the first moments.
            Ok(_) | Err(Trouble::Hidden) => {}
            Err(e) => return Err(e),
        }
        if !told {
            step.begin(tr("Wait until GitHub has copied it"));
            told = true
        }
        if began.elapsed() >= patience {
            return Err(Trouble::Said(tr(
                "The fork was created, but GitHub is still copying it. Try again in a moment; it goes on from there.",
            )));
        }
        for _ in 0..steps {
            if stop.is_asked() {
                return Err(Trouble::Stopped);
            }
            std::thread::sleep(Duration::from_millis(100).min(patience))
        }
        steps = (steps * 3 / 2).min(50);
    }
}
/// Next to where it goes and then there in one step, so that what is left of a
/// clone that failed can be thrown away without a second thought.
fn clone(
    url: &str,
    dest: &Path,
    how: &[&str],
    also: bool,
    stop: &Stop,
) -> Result<(), Trouble> {
    let said = |e: std::io::Error| Trouble::Said(e.to_string());
    let parent = dest.parent().ok_or(Trouble::Stopped)?;
    fs::create_dir_all(parent).map_err(said)?;
    let part = parent.join(format!(".{}.clone-{}", name(dest), std::process::id()));
    fs::create_dir(&part).map_err(said)?;
    let mut cmd = gh::signed(command(parent), also);
    cmd.args(["clone", "--quiet"]).args(how).args(["--", url]).arg(&part);
    let done = gh::transfer(&mut cmd, stop).and_then(|_| {
        if fs::symlink_metadata(dest).is_ok() {
            return Err(Trouble::Said(tr(
                "Choose a new folder that does not exist yet.",
            )));
        }
        fs::rename(&part, dest).map_err(said)
    });
    if done.is_err() {
        let _ = fs::remove_dir_all(&part);
    }
    done
}
