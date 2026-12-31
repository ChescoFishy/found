//! What GitHub answers, as what is shown. All of it was written by somebody
//! else: texts are cut, cleaned and never followed.
use super::gh::{Hub, Slug, Trouble};
use super::text::{self, Block};
use super::*;
use archive::Stop;
use serde_json::{Value, json};

/// How many come at once.
const PAGE: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Pull,
    Issue,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    #[default]
    Open,
    Closed,
    Merged,
}
impl Filter {
    pub fn all(kind: Kind) -> &'static [Self] {
        match kind {
            Kind::Pull => &[Self::Open, Self::Closed, Self::Merged],
            Kind::Issue => &[Self::Open, Self::Closed],
        }
    }
    fn state(self) -> &'static str {
        match self {
            Self::Open => "OPEN",
            Self::Closed => "CLOSED",
            Self::Merged => "MERGED",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Open,
    Draft,
    Merged,
    Closed,
    /// An issue that was solved, or that nobody will.
    Completed,
    NotPlanned,
}
impl State {
    pub fn is_open(self) -> bool {
        matches!(self, Self::Open | Self::Draft)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Checks {
    #[default]
    None,
    Waiting,
    Passed,
    Failed,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Review {
    #[default]
    None,
    Wanted,
    Approved,
    Changes,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tag {
    pub name: String,
    pub color: u32,
}
/// A row of the list, and the head of what it opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub number: u64,
    pub title: String,
    pub state: State,
    pub author: String,
    /// Seconds since 1970.
    pub created: u64,
    pub tags: Vec<Tag>,
    pub comments: usize,
    pub checks: Checks,
    pub review: Review,
}
#[derive(Clone, Debug, Default)]
pub struct List {
    pub items: Vec<Item>,
    pub total: usize,
    /// Where the next ones begin.
    pub next: Option<String>,
    /// What this repository was forked from.
    pub parent: Option<Slug>,
    /// Someone turned issues off.
    pub off: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Check {
    pub name: String,
    pub state: Checks,
}
#[derive(Clone, Debug, Default)]
pub struct Said {
    pub author: String,
    pub at: u64,
    pub body: Vec<Block>,
    /// A review and what came of it.
    pub review: Option<Review>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fits {
    /// GitHub is still working it out.
    #[default]
    Unknown,
    Yes,
    Conflicts,
    /// A rule of the repository is in the way.
    Blocked,
    Behind,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    #[default]
    Merge,
    Squash,
    Rebase,
}
impl Method {
    pub fn api(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Squash => "squash",
            Self::Rebase => "rebase",
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Pull {
    pub base: String,
    pub head: String,
    /// The commit on show. A merge is of this one or of none.
    pub commit: String,
    /// Where the branch is, unless that repository is gone.
    pub from: Option<Slug>,
    pub crosses: bool,
    pub added: u64,
    pub removed: u64,
    pub files: u64,
    pub commits: u64,
    pub fits: Fits,
    pub checks: Vec<Check>,
    pub methods: Vec<Method>,
    pub can_merge: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Detail {
    pub item: Item,
    pub body: Vec<Block>,
    pub said: Vec<Said>,
    /// How many comments are only on GitHub.
    pub older: usize,
    pub can_close: bool,
    pub locked: bool,
    pub pull: Option<Pull>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Owner {
    pub login: String,
    pub person: bool,
    /// Whether this account may make a repository there.
    pub can_create: bool,
}
/// What has to be known about a repository before something is made in it.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub owners: Vec<Owner>,
    pub slug: Option<Slug>,
    pub can_fork: bool,
    /// The forks of this one that belong to `owners`.
    pub forks: Vec<Slug>,
}

/// Text of somebody else: nothing that moves the cursor or turns the direction
/// of what comes after it, and no more than `most` letters.
pub fn clean(text: &str, most: usize) -> String {
    let mut all = String::with_capacity(text.len().min(most * 4));
    let mut long = false;
    for (n, c) in text
        .chars()
        .filter(|c| *c != '\r')
        .filter(|c| !is_trick(*c))
        .enumerate()
    {
        if n == most {
            long = true;
            break;
        }
        all.push(if c == '\t' { ' ' } else { c })
    }
    if long {
        all.push('…')
    }
    all
}
fn is_trick(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\t'))
        || matches!(c,
            '\u{061C}' | '\u{200B}'..='\u{200C}' | '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}')
}
/// In one line.
fn line(text: &str, most: usize) -> String {
    clean(&text.split_whitespace().collect::<Vec<_>>().join(" "), most)
}
/// The seconds of “2026-03-14T15:09:26Z”.
pub fn seconds(text: &str) -> Option<u64> {
    let part = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (part(0..4)?, part(5..7)?, part(8..10)?);
    let (h, min, s) = (part(11..13)?, part(14..16)?, part(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Years that begin in March, so that the day of a leap year is the last.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + min * 60 + s).ok()
}

/// Reads one field after another and is fine with what is not there.
trait Has {
    fn at(&self, path: &str) -> &Value;
    fn text(&self, path: &str) -> &str;
    fn number(&self, path: &str) -> u64;
    fn is(&self, path: &str) -> bool;
    fn list(&self, path: &str) -> &[Value];
}
impl Has for Value {
    fn at(&self, path: &str) -> &Value {
        path.split('/')
            .try_fold(self, |v, key| v.get(key))
            .unwrap_or(&Value::Null)
    }
    fn text(&self, path: &str) -> &str {
        self.at(path).as_str().unwrap_or_default()
    }
    fn number(&self, path: &str) -> u64 {
        self.at(path).as_u64().unwrap_or(0)
    }
    fn is(&self, path: &str) -> bool {
        self.at(path).as_bool().unwrap_or(false)
    }
    fn list(&self, path: &str) -> &[Value] {
        self.at(path).as_array().map_or(&[], Vec::as_slice)
    }
}

/// The account of someone, or the ghost GitHub shows for those who left.
fn who(v: &Value) -> String {
    match v.text("author/login") {
        "" => "ghost".into(),
        login => line(login, 60),
    }
}
fn checks(state: &str) -> Checks {
    match state {
        "SUCCESS" | "NEUTRAL" | "SKIPPED" => Checks::Passed,
        "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED"
        | "STARTUP_FAILURE" | "STALE" => Checks::Failed,
        "" => Checks::None,
        _ => Checks::Waiting,
    }
}
fn review(state: &str) -> Review {
    match state {
        "APPROVED" => Review::Approved,
        "CHANGES_REQUESTED" => Review::Changes,
        "REVIEW_REQUIRED" => Review::Wanted,
        _ => Review::None,
    }
}
fn item(v: &Value) -> Item {
    let state = match (v.text("state"), v.is("isDraft"), v.text("stateReason")) {
        ("MERGED", ..) => State::Merged,
        ("CLOSED", _, "COMPLETED") => State::Completed,
        ("CLOSED", _, "NOT_PLANNED" | "DUPLICATE") => State::NotPlanned,
        ("CLOSED", ..) => State::Closed,
        (_, true, _) => State::Draft,
        _ => State::Open,
    };
    let tags = v.list("labels/nodes").iter().map(|l| Tag {
        name: line(l.text("name"), 50),
        color: u32::from_str_radix(l.text("color"), 16).unwrap_or(0x888888) & 0xFFFFFF,
    });
    Item {
        number: v.number("number"),
        title: line(v.text("title"), 300),
        state,
        author: who(v),
        created: seconds(v.text("createdAt")).unwrap_or(0),
        tags: tags.collect(),
        comments: v.number("comments/totalCount") as usize,
        checks: v.list("commits/nodes").first().map_or_default(|c| {
            checks(c.text("commit/statusCheckRollup/state"))
        }),
        review: review(v.text("reviewDecision")),
    }
}

pub(super) const PULLS: &str = "query($owner:String!,$name:String!,$states:[PullRequestState!],$first:Int!,$after:String){
repository(owner:$owner,name:$name){isFork parent{nameWithOwner}
 pullRequests(first:$first,after:$after,states:$states,orderBy:{field:CREATED_AT,direction:DESC}){
totalCount pageInfo{hasNextPage endCursor} nodes{number title state isDraft createdAt author{login}
 labels(first:8){nodes{name color}} comments{totalCount} reviewDecision
 commits(last:1){nodes{commit{statusCheckRollup{state}}}}}}}}";
pub(super) const ISSUES: &str = "query($owner:String!,$name:String!,$states:[IssueState!],$first:Int!,$after:String){
repository(owner:$owner,name:$name){isFork parent{nameWithOwner} hasIssuesEnabled
 issues(first:$first,after:$after,states:$states,orderBy:{field:CREATED_AT,direction:DESC}){
totalCount pageInfo{hasNextPage endCursor} nodes{number title state stateReason createdAt author{login}
 labels(first:8){nodes{name color}} comments{totalCount}}}}}";
pub(super) const PULL: &str = "query($owner:String!,$name:String!,$number:Int!){
repository(owner:$owner,name:$name){viewerPermission isArchived mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed
 item:pullRequest(number:$number){number title state isDraft createdAt author{login} body locked viewerCanUpdate
 labels(first:20){nodes{name color}} reviewDecision baseRefName headRefName headRefOid isCrossRepository
 headRepository{nameWithOwner} mergeable mergeStateStatus additions deletions changedFiles
 size:commits{totalCount} commits(last:1){nodes{commit{statusCheckRollup{state contexts(first:50){nodes{
__typename ... on CheckRun{name conclusion status} ... on StatusContext{context state}}}}}}}
 reviews(last:20){nodes{author{login} state submittedAt body}}
 comments(last:60){totalCount nodes{author{login} createdAt body}}}}}";
pub(super) const ISSUE: &str = "query($owner:String!,$name:String!,$number:Int!){
repository(owner:$owner,name:$name){viewerPermission isArchived
 item:issue(number:$number){number title state stateReason createdAt author{login} body locked viewerCanUpdate
 labels(first:20){nodes{name color}} comments(last:60){totalCount nodes{author{login} createdAt body}}}}}";
pub(super) const ME: &str = "query{viewer{login organizations(first:50){nodes{login viewerCanCreateRepositories}}}}";
pub(super) const FACTS: &str = "query($owner:String!,$name:String!){
viewer{login organizations(first:50){nodes{login viewerCanCreateRepositories}}}
 repository(owner:$owner,name:$name){nameWithOwner forkingAllowed
 forks(first:50,affiliations:[OWNER,ORGANIZATION_MEMBER],ownerAffiliations:[OWNER,ORGANIZATION_MEMBER]){nodes{nameWithOwner}}}}";
pub(super) const BRANCH: &str = "query($owner:String!,$name:String!,$ref:String!,$branch:String!){
repository(owner:$owner,name:$name){defaultBranchRef{name} isArchived
 parent{nameWithOwner defaultBranchRef{name} refs(refPrefix:\"refs/heads/\",first:100){nodes{name}}
 pullRequests(first:20,headRefName:$branch,states:OPEN){nodes{number headRepositoryOwner{login}}}}
 ref(qualifiedName:$ref){target{oid}}
 pullRequests(first:20,headRefName:$branch,states:OPEN){nodes{number headRepositoryOwner{login}}}
 refs(refPrefix:\"refs/heads/\",first:100){nodes{name}}}}";

/// Some of what there is, beginning after `after`.
pub fn list(
    hub: &Hub,
    slug: &Slug,
    kind: Kind,
    filter: Filter,
    after: Option<&str>,
    stop: &Stop,
) -> Result<List, Trouble> {
    let values = json!({
        "owner": slug.owner, "name": slug.name, "states": [filter.state()],
        "first": PAGE, "after": after,
    });
    let query = match kind {
        Kind::Pull => PULLS,
        Kind::Issue => ISSUES,
    };
    Ok(read_list(&hub.ask(query, values, "repository", stop)?, kind))
}
pub fn read_list(data: &Value, kind: Kind) -> List {
    let repo = data.at("repository");
    let all = repo.at(match kind {
        Kind::Pull => "pullRequests",
        Kind::Issue => "issues",
    });
    List {
        items: all
            .list("nodes")
            .iter()
            .filter(|v| v.is_object())
            .map(item)
            .collect(),
        total: all.number("totalCount") as usize,
        next: all
            .is("pageInfo/hasNextPage")
            .then(|| all.text("pageInfo/endCursor").to_owned())
            .filter(|c| !c.is_empty()),
        parent: Slug::full(repo.text("parent/nameWithOwner")),
        off: kind == Kind::Issue && repo.at("hasIssuesEnabled") == &Value::Bool(false),
    }
}
pub fn detail(
    hub: &Hub,
    slug: &Slug,
    kind: Kind,
    number: u64,
    stop: &Stop,
) -> Result<Detail, Trouble> {
    let values = json!({ "owner": slug.owner, "name": slug.name, "number": number });
    let query = match kind {
        Kind::Pull => PULL,
        Kind::Issue => ISSUE,
    };
    let data = hub.ask(query, values, "repository", stop)?;
    read_detail(&data, kind).ok_or(Trouble::Hidden)
}
pub fn read_detail(data: &Value, kind: Kind) -> Option<Detail> {
    let repo = data.at("repository");
    let v = repo.at("item");
    if !v.is_object() {
        return None;
    }
    let writes = matches!(repo.text("viewerPermission"), "ADMIN" | "MAINTAIN" | "WRITE");
    let archived = repo.is("isArchived");
    let talk = v.list("comments/nodes").iter().map(|c| Said {
        author: who(c),
        at: seconds(c.text("createdAt")).unwrap_or(0),
        body: text::read(c.text("body")),
        review: None,
    });
    let reviews = v.list("reviews/nodes").iter().filter_map(|r| {
        let what = review(r.text("state"));
        let body = text::read(r.text("body"));
        // Those who only wrote next to a line said nothing here.
        (what != Review::None || !body.is_empty()).then(|| Said {
            author: who(r),
            at: seconds(r.text("submittedAt")).unwrap_or(0),
            body,
            review: Some(what),
        })
    });
    let mut said: Vec<_> = talk.chain(reviews).collect();
    said.sort_by_key(|s| s.at);
    let shown = v.list("comments/nodes").len();
    let pull = (kind == Kind::Pull).then(|| {
        let last = v.list("commits/nodes").first().unwrap_or(&Value::Null);
        let runs = last.list("commit/statusCheckRollup/contexts/nodes");
        let state = |c: &Value| match c.text("__typename") {
            "StatusContext" => checks(c.text("state")),
            _ if c.text("status") != "COMPLETED" => Checks::Waiting,
            _ => checks(c.text("conclusion")),
        };
        let mut list: Vec<_> = runs
            .iter()
            .map(|c| Check {
                name: line([c.text("name"), c.text("context")].concat().as_str(), 120),
                state: state(c),
            })
            .collect();
        // What has to be looked at comes first.
        list.sort_by_key(|c| match c.state {
            Checks::Failed => 0,
            Checks::Waiting => 1,
            _ => 2,
        });
        let methods = [
            ("mergeCommitAllowed", Method::Merge),
            ("squashMergeAllowed", Method::Squash),
            ("rebaseMergeAllowed", Method::Rebase),
        ];
        Pull {
            base: line(v.text("baseRefName"), 255),
            head: line(v.text("headRefName"), 255),
            commit: v.text("headRefOid").to_owned(),
            from: Slug::full(v.text("headRepository/nameWithOwner")),
            crosses: v.is("isCrossRepository"),
            added: v.number("additions"),
            removed: v.number("deletions"),
            files: v.number("changedFiles"),
            commits: v.number("size/totalCount"),
            fits: match (v.text("mergeable"), v.text("mergeStateStatus")) {
                ("CONFLICTING", _) => Fits::Conflicts,
                (_, "BLOCKED") => Fits::Blocked,
                (_, "BEHIND") => Fits::Behind,
                ("MERGEABLE", _) => Fits::Yes,
                _ => Fits::Unknown,
            },
            checks: list,
            methods: methods
                .into_iter()
                .filter(|(key, _)| repo.is(key))
                .map(|(_, method)| method)
                .collect(),
            can_merge: writes && !archived,
        }
    });
    Some(Detail {
        item: item(v),
        body: text::read(v.text("body")),
        said,
        older: (v.number("comments/totalCount") as usize).saturating_sub(shown),
        can_close: (writes || v.is("viewerCanUpdate")) && !archived,
        locked: (v.is("locked") && !writes) || archived,
        pull,
    })
}
/// Who is signed in, and where they can make repositories.
pub fn me(hub: &Hub, stop: &Stop) -> Result<Facts, Trouble> {
    Ok(read_facts(&hub.ask(ME, json!({}), "viewer", stop)?))
}
pub fn facts(hub: &Hub, slug: &Slug, stop: &Stop) -> Result<Facts, Trouble> {
    let values = json!({ "owner": slug.owner, "name": slug.name });
    Ok(read_facts(&hub.ask(FACTS, values, "repository", stop)?))
}
pub fn read_facts(data: &Value) -> Facts {
    let mut owners = vec![Owner {
        login: data.text("viewer/login").to_owned(),
        person: true,
        can_create: true,
    }];
    owners.extend(
        data.list("viewer/organizations/nodes")
            .iter()
            .map(|o| Owner {
                login: o.text("login").to_owned(),
                person: false,
                can_create: o.is("viewerCanCreateRepositories"),
            }),
    );
    owners.retain(|o| gh::is_login(&o.login));
    let repo = data.at("repository");
    let ours = |s: &Slug| owners.iter().any(|o| o.login.eq_ignore_ascii_case(&s.owner));
    let forks = repo
        .list("forks/nodes")
        .iter()
        .filter_map(|f| Slug::full(f.text("nameWithOwner")))
        .filter(ours)
        .collect();
    Facts {
        slug: Slug::full(repo.text("nameWithOwner")),
        can_fork: repo.is("forkingAllowed"),
        forks,
        owners,
    }
}

/// How a branch of this Mac stands on GitHub.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Standing {
    /// The commit GitHub has for it, if it has the branch.
    pub commit: Option<String>,
    pub main: String,
    pub branches: Vec<String>,
    pub archived: bool,
    /// The original of a fork, with its main branch and all of them.
    pub parent: Option<(Slug, String, Vec<String>)>,
    /// The pull requests from it that are open: here, and in the original.
    pub open: Vec<(Slug, u64)>,
}
pub fn standing(hub: &Hub, slug: &Slug, branch: &str, stop: &Stop) -> Result<Standing, Trouble> {
    let values = json!({
        "owner": slug.owner, "name": slug.name,
        "ref": format!("refs/heads/{branch}"), "branch": branch,
    });
    Ok(read_standing(
        &hub.ask(BRANCH, values, "repository", stop)?,
        slug,
    ))
}
pub fn read_standing(data: &Value, slug: &Slug) -> Standing {
    let repo = data.at("repository");
    let open = |of: &Value, at: &Slug| -> Vec<(Slug, u64)> {
        of.list("pullRequests/nodes")
            .iter()
            // A branch of the same name in the fork of someone else is not it.
            .filter(|p| {
                p.text("headRepositoryOwner/login")
                    .eq_ignore_ascii_case(&slug.owner)
            })
            .map(|p| (at.clone(), p.number("number")))
            .collect()
    };
    let names = |of: &Value| -> Vec<String> {
        let all = of.list("refs/nodes").iter();
        all.map(|r| line(r.text("name"), 255)).collect()
    };
    let parent = Slug::full(repo.text("parent/nameWithOwner"));
    let mut all = open(repo, slug);
    if let Some(parent) = &parent {
        all.extend(open(repo.at("parent"), parent))
    }
    Standing {
        commit: repo.at("ref/target/oid").as_str().map(str::to_owned),
        main: line(repo.text("defaultBranchRef/name"), 255),
        branches: names(repo),
        archived: repo.is("isArchived"),
        parent: parent.map(|p| {
            let main = line(repo.text("parent/defaultBranchRef/name"), 255);
            (p, main, names(repo.at("parent")))
        }),
        open: all,
    }
}

// What changes something on GitHub. Each is called by one click on a button
// that says so, and by nothing else.

pub fn create_issue(
    hub: &Hub,
    slug: &Slug,
    title: &str,
    body: &str,
    stop: &Stop,
) -> Result<u64, Trouble> {
    let path = format!("{}/issues", slug.api());
    let made = hub.rest(
        "POST",
        &path,
        Some(&json!({ "title": title, "body": body })),
        stop,
    )?;
    Ok(made.number("number"))
}
/// What a pull request is made of. `head` is a branch, of `from` if that is
/// not the repository it goes to.
pub struct NewPull<'a> {
    pub to: &'a Slug,
    pub from: &'a Slug,
    pub head: &'a str,
    pub base: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub draft: bool,
}
impl NewPull<'_> {
    pub fn body(&self) -> Value {
        let head = if self.to.is(self.from) {
            self.head.to_owned()
        } else {
            format!("{}:{}", self.from.owner, self.head)
        };
        json!({
            "title": self.title, "body": self.body, "head": head,
            "base": self.base, "draft": self.draft,
        })
    }
}
pub fn create_pull(hub: &Hub, new: &NewPull, stop: &Stop) -> Result<u64, Trouble> {
    let path = format!("{}/pulls", new.to.api());
    Ok(hub
        .rest("POST", &path, Some(&new.body()), stop)?
        .number("number"))
}
pub fn comment(
    hub: &Hub,
    slug: &Slug,
    number: u64,
    body: &str,
    stop: &Stop,
) -> Result<(), Trouble> {
    let path = format!("{}/issues/{number}/comments", slug.api());
    hub.rest("POST", &path, Some(&json!({ "body": body })), stop)?;
    Ok(())
}
pub fn set_open(
    hub: &Hub,
    slug: &Slug,
    kind: Kind,
    number: u64,
    open: bool,
    planned: bool,
    stop: &Stop,
) -> Result<(), Trouble> {
    let (part, mut body) = match kind {
        Kind::Pull => ("pulls", json!({})),
        Kind::Issue => (
            "issues",
            json!({ "state_reason": match (open, planned) {
                (true, _) => "reopened",
                (false, true) => "completed",
                (false, false) => "not_planned",
            }}),
        ),
    };
    body["state"] = json!(if open { "open" } else { "closed" });
    let path = format!("{}/{part}/{number}", slug.api());
    hub.rest("PATCH", &path, Some(&body), stop)?;
    Ok(())
}
/// `commit` is the one that was on show: if someone pushed since then, GitHub
/// refuses.
pub fn merge(
    hub: &Hub,
    slug: &Slug,
    number: u64,
    method: Method,
    commit: &str,
    stop: &Stop,
) -> Result<(), Trouble> {
    let path = format!("{}/pulls/{number}/merge", slug.api());
    let body = json!({ "merge_method": method.api(), "sha": commit });
    hub.rest("PUT", &path, Some(&body), stop)?;
    Ok(())
}
/// The new repository, empty. The person themself is not named to GitHub.
pub fn create_repo(
    hub: &Hub,
    owner: &Owner,
    name: &str,
    description: &str,
    private: bool,
    stop: &Stop,
) -> Result<Slug, Trouble> {
    let refused = || Trouble::Said(tr("This is not a name GitHub knows."));
    if !gh::is_name(name) || !gh::is_login(&owner.login) {
        return Err(refused());
    }
    let path = if owner.person {
        "user/repos".to_owned()
    } else {
        format!("orgs/{}/repos", owner.login)
    };
    let mut body = json!({ "name": name, "description": description, "private": private, "auto_init": false });
    if !owner.person {
        body["visibility"] = json!(if private { "private" } else { "public" });
    }
    let made = hub.rest("POST", &path, Some(&body), stop)?;
    Slug::full(made.text("full_name")).ok_or_else(refused)
}
/// Ask for a fork. GitHub makes it afterwards, on its own.
pub fn fork(
    hub: &Hub,
    of: &Slug,
    owner: &Owner,
    name: &str,
    stop: &Stop,
) -> Result<Slug, Trouble> {
    let refused = || Trouble::Said(tr("This is not a name GitHub knows."));
    if !gh::is_name(name) || !gh::is_login(&owner.login) {
        return Err(refused());
    }
    let mut body = json!({ "name": name, "default_branch_only": false });
    if !owner.person {
        body["organization"] = json!(owner.login);
    }
    let made = hub.rest("POST", &format!("{}/forks", of.api()), Some(&body), stop)?;
    Slug::full(made.text("full_name")).ok_or_else(refused)
}
