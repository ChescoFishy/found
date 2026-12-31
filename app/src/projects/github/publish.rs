//! A new project, and one that is only on this Mac, on their way to GitHub.
//! What is here is made first and never taken back: if GitHub says no, there
//! is still a project, and the same sheet goes on from where it stopped.
use super::gh::{Hub, Slug, Trouble};
use super::local::Stock;
use super::*;
use archive::Stop;
use data::{Facts, Owner};
use git::{command, output};
use sheet::Progress;
use std::sync::Mutex;

/// What goes into “.gitignore”, by what the project is written in.
pub const IGNORES: [(&str, &str); 7] = [
    ("Only macOS files", ""),
    ("Rust", "/target\n"),
    ("Node", "node_modules/\ndist/\n.env\n.env.*\n!.env.example\nnpm-debug.log*\n"),
    ("Python", "__pycache__/\n*.py[cod]\n.venv/\nvenv/\n.env\ndist/\nbuild/\n*.egg-info/\n"),
    ("Swift", ".build/\nDerivedData/\nxcuserdata/\n*.xcuserstate\n"),
    ("Go", "/bin/\n*.exe\n*.test\n*.out\n.env\n"),
    ("Java", "target/\nbuild/\n.gradle/\n*.class\n"),
];
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum License {
    #[default]
    None,
    Mit,
    Apache,
    Gpl,
}
impl License {
    pub const ALL: [Self; 4] = [Self::None, Self::Mit, Self::Apache, Self::Gpl];
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "No license",
            Self::Mit => "MIT",
            Self::Apache => "Apache 2.0",
            Self::Gpl => "GPL 3.0",
        }
    }
    fn text(self, year: &str, holder: &str) -> Option<String> {
        match self {
            Self::None => None,
            Self::Mit => Some(MIT.replace("[year]", year).replace("[holder]", holder)),
            Self::Apache => settings::about::apache_license(),
            Self::Gpl => Some(settings::about::LICENSE_TEXT.to_owned()),
        }
    }
}
const MIT: &str = "MIT License

Copyright (c) [year] [holder]

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
";

/// The files a new project begins with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Begin {
    pub readme: bool,
    pub ignore: Option<usize>,
    pub license: License,
}
impl Begin {
    pub fn files(&self) -> Vec<&'static str> {
        let mut all = vec![];
        all.extend(self.readme.then_some("README.md"));
        all.extend(self.ignore.map(|_| ".gitignore"));
        all.extend((self.license != License::None).then_some("LICENSE"));
        all
    }
}
pub struct Plan {
    /// The project, or the folder a new one goes into.
    pub root: PathBuf,
    /// What a new one begins with. `None` if it is here already.
    pub new: Option<Begin>,
    pub publish: bool,
    pub owner: usize,
    pub public: bool,
    pub stock: Option<Arc<Stock>>,
    pub me: Option<Result<Arc<Facts>, Trouble>>,
    pub made: Arc<Mutex<Made>>,
}
impl Plan {
    pub fn new(root: PathBuf, new: Option<Begin>) -> Self {
        Self {
            root,
            publish: new.is_none(),
            new,
            owner: 0,
            public: false,
            stock: None,
            me: None,
            made: Default::default(),
        }
    }
    pub fn owner(&self) -> Option<&Owner> {
        self.me.as_ref()?.as_ref().ok()?.owners.get(self.owner)
    }
    pub fn made(&self) -> Made {
        self.made.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
/// How far it got.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Made {
    pub folder: Option<PathBuf>,
    pub slug: Option<Slug>,
    pub remote: Option<String>,
}

/// What GitHub makes of a name, so that the person sees it before.
pub fn repo_name(text: &str) -> String {
    let mut name = String::new();
    for c in text.trim().chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
            name.push(c)
        } else if !name.ends_with('-') {
            name.push('-')
        }
    }
    let name = name.trim_matches('-');
    let name = name.strip_suffix(".git").unwrap_or(name);
    let name = name.trim_end_matches('-');
    name.chars().take(100).collect()
}
/// A folder name that is one folder, and not another place.
pub fn is_folder_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.starts_with('.')
        && !name.contains(['/', '\0', ':'])
        && name.len() <= 255
}

/// Everything decided, as it was when the button was pressed.
pub struct Job {
    pub root: PathBuf,
    pub new: Option<(String, Begin)>,
    pub name: String,
    pub description: String,
    /// Where on GitHub, or nowhere.
    pub owner: Option<Owner>,
    pub private: bool,
}
/// One thing after another. What was done before is not done again.
pub fn go(
    job: &Job,
    made: &Mutex<Made>,
    hub: impl FnOnce() -> Result<Hub, Trouble>,
    step: &Progress,
    stop: &Stop,
) -> Result<(), Trouble> {
    let so_far = || made.lock().unwrap_or_else(|e| e.into_inner());
    // Each on a line of its own: a lock taken in a `match` is held to its end.
    let folder = so_far().folder.clone();
    let root = match (folder, &job.new) {
        (Some(folder), Some((name, begin))) => {
            let files = begin.files();
            if !files.is_empty() && local::head_branch(&folder).is_none() {
                step.begin(trf("Make the first commit with %@", &[&files.join(", ")]));
                first_commit(&folder, name, begin, stop)?
            }
            folder
        }
        (Some(folder), None) => folder,
        (None, None) => job.root.clone(),
        (None, Some((name, begin))) => {
            step.begin(trf("Make the folder “%@”", &[name]));
            let folder = begin_project(&job.root, name)?;
            so_far().folder = Some(folder.clone());
            let files = begin.files();
            if !files.is_empty() {
                step.begin(trf("Make the first commit with %@", &[&files.join(", ")]));
                first_commit(&folder, name, begin, stop)?
            }
            folder
        }
    };
    let Some(owner) = &job.owner else {
        return Ok(());
    };
    let hub = hub()?;
    let known = so_far().slug.clone();
    let slug = match known {
        Some(slug) => {
            step.begin(trf("Create %@ on GitHub", &[&slug]));
            slug
        }
        None => {
            let name = format!("{}/{}", owner.login, job.name);
            step.begin(trf("Create %@ on GitHub", &[&name]));
            data::create_repo(&hub, owner, &job.name, &job.description, job.private, stop)?
        }
    };
    so_far().slug = Some(slug.clone());
    let known = so_far().remote.clone();
    let remote = match known {
        Some(remote) => remote,
        None => {
            let taken: Vec<_> = local::remotes(&root).into_iter().map(|r| r.name).collect();
            let remote = local::free_name(&taken, "origin", "github");
            step.begin(trf("Add it to the project as “%@”", &[&remote]));
            let url = slug.remote(hub.uses_ssh(stop));
            output(command(&root).args(["remote", "add", "--", &remote, &url]))
                .map_err(|e| gh::judge_git(&e))?;
            remote
        }
    };
    so_far().remote = Some(remote.clone());
    if let Some(branch) = local::head_branch(&root) {
        step.begin(trf("Upload the branch “%@”", &[&branch]));
        local::upload(&root, &remote, &branch, stop)?
    }
    Ok(())
}
fn begin_project(place: &Path, name: &str) -> Result<PathBuf, Trouble> {
    let said = |e: std::io::Error| Trouble::Said(e.to_string());
    if !is_folder_name(name) {
        return Err(Trouble::Said(tr("Choose another name for the folder.")));
    }
    let folder = place.join(name);
    fs::create_dir_all(place).map_err(said)?;
    // One that is there already belongs to something else.
    fs::create_dir(&folder).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => {
            Trouble::Said(tr("Choose a new folder that does not exist yet."))
        }
        _ => said(e),
    })?;
    let mut init = command(&folder);
    // What the person chose for new projects, or what GitHub does.
    if output(git::passive(&folder).args(["config", "--get", "init.defaultBranch"])).is_err() {
        init.args(["-c", "init.defaultBranch=main"]);
    }
    output(init.arg("init")).map_err(|e| {
        // Only if nothing is in it.
        let _ = fs::remove_dir(&folder);
        gh::judge_git(&e)
    })?;
    Ok(folder)
}
fn first_commit(folder: &Path, name: &str, begin: &Begin, stop: &Stop) -> Result<(), Trouble> {
    use std::io::Write;
    let config = |key: &str| {
        output(git::passive(folder).args(["config", "--get", key]))
            .map(|raw| String::from_utf8_lossy(&raw).trim().to_owned())
            .unwrap_or_default()
    };
    let holder = config("user.name");
    let write = |file: &str, text: String| {
        match fs::File::options()
            .write(true)
            .create_new(true)
            .open(folder.join(file))
        {
            Ok(mut f) => f
                .write_all(text.as_bytes())
                .map_err(|e| Trouble::Said(e.to_string())),
            // Already written before an earlier commit attempt failed.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(Trouble::Said(e.to_string())),
        }
    };
    if begin.readme {
        write("README.md", format!("# {name}\n"))?
    }
    if let Some((_, lines)) = begin.ignore.and_then(|n| IGNORES.get(n)) {
        write(".gitignore", format!(".DS_Store\n{lines}"))?
    }
    let day = platform::date(platform_now(), 3);
    let year = day.get(..4).unwrap_or_default();
    if let Some(text) = begin.license.text(year, if holder.is_empty() { name } else { &holder }) {
        write("LICENSE", text)?
    }
    let files = begin.files();
    output(command(folder).args(["add", "--"]).args(&files)).map_err(|e| gh::judge_git(&e))?;
    let mut commit = command(folder);
    #[cfg(test)]
    commit.args([
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "core.hooksPath=/dev/null",
    ]);
    commit.args(["commit", "--quiet", "--message", "Initial commit"]);
    gh::transfer(&mut commit, stop).map_err(|e| {
        let unknown = holder.is_empty() || config("user.email").is_empty();
        match e {
            Trouble::Said(_) if unknown => Trouble::Said(tr(
                "The files are there, but Git does not know your name and email yet, which every commit has. Set them in Terminal with “git config --global user.name” and “user.email”, then commit the files.",
            )),
            e => e,
        }
    })?;
    Ok(())
}
fn platform_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// One line of what will happen, and whether it is a reason to think again.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub text: String,
    pub warns: bool,
}
/// Exactly what will be uploaded and where, before anything is.
pub fn tell(plan: &Plan, name: &str, repo: &str) -> Vec<Told> {
    let mut all = vec![];
    let mut say = |text: String, warns: bool| all.push(Told { text, warns });
    let mut commits = 0;
    if let Some(begin) = &plan.new {
        let folder = paths::short(&plan.root.join(name));
        let files = begin.files();
        commits = usize::from(!files.is_empty());
        say(
            if files.is_empty() {
                trf("On this Mac: an empty project in %@.", &[&folder])
            } else {
                trf("On this Mac: %1$@ with %2$@ in a first commit.", &[&folder, &files.join(", ")])
            },
            false,
        );
        if !plan.publish {
            say(tr("Nothing is uploaded."), false);
            return all;
        }
    }
    let Some(owner) = plan.owner() else {
        return all;
    };
    let place = plan
        .made()
        .slug
        .map_or_else(|| format!("{}/{repo}", owner.login), |s| s.to_string());
    say(
        trf(
            if plan.public {
                "On GitHub: a new public repository, github.com/%@."
            } else {
                "On GitHub: a new private repository, github.com/%@."
            },
            &[&place],
        ),
        false,
    );
    if let Some(stock) = &plan.stock {
        commits = stock.commits;
        if let Some(branch) = stock.branch.as_ref().filter(|_| commits > 0) {
            say(
                trf(
                    "Uploaded: the branch “%1$@” with its whole history: %2$@, %3$@ (%4$@).",
                    &[
                        branch,
                        &ui::counted(commits, "1 commit", "%d commits"),
                        &ui::counted(stock.files, "1 file", "%d files"),
                        &platform::bytes(Some(stock.bytes)),
                    ],
                ),
                false,
            )
        }
        let mut stays = vec![];
        if stock.changes > 0 {
            stays.push(ui::counted(
                stock.changes,
                "1 uncommitted change",
                "%d uncommitted changes",
            ))
        }
        if stock.branches > 1 {
            stays.push(ui::counted(
                stock.branches - 1,
                "1 other branch",
                "%d other branches",
            ))
        }
        if !stays.is_empty() {
            say(trf("Not uploaded: %@.", &[&stays.join(", ")]), false)
        }
    } else if commits > 0 {
        say(tr("Uploaded: that first commit."), false)
    }
    if commits == 0 {
        say(
            tr("There are no commits yet, so the repository stays empty until you commit and push."),
            false,
        )
    }
    if plan.public {
        say(
            tr("Everyone can see a public repository, with its history and the names and emails in it."),
            true,
        )
    }
    if let Some(stock) = &plan.stock {
        if !stock.secrets.is_empty() {
            let some: Vec<_> = stock.secrets.iter().take(4).cloned().collect();
            let more = if stock.secrets.len() > 4 { "…" } else { "" };
            say(
                trf(
                    "These look like passwords or keys: %@. Take them out of the history first if they are.",
                    &[&format!("{}{more}", some.join(", "))],
                ),
                true,
            )
        }
        if let Some((file, size)) = &stock.huge {
            say(
                trf(
                    "GitHub does not take files over 100 MB: %1$@ has %2$@.",
                    &[file, &platform::bytes(Some(*size))],
                ),
                true,
            )
        }
    }
    all
}
