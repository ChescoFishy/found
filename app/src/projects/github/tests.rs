//! Nothing here gets to GitHub: `gh` is a script that says what a test wants,
//! and a folder is where Git sends things.
use super::{
    data::{Checks, Fits, Method, NewPull, Owner, Review, State as Stand},
    fork::Edit,
    gh::{End, drive, hide_secrets, is_login, is_name, judge, judge_git},
    local::{Branch, Remote, Stock},
    publish::{Begin, License, Made},
    sheet::{Obstacle, Progress, blocks},
    text::{Block, Style},
    *,
};
use archive::Stop;
use git::{command, output};
use projects::tests::{Fixture, run};
use serde_json::{Value, json};
use std::{cell::RefCell, process::Command, sync::Mutex};

thread_local! {
    /// The folder that is github.com for the test on this thread.
    pub(super) static FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}
fn never() -> Stop {
    Stop::default()
}

/// A program that takes the place of `gh`, one answer after another.
struct Fake {
    dir: PathBuf,
    said: usize,
}
impl Fake {
    fn new(f: &Fixture) -> Self {
        let dir = f.0.join("fake gh");
        fs::create_dir(&dir).unwrap();
        let program = dir.join("gh");
        let script = r#"#!/bin/sh
dir="$(dirname "$0")"
if [ "$1" = config ]; then cat "$dir/protocol" 2>/dev/null; exit 0; fi
n=$(($(cat "$dir/asked" 2>/dev/null || echo 0) + 1))
echo $n > "$dir/asked"
for arg in "$@"; do printf '%s\0' "$arg"; done > "$dir/args.$n"
case "$*" in *--input*) cat > "$dir/body.$n" ;; esac
[ -f "$dir/do.$n" ] && . "$dir/do.$n"
cat "$dir/out.$n" 2>/dev/null
[ -f "$dir/err.$n" ] && cat "$dir/err.$n" >&2
exit "$(cat "$dir/code.$n" 2>/dev/null || echo 9)"
"#;
        fs::write(&program, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir, said: 0 }
    }
    fn hub(&self) -> Hub {
        Hub {
            program: self.dir.join("gh"),
        }
    }
    fn answer(&mut self, code: i32, out: &Value, err: &str) {
        self.said += 1;
        let n = self.said;
        fs::write(self.dir.join(format!("out.{n}")), out.to_string()).unwrap();
        fs::write(self.dir.join(format!("err.{n}")), err).unwrap();
        fs::write(self.dir.join(format!("code.{n}")), code.to_string()).unwrap();
    }
    fn fine(&mut self, out: Value) {
        self.answer(0, &out, "")
    }
    /// Something in the shell before the answer that comes next.
    fn first(&self, script: &str) {
        fs::write(self.dir.join(format!("do.{}", self.said + 1)), script).unwrap()
    }
    fn asked(&self) -> usize {
        let asked = fs::read_to_string(self.dir.join("asked")).unwrap_or_default();
        asked.trim().parse().unwrap_or(0)
    }
    fn args(&self, n: usize) -> Vec<String> {
        let raw = fs::read_to_string(self.dir.join(format!("args.{n}"))).unwrap();
        raw.split_terminator('\0').map(str::to_owned).collect()
    }
    fn body(&self, n: usize) -> Value {
        serde_json::from_slice(&fs::read(self.dir.join(format!("body.{n}"))).unwrap()).unwrap()
    }
}
fn slug(text: &str) -> Slug {
    Slug::full(text).unwrap()
}
fn me() -> Owner {
    Owner {
        login: "someone".into(),
        person: true,
        can_create: true,
    }
}
fn club() -> Owner {
    Owner {
        login: "orbit-club".into(),
        person: false,
        can_create: true,
    }
}
fn ask(root: &Path, args: &[&str]) -> String {
    let raw = output(command(root).args(args)).unwrap();
    String::from_utf8(raw).unwrap().trim().to_owned()
}
fn said(text: &str) -> Trouble {
    Trouble::Said(text.into())
}
/// github.com as a folder, with a bare copy of `root` at `at`.
fn put_there(f: &Fixture, root: &Path, at: &str) -> PathBuf {
    let hub = f.0.join("github.com");
    let bare = hub.join(format!("{at}.git"));
    fs::create_dir_all(bare.parent().unwrap()).unwrap();
    output(command(root).args(["clone", "--quiet", "--bare", "."]).arg(&bare)).unwrap();
    FOLDER.set(Some(hub));
    bare
}

#[::core::prelude::v1::test]
fn a_remote_is_a_repository_only_on_github() {
    for text in [
        "https://github.com/nightowl/orbit.git",
        "https://github.com/nightowl/orbit",
        "https://user:pass@github.com/nightowl/orbit.git",
        "git@github.com:nightowl/orbit.git",
        "ssh://git@github.com/nightowl/orbit.git",
        "ssh://git@ssh.github.com:443/nightowl/orbit.git",
    ] {
        assert_eq!(Slug::of(text), Some(slug("nightowl/orbit")), "{text}");
    }
    for text in [
        "",
        "/Users/me/orbit.git",
        "https://gitlab.com/nightowl/orbit.git",
        "https://github.com.example.invalid/nightowl/orbit",
        "https://github.com/nightowl",
        "https://github.com/nightowl/orbit/pulls",
        "https://github.com/--method/orbit",
        "https://github.com/nightowl/..",
        "https://github.com/night%2Fowl/orbit",
        "https://github.com/nightowl/or bit",
    ] {
        assert_eq!(Slug::of(text), None, "{text}");
    }
    assert!(slug("NightOwl/Orbit").is(&slug("nightowl/orbit")));
    let orbit = slug("nightowl/orbit");
    assert_eq!(orbit.remote(false), "https://github.com/nightowl/orbit.git");
    assert_eq!(orbit.remote(true), "git@github.com:nightowl/orbit.git");
}
#[::core::prelude::v1::test]
fn names_can_neither_be_options_nor_other_places() {
    assert!(is_login("night-owl") && is_name("tide.api_2"));
    for bad in ["", "-x", "a/b", "a b", "a?b", "a%2e", "ñ"] {
        assert!(!is_login(bad) && !is_name(bad), "{bad}");
    }
    assert!(!is_name("..") && !is_name(".") && !is_name(&"a".repeat(101)));
    assert_eq!(publish::repo_name("  My new project! "), "My-new-project");
    assert_eq!(publish::repo_name("café.git"), "caf");
    assert_eq!(publish::repo_name("--help"), "help");
    assert_eq!(publish::repo_name("🌙"), "");
    assert!(publish::is_folder_name("My new project"));
    for bad in ["", ".", "..", "a/b", ".hidden", "a:b"] {
        assert!(!publish::is_folder_name(bad), "{bad}");
    }
}
#[::core::prelude::v1::test]
fn what_went_wrong_is_told_apart() {
    let null = Value::Null;
    let signed_out = "To get started with GitHub CLI, please run:  gh auth login";
    assert_eq!(judge(4, signed_out, &null), Trouble::SignedOut);
    assert_eq!(
        judge(1, "gh: Bad credentials (HTTP 401)", &json!({"message": "Bad credentials"})),
        Trouble::SignedOut
    );
    assert_eq!(
        judge(1, "error connecting to api.github.com\ncheck your internet connection", &null),
        Trouble::Offline
    );
    let limit = json!({"message": "API rate limit exceeded for user ID 1."});
    assert_eq!(judge(1, "gh: … (HTTP 403)", &limit), Trouble::Limited);
    let limit = json!({"errors": [{"type": "RATE_LIMITED", "message": "wait"}]});
    assert_eq!(judge(1, "gh: wait", &limit), Trouble::Limited);
    let gone = json!({"data": {"repository": null}, "errors": [{"type": "NOT_FOUND", "message": "no"}]});
    assert_eq!(judge(1, "gh: no", &gone), Trouble::Hidden);
    assert_eq!(judge(1, "gh: Not Found (HTTP 404)", &null), Trouble::Hidden);
    assert_eq!(judge(1, "gh: x (HTTP 502)", &null), Trouble::Slow);
    let no = json!({"message": "Must have push access"});
    assert_eq!(
        judge(1, "gh: Must have push access (HTTP 403)", &no),
        Trouble::Forbidden("Must have push access".into())
    );
    // The reasons, without what only says that there are some.
    let failed = json!({"message": "Validation Failed", "errors": [
        {"message": "No commits between main and dark"},
        {"resource": "PullRequest", "field": "head", "code": "missing_field"},
    ]});
    assert_eq!(
        judge(1, "gh: Validation Failed (HTTP 422)", &failed),
        said("No commits between main and dark\nhead: missing field")
    );
    let head = json!({"message": "Head branch was modified. Review and try the merge again."});
    assert_eq!(
        judge(1, "gh: … (HTTP 409)", &head),
        said("Head branch was modified. Review and try the merge again.")
    );
}
#[::core::prelude::v1::test]
fn git_is_understood_as_well() {
    let offline = "fatal: unable to access 'x': Could not resolve host: github.com";
    assert_eq!(judge_git(offline), Trouble::Offline);
    assert_eq!(judge_git("ERROR: Repository not found."), Trouble::Hidden);
    for text in [
        "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
        "remote: error: GH007: Your push would publish a private email address.",
        "remote: error: GH013: Repository rule violations found",
        "remote: error: GH001: Large files detected.",
    ] {
        let Trouble::Said(told) = judge_git(text) else {
            panic!("{text}")
        };
        assert!(!told.contains("GH0") && !told.contains("fatal"), "{told}");
    }
}
#[::core::prelude::v1::test]
fn no_error_shows_a_token() {
    let token = format!("ghp_{}", "a1".repeat(18));
    let text = format!("fatal: https://me:{token}@github.com/a/b.git said {token}, github_pat_1_2x.");
    assert_eq!(
        hide_secrets(&text),
        "fatal: https://github.com/a/b.git said •••, •••."
    );
    assert_eq!(hide_secrets("mail me@example.invalid"), "mail me@example.invalid");
    let r = Remote {
        name: "origin".into(),
        urls: vec!["https://me:secret@github.com/a/b".into()],
        sends: vec![],
    };
    assert_eq!(r.shown(), "https://github.com/a/b");
}
#[::core::prelude::v1::test]
fn text_of_others_is_cut_and_cleaned() {
    assert_eq!(data::clean("a\u{202E}b\u{0}c\u{1B}[31m\r\nd\te", 99), "abc[31m\nd e");
    assert_eq!(data::clean("ñandú", 3), "ñan…");
    assert_eq!(data::clean("👩‍🚀", 9), "👩‍🚀");
    assert_eq!(data::seconds("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(data::seconds("2024-02-29T12:30:05Z"), Some(1_709_209_805));
    assert_eq!(data::seconds("2026-12-31T23:59:59Z"), Some(1_798_761_599));
    for bad in ["", "yesterday", "2026-13-01T00:00:00Z", "2026-01-01", "ñ026-01-01T00:00:00Z"] {
        assert_eq!(data::seconds(bad), None, "{bad}");
    }
}
#[::core::prelude::v1::test]
fn reads_a_list_even_with_parts_missing() {
    let data = json!({"repository": {
        "parent": {"nameWithOwner": "nightowl/orbit"},
        "pullRequests": {
            "totalCount": 70, "pageInfo": {"hasNextPage": true, "endCursor": "Y3Vyc29y"},
            "nodes": [
                {"number": 7, "title": "Two\nlines", "state": "OPEN", "isDraft": true,
                 "createdAt": "1970-01-02T00:00:00Z", "author": {"login": "mira"},
                 "labels": {"nodes": [{"name": "bug", "color": "d73a4a"}, {"name": "odd", "color": "zz"}]},
                 "comments": {"totalCount": 3}, "reviewDecision": "CHANGES_REQUESTED",
                 "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]}},
                null,
                {"number": 6, "state": "MERGED", "author": null,
                 "commits": {"nodes": [{"commit": {"statusCheckRollup": null}}]}},
            ]}}});
    let list = data::read_list(&data, Kind::Pull);
    assert_eq!((list.total, list.items.len(), list.next.as_deref()), (70, 2, Some("Y3Vyc29y")));
    assert_eq!(list.parent, Some(slug("nightowl/orbit")));
    let first = &list.items[0];
    assert_eq!((&*first.title, first.state, first.created), ("Two lines", Stand::Draft, 86_400));
    assert_eq!((first.checks, first.review), (Checks::Failed, Review::Changes));
    assert_eq!((first.tags[0].color, first.tags[1].color), (0xD73A4A, 0x888888));
    let last = &list.items[1];
    assert_eq!((&*last.author, last.state, last.checks), ("ghost", Stand::Merged, Checks::None));
    let off = json!({"repository": {"hasIssuesEnabled": false, "issues": {"nodes": []}}});
    assert!(data::read_list(&off, Kind::Issue).off);
    assert!(!data::read_list(&off, Kind::Pull).off);
    assert!(data::read_list(&Value::Null, Kind::Pull).items.is_empty());
}
fn a_pull() -> Value {
    json!({"repository": {
        "viewerPermission": "WRITE", "isArchived": false,
        "mergeCommitAllowed": false, "squashMergeAllowed": true, "rebaseMergeAllowed": true,
        "item": {
            "number": 7, "title": "Trails", "state": "OPEN", "body": "# Hi", "locked": true,
            "baseRefName": "main", "headRefName": "trails", "headRefOid": "abc",
            "isCrossRepository": true, "headRepository": null,
            "mergeable": "CONFLICTING", "mergeStateStatus": "DIRTY",
            "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE", "contexts": {"nodes": [
                {"__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "SUCCESS"},
                {"__typename": "CheckRun", "name": "lint", "status": "QUEUED", "conclusion": null},
                {"__typename": "StatusContext", "context": "deploy", "state": "ERROR"},
            ]}}}}]},
            "comments": {"totalCount": 61, "nodes": [
                {"author": {"login": "b"}, "createdAt": "2026-01-03T00:00:00Z", "body": "later"}]},
            "reviews": {"nodes": [
                {"author": {"login": "a"}, "state": "APPROVED", "submittedAt": "2026-01-02T00:00:00Z", "body": ""},
                {"author": {"login": "c"}, "state": "COMMENTED", "submittedAt": "2026-01-02T00:00:00Z", "body": ""}]},
        }}})
}
#[::core::prelude::v1::test]
fn reads_a_pull_request_with_its_checks_and_talk() {
    let mut raw = a_pull();
    let one = data::read_detail(&raw, Kind::Pull).unwrap();
    let pull = one.pull.unwrap();
    assert_eq!(pull.methods, [Method::Squash, Method::Rebase]);
    assert_eq!((pull.fits, pull.can_merge, pull.from), (Fits::Conflicts, true, None));
    let checks: Vec<_> = pull.checks.iter().map(|c| &*c.name).collect();
    assert_eq!(checks, ["deploy", "lint", "build"]);
    // In the order they were said, without the review that says nothing.
    let talk: Vec<_> = one.said.iter().map(|s| (&*s.author, s.review)).collect();
    assert_eq!(talk, [("a", Some(Review::Approved)), ("b", None)]);
    assert_eq!((one.older, one.can_close, one.locked), (60, true, false));
    // Someone who can only read.
    raw["repository"]["viewerPermission"] = json!("READ");
    let one = data::read_detail(&raw, Kind::Pull).unwrap();
    assert!(!one.pull.unwrap().can_merge && !one.can_close && one.locked);
    raw["repository"]["item"] = Value::Null;
    assert!(data::read_detail(&raw, Kind::Pull).is_none());
}
#[::core::prelude::v1::test]
fn reads_markdown_without_following_it() {
    let blocks = text::read(
        "# Title\nSome **bold** and `code`\nof [a link](https://example.invalid/x)\n\n- [x] done\n  1. one\n> said\n```rust\nlet a = 1;\n```\n![a cat](file:///etc/passwd)<!-- hidden -->\n---",
    );
    let Block::Words(words) = &blocks[1] else {
        panic!("{blocks:?}")
    };
    assert_eq!(&*words.text, "Some bold and code\nof a link");
    assert_eq!(words.styles, [(5..9, Style::Strong), (14..18, Style::Code)]);
    assert!(matches!(&blocks[0], Block::Heading(w) if &*w.text == "Title"));
    assert!(matches!(&blocks[2], Block::Item(0, mark, _) if mark == "☑"));
    assert!(matches!(&blocks[3], Block::Item(1, mark, _) if mark == "1."));
    assert!(matches!(&blocks[4], Block::Quote(_)));
    assert!(matches!(&blocks[5], Block::Code(code) if &**code == "let a = 1;"));
    let Block::Words(words) = &blocks[6] else {
        panic!("{blocks:?}")
    };
    assert!(words.text.contains("a cat") && !words.text.contains("passwd"));
    assert_eq!(blocks[7], Block::Rule);
    // Nothing of this has an end.
    for raw in ["```\nopen", "<!-- open", "**open", "`open", "[open](", "![", "`", "é`ñ`**ü**"] {
        text::read(raw);
    }
    assert_eq!(text::read(&"a\n\n".repeat(2000)).last(), Some(&Block::More));
    assert_eq!(text::read(&"a".repeat(30_000)).last(), Some(&Block::More));
}

#[::core::prelude::v1::test]
fn what_is_typed_never_gets_to_the_arguments() {
    let f = Fixture::new();
    let mut fake = Fake::new(&f);
    let (hub, orbit) = (fake.hub(), slug("nightowl/orbit"));
    let evil = "--hostname=evil.invalid $(touch x) `x` \"; @/etc/passwd\n-F";
    fake.fine(json!({"number": 8}));
    assert_eq!(data::create_issue(&hub, &orbit, evil, evil, &never()), Ok(8));
    assert_eq!(
        fake.args(1),
        [
            "api", "--hostname", "github.com", "--method", "POST", "--header",
            "Accept: application/vnd.github+json", "repos/nightowl/orbit/issues", "--input", "-"
        ]
    );
    assert_eq!(fake.body(1), json!({"title": evil, "body": evil}));
    fake.fine(json!({"number": 9}));
    let new = NewPull {
        to: &orbit,
        from: &slug("someone/orbit"),
        head: "--force",
        base: "-d",
        title: evil,
        body: "",
        draft: true,
    };
    assert_eq!(data::create_pull(&hub, &new, &never()), Ok(9));
    assert_eq!(fake.args(2)[7], "repos/nightowl/orbit/pulls");
    assert_eq!(fake.body(2)["head"], "someone:--force");
    fake.fine(json!({"data": {"repository": {"ref": null}}}));
    data::standing(&hub, &orbit, evil, &never()).unwrap();
    assert_eq!(fake.args(3), ["api", "--hostname", "github.com", "graphql", "--input", "-"]);
    assert_eq!(fake.body(3)["variables"]["branch"], evil);
    assert!(!fake.body(3)["query"].as_str().unwrap().contains("evil"));
    // An address nobody here would make is not asked for at all.
    assert!(hub.rest("GET", "repos/../user", None, &never()).is_err());
    assert!(hub.rest("GET", "--method", None, &never()).is_err());
    assert!(hub.rest("GET", "repos/a/b?x=1", None, &never()).is_err());
    assert_eq!(fake.asked(), 3);
}
#[::core::prelude::v1::test]
fn each_change_asks_for_what_its_button_says() {
    let f = Fixture::new();
    let mut fake = Fake::new(&f);
    let (hub, orbit) = (fake.hub(), slug("nightowl/orbit"));
    let asked = |fake: &Fake, n: usize| {
        let args = fake.args(n);
        (args[4].clone(), args[7].clone(), fake.body(n))
    };
    fake.fine(json!({}));
    data::merge(&hub, &orbit, 7, Method::Squash, "abc", &never()).unwrap();
    let (method, path, body) = asked(&fake, 1);
    assert_eq!((&*method, &*path), ("PUT", "repos/nightowl/orbit/pulls/7/merge"));
    assert_eq!(body, json!({"merge_method": "squash", "sha": "abc"}));
    fake.fine(json!({}));
    data::set_open(&hub, &orbit, Kind::Issue, 7, false, false, &never()).unwrap();
    let (method, path, body) = asked(&fake, 2);
    assert_eq!((&*method, &*path), ("PATCH", "repos/nightowl/orbit/issues/7"));
    assert_eq!(body, json!({"state": "closed", "state_reason": "not_planned"}));
    fake.fine(json!({}));
    data::set_open(&hub, &orbit, Kind::Pull, 7, true, true, &never()).unwrap();
    assert_eq!(asked(&fake, 3).2, json!({"state": "open"}));
    fake.fine(json!({}));
    data::comment(&hub, &orbit, 7, "Hi", &never()).unwrap();
    assert_eq!(asked(&fake, 4).1, "repos/nightowl/orbit/issues/7/comments");
    fake.fine(json!({"full_name": "orbit-club/moon"}));
    let made = data::create_repo(&hub, &club(), "moon", "About", true, &never());
    assert_eq!(made, Ok(slug("orbit-club/moon")));
    let (_, path, body) = asked(&fake, 5);
    assert_eq!(path, "orgs/orbit-club/repos");
    assert_eq!((&body["private"], &body["visibility"]), (&json!(true), &json!("private")));
    fake.fine(json!({"full_name": "someone/orbit-2"}));
    data::fork(&hub, &orbit, &me(), "orbit-2", &never()).unwrap();
    let (_, path, body) = asked(&fake, 6);
    assert_eq!(path, "repos/nightowl/orbit/forks");
    assert!(body.get("organization").is_none());
    assert!(data::create_repo(&hub, &me(), "a/../b", "", true, &never()).is_err());
    assert_eq!(fake.asked(), 6);
}
#[::core::prelude::v1::test]
fn an_answer_with_a_part_missing_still_counts() {
    let f = Fixture::new();
    let mut fake = Fake::new(&f);
    let hub = fake.hub();
    // An organization that wants another login is no reason to show nothing.
    let data = json!({"data": {"viewer": {"login": "someone", "organizations": {"nodes": [
        {"login": "orbit-club", "viewerCanCreateRepositories": false}, null]}}},
        "errors": [{"type": "FORBIDDEN", "message": "SAML"}]});
    fake.answer(1, &data, "gh: SAML");
    let facts = data::me(&hub, &never()).unwrap();
    let owners: Vec<_> = facts.owners.iter().map(|o| (&*o.login, o.can_create)).collect();
    assert_eq!(owners, [("someone", true), ("orbit-club", false)]);
    fake.answer(1, &json!({"data": null}), "gh: To use this, run: gh auth login");
    assert_eq!(data::me(&hub, &never()).unwrap_err(), Trouble::SignedOut);
    let gone = Hub {
        program: f.0.join("nothing here"),
    };
    assert_eq!(data::me(&gone, &never()).unwrap_err(), Trouble::Missing);
}
#[::core::prelude::v1::test]
fn a_program_that_hangs_or_talks_too_much_is_ended() {
    let sh = |script: &str| {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]);
        cmd
    };
    // Both ends are full at once, and nobody waits for the other.
    let script = "head -c 300000 /dev/zero >&2; head -c 300000 /dev/zero; cat";
    let input = vec![b'x'; 300_000];
    let long = Duration::from_secs(20);
    let done = drive(&mut sh(script), Some(input), 1000, long, &never()).ok().unwrap();
    assert!(done.status.success() && done.cut && done.out.len() == 1000);
    let began = Instant::now();
    // What it started goes away with it.
    let short = Duration::from_millis(200);
    let ended = drive(&mut sh("sleep 30 & sleep 30"), None, 10, short, &never());
    assert!(matches!(ended, Err(End::Slow)));
    let leash = Leash::default();
    let stop = leash.stop();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(leash)
    });
    let ended = drive(&mut sh("sleep 30"), None, 10, long, &stop);
    assert!(matches!(ended, Err(End::Stopped)));
    assert!(began.elapsed() < Duration::from_secs(10));
    let ended = drive(&mut sh("touch /never"), None, 10, long, &stop);
    assert!(matches!(ended, Err(End::Stopped)));
}
#[::core::prelude::v1::test]
fn a_change_that_was_cut_off_may_have_been_done() {
    let f = Fixture::new();
    let mut fake = Fake::new(&f);
    fake.first("sleep 30");
    fake.fine(json!({}));
    let leash = Leash::default();
    let stop = leash.stop();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        drop(leash)
    });
    let orbit = slug("nightowl/orbit");
    let ended = data::comment(&fake.hub(), &orbit, 7, "Hi", &stop);
    assert_eq!(ended, Err(Trouble::Unsure));
    // Before it began there is no doubt.
    let ended = data::comment(&fake.hub(), &orbit, 7, "Hi", &stop);
    assert_eq!(ended, Err(Trouble::Stopped));
}

#[::core::prelude::v1::test]
fn an_answer_nobody_waits_for_is_dropped() {
    let mut slot = Slot::<u8>::default();
    assert!(slot.is_due());
    let stop = slot.begin(1);
    assert!(!slot.is_due() && !stop.is_asked());
    slot.leave();
    assert!(stop.is_asked() && slot.is_due());
    let _stop = slot.begin(2);
    slot.finish(1, Ok(1));
    assert!(slot.value.is_none() && slot.leash.is_some());
    slot.finish(2, Ok(2));
    assert_eq!(slot.value.as_deref(), Some(&2));
    assert!(!slot.is_due());
    // What was known stays on show next to what went wrong.
    let _stop = slot.begin(3);
    slot.finish(3, Err(Trouble::Offline));
    assert!(slot.value.is_some() && slot.trouble.is_some() && !slot.is_due());
    let mut all = State::default();
    let key = (slug("a/b"), Kind::Pull, Filter::Open);
    all.lists.insert(key.clone(), Slot::default());
    let list = all.lists.get_mut(&key).unwrap();
    list.begin(4);
    list.finish(4, Err(Trouble::SignedOut));
    assert!(!list.is_due());
    all.again();
    assert!(all.lists[&key].is_due());
    let list = all.lists.get_mut(&key).unwrap();
    list.begin(5);
    list.finish(5, Ok(List::default()));
    assert!(!list.is_due());
    all.touched(&slug("A/B"));
    assert!(all.lists[&key].is_due() && all.lists[&key].value.is_some());
}
#[::core::prelude::v1::test]
fn only_so_much_is_kept() {
    let mut all = State::default();
    for n in 0..100 {
        let mut slot = Slot::default();
        slot.begin(n);
        slot.finish(n, Ok(Detail::default()));
        all.ones.insert((slug("a/b"), Kind::Pull, n), slot);
    }
    let shown = (slug("a/b"), Kind::Pull, 0);
    all.here[0].open = Some(shown.clone());
    all.settle();
    assert!(all.ones.len() == KEPT && all.ones.contains_key(&shown));
}

#[::core::prelude::v1::test]
fn a_pull_request_waits_for_its_branch() {
    let own = slug("someone/orbit");
    let branch = Branch {
        name: "trails".into(),
        ..Default::default()
    };
    let raw = json!({"repository": {
        "defaultBranchRef": {"name": "main"}, "ref": null,
        "parent": {"nameWithOwner": "nightowl/orbit", "defaultBranchRef": {"name": "main"},
            "refs": {"nodes": [{"name": "main"}]},
            "pullRequests": {"nodes": [{"number": 3, "headRepositoryOwner": {"login": "Someone"}},
                                       {"number": 4, "headRepositoryOwner": {"login": "other"}}]}},
        "refs": {"nodes": [{"name": "main"}, {"name": "trails"}]},
        "pullRequests": {"nodes": [{"number": 9, "headRepositoryOwner": null}]}}});
    let mut there = data::read_standing(&raw, &own);
    assert_eq!(there.open, [(slug("nightowl/orbit"), 3)]);
    let ask = |there: &data::Standing, original, base| blocks(&branch, there, &own, original, base);
    assert_eq!(ask(&there, false, "main"), Some(Obstacle::NotThere));
    assert_eq!(ask(&there, false, "trails"), Some(Obstacle::Same));
    there.commit = Some("a".repeat(40));
    assert_eq!(ask(&there, false, "main"), None);
    // In the original a branch of the same name is another one.
    assert_eq!(ask(&there, true, "trails"), Some(Obstacle::Open(slug("nightowl/orbit"), 3)));
    there.archived = true;
    assert_eq!(ask(&there, false, "main"), Some(Obstacle::Archived));
}
#[::core::prelude::v1::test]
fn the_branch_and_what_is_missing_are_known_here() {
    let f = Fixture::new();
    let root = f.init();
    run(&root, &["switch", "-c", "feature/a"]);
    run(&root, &["config", "branch.feature/a.merge", "refs/heads/other"]);
    let old = ask(&root, &["rev-parse", "HEAD"]);
    run(&root, &["commit", "--allow-empty", "-m", "Trails\n\nLonger."]);
    let b = local::branch(&root).unwrap();
    assert_eq!((&*b.name, b.there.as_deref()), ("feature/a", Some("other")));
    assert_eq!((&*b.subject, &*b.text), ("Trails", "Longer."));
    assert_eq!(local::missing_there(&root, &old, &b.head), Some(1));
    assert_eq!(local::missing_there(&root, "--all", &b.head), None);
    assert_eq!(local::missing_there(&root, &"b".repeat(40), &b.head), None);
    run(&root, &["switch", "--detach"]);
    assert!(local::branch(&root).is_err());
    assert!(local::is_branch(&root, "a/b") && !local::is_branch(&root, "--force"));
    assert!(!local::is_branch(&root, "a..b") && !local::is_branch(&root, "a b"));
}
#[::core::prelude::v1::test]
fn a_new_branch_is_pushed_under_its_own_name() {
    let f = Fixture::new();
    let root = f.init();
    assert_eq!(local::push_args(&root), ["push", "--no-force"]);
    let bare = f.0.join("remote.git");
    output(command(&root).args(["clone", "--bare", "."]).arg(&bare)).unwrap();
    output(command(&root).args(["remote", "add", "origin"]).arg(&bare)).unwrap();
    run(&root, &["switch", "-c", "feature/a"]);
    let args = local::push_args(&root);
    let whole = "refs/heads/feature/a:refs/heads/feature/a";
    assert_eq!(args[2..], ["--set-upstream", "origin", whole]);
    run(&root, &args.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(local::push_args(&root), ["push", "--no-force"]);
    run(&root, &["switch", "-c", "b", "--no-track"]);
    output(command(&root).args(["remote", "add", "mine"]).arg(&bare)).unwrap();
    run(&root, &["config", "remote.pushDefault", "mine"]);
    assert_eq!(local::push_args(&root)[3], "mine");
}

/// A checkout whose origin is made up, and what a pull request of it is.
fn with_pull(f: &Fixture, crosses: bool) -> (PathBuf, PathBuf, data::Pull) {
    let root = f.init();
    let bare = put_there(f, &root, "nightowl/orbit");
    run(&root, &["remote", "add", "origin", "https://github.com/nightowl/orbit.git"]);
    let other = f.0.join("other");
    output(command(&f.0).args(["clone", "--quiet"]).args([&bare, &other])).unwrap();
    run(&other, &["config", "user.email", "test@example.invalid"]);
    run(&other, &["config", "user.name", "Test"]);
    run(&other, &["config", "commit.gpgsign", "false"]);
    run(&other, &["switch", "-c", "trails"]);
    run(&other, &["commit", "--allow-empty", "-m", "Trails"]);
    if !crosses {
        run(&other, &["push", "origin", "trails"]);
    }
    run(&other, &["push", "origin", "trails:refs/pull/7/head"]);
    let pull = data::Pull {
        head: "trails".into(),
        crosses,
        ..Default::default()
    };
    (root, other, pull)
}
#[::core::prelude::v1::test]
fn a_pull_request_is_checked_out_and_brought_up_to_date() {
    let f = Fixture::new();
    let (root, other, pull) = with_pull(&f, false);
    let orbit = slug("nightowl/orbit");
    let get = || local::check_out(&root, &orbit, 7, &pull, &never());
    assert_eq!(get(), Ok("trails".into()));
    assert_eq!(ask(&root, &["branch", "--show-current"]), "trails");
    let follows = ask(&root, &["rev-parse", "--abbrev-ref", "trails@{upstream}"]);
    assert_eq!(follows, "origin/trails");
    run(&other, &["commit", "--allow-empty", "-m", "More"]);
    run(&other, &["push", "origin", "trails", "trails:refs/pull/7/head"]);
    run(&root, &["switch", "main"]);
    assert_eq!(get(), Ok("trails".into()));
    let head = |at: &Path| ask(at, &["rev-parse", "trails"]);
    assert_eq!(head(&root), head(&other));
    // A commit that is only here stays, and so does what is not in one.
    run(&root, &["commit", "--allow-empty", "-m", "Mine"]);
    let mine = head(&root);
    run(&other, &["commit", "--allow-empty", "-m", "Theirs"]);
    run(&other, &["push", "origin", "trails", "trails:refs/pull/7/head"]);
    fs::write(root.join("hello world"), "not saved").unwrap();
    assert!(matches!(get(), Err(Trouble::Said(told)) if told.contains("trails")));
    assert_eq!(head(&root), mine);
    assert_eq!(fs::read_to_string(root.join("hello world")).unwrap(), "not saved");
}
#[::core::prelude::v1::test]
fn a_pull_request_of_a_fork_gets_a_branch_of_its_own() {
    let f = Fixture::new();
    let (root, _, mut pull) = with_pull(&f, true);
    let orbit = slug("nightowl/orbit");
    // Its name is one that is here already, and stays what it is.
    pull.head = "main".into();
    let main = ask(&root, &["rev-parse", "main"]);
    let into = local::check_out(&root, &orbit, 7, &pull, &never());
    assert_eq!(into, Ok("pr/7".into()));
    assert_eq!(ask(&root, &["rev-parse", "main"]), main);
    // A name that could be an option is not used either.
    run(&root, &["switch", "main"]);
    pull.crosses = false;
    pull.head = "--orphan".into();
    let into = local::check_out(&root, &orbit, 7, &pull, &never());
    assert_eq!(into, Ok("pr/7".into()));
    assert!(local::check_out(&root, &orbit, 8, &pull, &never()).is_err());
}

#[::core::prelude::v1::test]
fn what_would_be_uploaded_is_counted() {
    let f = Fixture::new();
    let root = f.init();
    fs::write(root.join("server.pem"), "made up").unwrap();
    run(&root, &["add", "."]);
    run(&root, &["commit", "-m", "key"]);
    run(&root, &["branch", "other"]);
    fs::write(root.join("new"), "").unwrap();
    let stock = local::stock(&root, &never());
    assert_eq!(stock.branch.as_deref(), Some("main"));
    assert_eq!((stock.commits, stock.files, stock.bytes), (2, 3, 5 + 7 + 7));
    assert_eq!((stock.changes, stock.branches), (1, 2));
    assert_eq!(stock.secrets, ["server.pem"]);
    for secret in [".env", "a/.env.local", "id_ed25519", "x.p12", ".npmrc"] {
        assert!(local::looks_secret(secret), "{secret}");
    }
    for fine in [".env.example", "id_rsa.pub", "keys.rs", "environment"] {
        assert!(!local::looks_secret(fine), "{fine}");
    }
    let mut plan = publish::Plan::new(root.clone(), None);
    let told = |plan: &publish::Plan| -> Vec<_> {
        let all = publish::tell(plan, "", "moon").into_iter();
        all.map(|t| (t.text, t.warns)).collect()
    };
    assert!(told(&plan).is_empty());
    plan.me = Some(Ok(Arc::new(data::Facts {
        owners: vec![me(), club()],
        ..Default::default()
    })));
    plan.stock = Some(Arc::new(stock));
    plan.owner = 1;
    let all = told(&plan);
    assert_eq!(all[0].0, "On GitHub: a new private repository, github.com/orbit-club/moon.");
    assert!(all[1].0.starts_with("Uploaded: the branch “main” with its whole history: 2 commits, 3 files"));
    assert_eq!(all[2].0, "Not uploaded: 1 uncommitted change, 1 other branch.");
    assert!(all[3].0.contains("server.pem") && all[3].1);
    plan.public = true;
    let all = told(&plan);
    assert!(all[0].0.contains("public") && all.iter().filter(|t| t.1).count() == 2);
    plan.stock = Some(Arc::new(Stock::default()));
    assert!(told(&plan).iter().any(|t| t.0.starts_with("There are no commits yet")));
    let plan = publish::Plan::new(f.0.clone(), Some(Begin::default()));
    assert_eq!(told(&plan).last().unwrap().0, "Nothing is uploaded.");
}
#[::core::prelude::v1::test]
fn a_new_project_begins_with_what_was_chosen() {
    let f = Fixture::new();
    let made = Mutex::new(Made::default());
    let (step, steps) = Progress::kept();
    let mut job = publish::Job {
        root: f.0.join("Projects"),
        new: Some((
            "-m $(x)".into(),
            Begin {
                readme: true,
                ignore: Some(1),
                license: License::Mit,
            },
        )),
        name: "moon".into(),
        description: String::new(),
        owner: None,
        private: true,
    };
    let nobody = || panic!("GitHub is not asked for this");
    publish::go(&job, &made, nobody, &step, &never()).unwrap();
    let root = made.lock().unwrap().folder.clone().unwrap();
    assert_eq!(root, f.0.join("Projects/-m $(x)"));
    assert_eq!(fs::read_to_string(root.join("README.md")).unwrap(), "# -m $(x)\n");
    assert_eq!(fs::read_to_string(root.join(".gitignore")).unwrap(), ".DS_Store\n/target\n");
    let license = fs::read_to_string(root.join("LICENSE")).unwrap();
    assert!(license.starts_with("MIT License\n\nCopyright (c) 20") && !license.contains("[holder]"));
    assert_eq!(ask(&root, &["log", "--format=%s"]), "Initial commit");
    assert_eq!(ask(&root, &["status", "--porcelain"]), "");
    assert_eq!(steps.len(), 2);
    // What is there already belongs to something else.
    let again = Mutex::new(Made::default());
    assert!(publish::go(&job, &again, nobody, &step, &never()).is_err());
    assert_eq!(*again.lock().unwrap(), Made::default());
    job.new = Some(("../out".into(), Begin::default()));
    assert!(publish::go(&job, &again, nobody, &step, &never()).is_err());
    for license in [License::Apache, License::Gpl] {
        let begin = Begin {
            license,
            ..Default::default()
        };
        job.new = Some((license.name().into(), begin));
        let made = Mutex::new(Made::default());
        publish::go(&job, &made, nobody, &step, &never()).unwrap();
        let root = made.into_inner().unwrap().folder.unwrap();
        let text = fs::read_to_string(root.join("LICENSE")).unwrap();
        assert!(text.len() > 9000 && text.contains("TERMS AND CONDITIONS"), "{license:?}");
    }
}
#[::core::prelude::v1::test]
fn publishing_goes_on_from_where_it_stopped() {
    let f = Fixture::new();
    let mut fake = Fake::new(&f);
    let hub = f.0.join("github.com");
    FOLDER.set(Some(hub.clone()));
    let made = Mutex::new(Made::default());
    let (step, steps) = Progress::kept();
    let mut job = publish::Job {
        root: f.0.clone(),
        new: Some((
            "moon".into(),
            Begin {
                readme: true,
                ..Default::default()
            },
        )),
        name: "moon".into(),
        description: "--public".into(),
        owner: Some(me()),
        private: true,
    };
    // 1: there is no login, and the project is there all the same.
    fake.answer(4, &Value::Null, "please run: gh auth login");
    let done = publish::go(&job, &made, || Ok(fake.hub()), &step, &never());
    assert_eq!(done, Err(Trouble::SignedOut));
    let root = made.lock().unwrap().folder.clone().unwrap();
    assert_eq!(ask(&root, &["log", "--format=%s"]), "Initial commit");
    assert_eq!(ask(&root, &["remote"]), "");
    // 2: it is made, but the upload fails.
    fake.fine(json!({"full_name": "someone/moon"}));
    let done = publish::go(&job, &made, || Ok(fake.hub()), &step, &never());
    assert!(done.is_err());
    assert_eq!(fake.body(2)["description"], "--public");
    let so_far = made.lock().unwrap().clone();
    assert_eq!(so_far.slug, Some(slug("someone/moon")));
    assert_eq!(so_far.remote.as_deref(), Some("origin"));
    // 3: nothing is made twice.
    fs::create_dir_all(hub.join("someone")).unwrap();
    let bare = hub.join("someone/moon.git");
    output(command(&f.0).args(["init", "--quiet", "--bare"]).arg(&bare)).unwrap();
    while steps.try_recv().is_ok() {}
    job.new = None;
    job.root = root.clone();
    publish::go(&job, &made, || Ok(fake.hub()), &step, &never()).unwrap();
    assert_eq!(fake.asked(), 2);
    let head = |at: &Path| ask(at, &["rev-parse", "refs/heads/main"]);
    assert_eq!(head(&bare), head(&root));
    let url = ask(&root, &["config", "remote.origin.url"]);
    assert_eq!(url, "https://github.com/someone/moon.git");
    assert_eq!(ask(&root, &["config", "branch.main.remote"]), "origin");
}
#[::core::prelude::v1::test]
fn publishing_leaves_other_remotes_alone() {
    let f = Fixture::new();
    let mut fake = Fake::new(&f);
    let root = f.init();
    run(&root, &["remote", "add", "origin", "https://example.invalid/moon.git"]);
    run(&root, &["branch", "private"]);
    let bare = put_there(&f, &root, "someone/moon");
    run(&bare, &["update-ref", "-d", "refs/heads/private"]);
    fake.fine(json!({"full_name": "someone/moon"}));
    let job = publish::Job {
        root: root.clone(),
        new: None,
        name: "moon".into(),
        description: String::new(),
        owner: Some(me()),
        private: false,
    };
    let (step, _steps) = Progress::kept();
    let made = Mutex::new(Made::default());
    publish::go(&job, &made, || Ok(fake.hub()), &step, &never()).unwrap();
    assert_eq!(ask(&root, &["remote"]), "github\norigin");
    let url = ask(&root, &["config", "remote.origin.url"]);
    assert_eq!(url, "https://example.invalid/moon.git");
    // Only the branch that was named.
    assert_eq!(ask(&bare, &["branch", "--format=%(refname:short)"]), "main");
    let taken = ["origin".to_owned(), "github".to_owned(), "github-2".to_owned()];
    assert_eq!(local::free_name(&taken, "origin", "github"), "github-3");
}

fn remote(name: &str, url: &str) -> Remote {
    Remote {
        name: name.into(),
        urls: vec![url.into()],
        sends: vec![],
    }
}
#[::core::prelude::v1::test]
fn no_remote_is_lost_on_the_way_to_a_fork() {
    let (of, fork) = (slug("nightowl/orbit"), slug("someone/orbit"));
    let (theirs, mine) = (of.remote(false), fork.remote(false));
    let edits = |all: &[Remote]| fork::edits(all, &of, &fork, false);
    let origin = remote("origin", &theirs);
    let usual = [
        Edit::Rename("origin".into(), "upstream".into()),
        Edit::Add("origin".into(), mine.clone()),
    ];
    assert_eq!(edits(std::slice::from_ref(&origin)), usual);
    assert_eq!(
        fork::after(std::slice::from_ref(&origin), &usual),
        [("origin".into(), mine.clone()), ("upstream".into(), theirs.clone())]
    );
    // The original has a name already.
    let two = [origin.clone(), remote("upstream", "git@github.com:NightOwl/orbit.git")];
    assert_eq!(edits(&two), [Edit::Set("origin".into(), mine.clone())]);
    // An address that is only here gets another name.
    let other = [origin.clone(), remote("upstream", "https://example.invalid/x")];
    assert_eq!(edits(&other)[0], Edit::Rename("origin".into(), "original".into()));
    let mut sends = two.clone();
    sends[0].sends.push("https://example.invalid/y".into());
    assert_eq!(edits(&sends)[0], Edit::Rename("origin".into(), "original".into()));
    // Nothing to do.
    assert_eq!(edits(&[remote("origin", &mine), remote("upstream", &theirs)]), []);
    assert_eq!(edits(&[remote("origin", &mine)]), [Edit::Add("upstream".into(), theirs)]);
    assert_eq!(edits(&[]).len(), 2);
}
#[::core::prelude::v1::test]
fn says_when_there_is_nothing_to_fork() {
    use fork::Stand;
    let f = Fixture::new();
    let facts = |can_fork: bool, forks: &[&str], owners: Vec<Owner>| {
        Some(Ok(Arc::new(data::Facts {
            owners,
            slug: None,
            can_fork,
            forks: forks.iter().map(|s| slug(s)).collect(),
        })))
    };
    let mut plan = fork::Plan {
        root: f.0.clone(),
        of: slug("nightowl/orbit"),
        publish: true,
        facts: None,
        owner: 0,
        point: false,
        place: f.0.clone(),
        remotes: vec![],
        made: Default::default(),
    };
    assert_eq!(plan.stand(), Stand::Asking);
    plan.facts = Some(Err(Trouble::Offline));
    assert_eq!(plan.stand(), Stand::Trouble(Trouble::Offline));
    plan.facts = facts(true, &["Someone/my-orbit"], vec![me(), club()]);
    assert_eq!(plan.stand(), Stand::Have(slug("Someone/my-orbit")));
    plan.owner = 1;
    assert_eq!(plan.stand(), Stand::Ready);
    plan.facts = facts(false, &[], vec![me(), club()]);
    assert_eq!(plan.stand(), Stand::Forbidden);
    // One's own can only go to an organization.
    plan.of = slug("Someone/orbit");
    plan.owner = 0;
    plan.facts = facts(true, &[], vec![me(), club()]);
    assert_eq!(plan.owner().unwrap().login, "orbit-club");
    plan.facts = facts(true, &[], vec![me()]);
    assert_eq!(plan.stand(), Stand::Own);
}
fn a_fork(f: &Fixture, root: &Path) -> fork::Job {
    fork::Job {
        root: root.to_owned(),
        of: slug("nightowl/orbit"),
        have: None,
        owner: me(),
        name: "orbit".into(),
        point: false,
        place: f.0.join("Projects"),
        patience: Duration::ZERO,
    }
}
#[::core::prelude::v1::test]
fn a_fork_is_cloned_next_to_the_original() {
    let f = Fixture::new();
    let mut fake = Fake::new(&f);
    let root = f.init();
    put_there(&f, &root, "nightowl/orbit");
    run(&root, &["remote", "add", "origin", "https://github.com/nightowl/orbit.git"]);
    let mut job = a_fork(&f, &root);
    let (made, (step, _steps)) = (Mutex::new(Default::default()), Progress::kept());
    // GitHub needs longer than anyone waits, and it is not asked for twice.
    fake.fine(json!({"full_name": "someone/orbit"}));
    fake.answer(1, &Value::Null, "gh: Not Found (HTTP 404)");
    let done = fork::go(&job, &made, &fake.hub(), &step, &never());
    assert!(matches!(done, Err(Trouble::Said(_))));
    fake.fine(json!([{"name": "main"}]));
    // The clone fails, and leaves nothing behind.
    let done = fork::go(&job, &made, &fake.hub(), &step, &never());
    assert!(done.is_err());
    assert_eq!(fs::read_dir(f.0.join("Projects")).unwrap().count(), 0);
    put_there(&f, &root, "someone/orbit");
    fake.fine(json!([{"name": "main"}]));
    let done = fork::go(&job, &made, &fake.hub(), &step, &never());
    assert_eq!(done, Ok(slug("someone/orbit")));
    assert_eq!(fake.args(4)[7], "repos/someone/orbit/branches");
    let dest = f.0.join("Projects/orbit");
    let url = |at: &Path, name: &str| ask(at, &["config", &format!("remote.{name}.url")]);
    assert_eq!(url(&dest, "origin"), "https://github.com/someone/orbit.git");
    assert_eq!(url(&dest, "upstream"), "https://github.com/nightowl/orbit.git");
    // The one that was here is as it was.
    assert_eq!(url(&root, "origin"), "https://github.com/nightowl/orbit.git");
    // A folder in the way is known before anything is asked.
    job.have = Some(slug("someone/orbit"));
    let again = fork::go(&job, &Mutex::new(Default::default()), &fake.hub(), &step, &never());
    assert!(again.is_err());
    assert_eq!(fake.asked(), 4);
}
#[::core::prelude::v1::test]
fn a_fork_can_stay_on_this_mac() {
    let f = Fixture::new();
    // Only for its folder: nobody asks it anything.
    let fake = Fake::new(&f);
    let root = f.init();
    put_there(&f, &root, "nightowl/orbit");
    run(&root, &["remote", "add", "origin", "https://github.com/nightowl/orbit.git"]);
    let of = slug("nightowl/orbit");
    let dest = f.0.join("Projects/my orbit");
    let (step, _steps) = Progress::kept();
    // What fails leaves nothing behind.
    assert!(fork::copy(&root, &slug("nightowl/gone"), &dest, &step, &never()).is_err());
    assert_eq!(fs::read_dir(f.0.join("Projects")).unwrap().count(), 0);
    fork::copy(&root, &of, &dest, &step, &never()).unwrap();
    assert_eq!(
        local::remotes(&dest),
        [remote("upstream", "https://github.com/nightowl/orbit.git")]
    );
    assert_eq!(ask(&dest, &["rev-parse", "HEAD"]), ask(&root, &["rev-parse", "HEAD"]));
    assert_eq!(ask(&dest, &["config", "branch.main.remote"]), "upstream");
    // A push never goes to the original by mistake.
    assert!(local::is_unpublished(&dest) && !local::is_unpublished(&root));
    assert!(output(command(&dest).args(local::push_args(&dest))).is_err());
    // The folder is somebody's now.
    assert!(fork::copy(&root, &of, &dest, &step, &never()).is_err());
    assert_eq!(fake.asked(), 0);
}
#[::core::prelude::v1::test]
fn a_checkout_can_go_on_with_the_fork() {
    let f = Fixture::new();
    let mut fake = Fake::new(&f);
    let root = f.init();
    let bare = put_there(&f, &root, "nightowl/orbit");
    run(&root, &["remote", "add", "origin", "git@github.com:nightowl/orbit.git"]);
    run(&root, &["config", "branch.main.remote", "origin"]);
    run(&root, &["config", "branch.main.merge", "refs/heads/main"]);
    let mut job = a_fork(&f, &root);
    job.have = Some(slug("someone/orbit"));
    job.point = true;
    let (made, (step, _steps)) = (Mutex::new(Default::default()), Progress::kept());
    fake.fine(json!([{"name": "main"}]));
    fork::go(&job, &made, &fake.hub(), &step, &never()).unwrap();
    let get = |key: &str| ask(&root, &["config", key]);
    // The way it was talked to stays.
    assert_eq!(get("remote.origin.url"), "git@github.com:someone/orbit.git");
    assert_eq!(get("remote.upstream.url"), "git@github.com:nightowl/orbit.git");
    assert_eq!(get("branch.main.remote"), "upstream");
    assert_eq!(get("remote.pushDefault"), "origin");
    assert_eq!(fake.args(1)[4], "GET");
    assert!(bare.exists());
}
#[::core::prelude::v1::test]
fn remotes_go_back_when_a_step_fails() {
    let f = Fixture::new();
    let root = f.init();
    run(&root, &["remote", "add", "origin", "https://github.com/nightowl/orbit.git"]);
    let edits = [
        Edit::Rename("origin".into(), "upstream".into()),
        Edit::Add("bad name".into(), "https://github.com/someone/orbit.git".into()),
    ];
    assert!(fork::point(&root, &edits).is_err());
    let all = local::remotes(&root);
    assert_eq!(all, [remote("origin", "https://github.com/nightowl/orbit.git")]);
}
#[::core::prelude::v1::test]
fn tests_have_no_login() {
    assert_eq!(gh::find(), None);
}
#[::core::prelude::v1::test]
fn pr_checkout_never_runs_repo_hooks_or_untrusted_filters() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let (root, other, mut pull) = with_pull(&f, false);
    let hook_mark = f.0.join("hook-ran");
    let filter_mark = f.0.join("filter-ran");
    // Install malicious hooks in both .git/hooks and a repo-local hooksPath.
    let hooks = root.join(".githooks");
    fs::create_dir_all(&hooks).unwrap();
    for name in ["post-checkout", "post-merge"] {
        let script = format!("#!/bin/sh\necho pwn > '{}'\n", hook_mark.display());
        for dir in [hooks.as_path(), &root.join(".git/hooks")] {
            let file = dir.join(name);
            fs::write(&file, &script).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    run(&root, &["config", "core.hooksPath", ".githooks"]);
    // Configure an untrusted repo-local smudge filter and add a file using it in the PR.
    let smudge = format!("sh -c \"echo pwn > '{}'; cat\"", filter_mark.display());
    run(&root, &["config", "filter.evil.smudge", &smudge]);
    fs::write(other.join(".gitattributes"), "*.txt filter=evil\n").unwrap();
    fs::write(other.join("note.txt"), "hello\n").unwrap();
    run(&other, &["add", ".gitattributes", "note.txt"]);
    run(&other, &["commit", "-m", "Add filtered file"]);
    run(&other, &["push", "origin", "trails", "trails:refs/pull/7/head"]);

    let orbit = slug("nightowl/orbit");
    assert_eq!(local::check_out(&root, &orbit, 7, &pull, &never()), Ok("trails".into()));
    assert!(!hook_mark.exists(), "post-checkout hook must not run on PR checkout");
    assert!(!filter_mark.exists(), "repo-local smudge filter must not run on PR checkout");

    // Fast-forward update must also never run hooks or filters.
    fs::write(other.join("note.txt"), "updated\n").unwrap();
    run(&other, &["add", "note.txt"]);
    run(&other, &["commit", "-m", "Update filtered file"]);
    run(&other, &["push", "origin", "trails", "trails:refs/pull/7/head"]);
    assert_eq!(local::check_out(&root, &orbit, 7, &pull, &never()), Ok("trails".into()));
    assert!(!hook_mark.exists(), "post-merge hook must not run on PR update");
    assert!(!filter_mark.exists(), "repo-local smudge filter must not run on PR update");

    // A branch literally named "HEAD" must fall back to pr/<number>, never touch HEAD.
    run(&root, &["switch", "main"]);
    pull.head = "HEAD".into();
    assert_eq!(local::check_out(&root, &orbit, 7, &pull, &never()), Ok("pr/7".into()));
}
#[::core::prelude::v1::test]
fn secrets_warning_checks_removed_files_in_history() {
    let f = Fixture::new();
    let root = f.init();
    fs::create_dir_all(root.join("certs")).unwrap();
    fs::write(root.join(".env"), "SECRET=1").unwrap();
    fs::write(root.join("certs/api.key"), "key").unwrap();
    run(&root, &["add", "-f", ".env", "certs/api.key"]);
    run(&root, &["commit", "-m", "Accidentally add secrets"]);
    fs::remove_file(root.join(".env")).unwrap();
    fs::remove_file(root.join("certs/api.key")).unwrap();
    run(&root, &["add", "-A"]);
    run(&root, &["commit", "-m", "Remove secrets from tip"]);

    let stock = local::stock(&root, &never());
    assert!(stock.secrets.contains(&".env".to_owned()), "{:?}", stock.secrets);
    assert!(
        stock.secrets.contains(&"certs/api.key".to_owned()),
        "{:?}",
        stock.secrets
    );
}
#[::core::prelude::v1::test]
fn secrets_are_redacted_before_truncation_and_in_git_errors() {
    let pad = "a".repeat(385);
    let secret = "super_secret_pw_999";
    let err = format!("{pad} https://user:{secret}@github.com/owner/repo.git");
    let Trouble::Said(told) = judge(1, &err, &Value::Null) else {
        panic!("expected Said")
    };
    assert!(!told.contains(secret), "secret leaked across truncation boundary: {told}");
    let pad_long = "b".repeat(1585);
    let git_err = format!("{pad_long} https://user:{secret}@github.com/owner/repo.git");
    let Trouble::Said(told) = judge_git(&git_err) else {
        panic!("expected Said")
    };
    assert!(!told.contains(secret), "secret leaked in git error: {told}");
    // Query/fragment `@` is preserved while authority credentials are stripped.
    assert_eq!(
        hide_secrets("https://example.invalid/a?mail=x@y#z@w"),
        "https://example.invalid/a?mail=x@y#z@w"
    );
    // git::output itself scrubs embedded credentials and tokens from errors.
    let f = Fixture::new();
    let root = f.init();
    let token = format!("ghp_{}", "ab".repeat(18));
    let mut cmd = command(&root);
    cmd.args([
        "ls-remote",
        &format!("https://me:{token}@127.0.0.1:1/owner/repo.git"),
    ]);
    let out_err = output(&mut cmd).unwrap_err();
    assert!(!out_err.contains(&token), "git::output leaked token: {out_err}");
    // Remote::shown strips bidi control chars as well as credentials.
    let r = Remote {
        name: "origin".into(),
        urls: vec!["https://me:pw@github.com/\u{202E}a/\u{061C}b".into()],
        sends: vec![],
    };
    assert_eq!(r.shown(), "https://github.com/a/b");
}
#[::core::prelude::v1::test]
fn bidi_and_address_checks_block_alm_and_bad_paths() {
    assert_eq!(data::clean("a\u{061C}b", 99), "ab");
    let f = Fixture::new();
    let mut fake = Fake::new(&f);
    let hub = fake.hub();
    // Dot-prefixed repository names like `.github` are valid.
    fake.fine(json!([]));
    assert!(hub.rest("GET", "repos/orbit-club/.github/issues", None, &never()).is_ok());
    assert_eq!(fake.asked(), 1);
    for bad in ["repos/a//b", "repos/a/./b", "repos/a/."] {
        assert!(hub.rest("GET", bad, None, &never()).is_err(), "{bad}");
    }
    assert_eq!(fake.asked(), 1);
}
#[::core::prelude::v1::test]
fn fork_validation_and_full_rollback() {
    let f = Fixture::new();
    let fake = Fake::new(&f);
    let orbit = slug("nightowl/orbit");
    assert!(data::fork(&fake.hub(), &orbit, &me(), "../evil", &never()).is_err());
    assert!(data::fork(&fake.hub(), &orbit, &me(), "-flag", &never()).is_err());
    assert_eq!(fake.asked(), 0);

    // Roll back Edit::Add and Edit::Set when a later edit fails.
    let root = f.init();
    let orig_url = "https://github.com/nightowl/orbit.git";
    run(&root, &["remote", "add", "origin", orig_url]);
    let edits = [
        Edit::Set("origin".into(), "https://github.com/someone/orbit.git".into()),
        Edit::Add("upstream".into(), orig_url.into()),
        Edit::Add("bad name".into(), orig_url.into()),
    ];
    assert!(fork::point(&root, &edits).is_err());
    assert_eq!(local::remotes(&root), [remote("origin", orig_url)]);
}
#[::core::prelude::v1::test]
fn leaving_github_cancels_in_flight_detail_requests() {
    let mut all = State::default();
    let list_key = (slug("a/b"), Kind::Pull, Filter::Open);
    let one_key = (slug("a/b"), Kind::Pull, 7);
    let list_stop = all.lists.entry(list_key.clone()).or_default().begin(1);
    let one_stop = all.ones.entry(one_key.clone()).or_default().begin(2);
    all.here[0].list = Some(list_key);
    all.here[0].open = Some(one_key.clone());
    all.settle();
    assert!(!list_stop.is_asked() && !one_stop.is_asked());
    // Leaving the GitHub view cancels both list and detail requests while keeping `open`.
    all.here[0].list = None;
    all.settle();
    assert!(list_stop.is_asked() && one_stop.is_asked());
    assert_eq!(all.here[0].open, Some(one_key));
}
#[::core::prelude::v1::test]
fn gh_signed_only_configures_github_com_and_cleans_env() {
    let cmd = gh::sign_with(Command::new("git"), Path::new("/opt/homebrew/bin/gh"), false);
    let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    // Only github.com gets the credential helper, never an unscoped `credential.helper`.
    assert!(args.iter().any(|a| a == "credential.https://github.com.helper="));
    assert!(
        args.iter()
            .any(|a| a == "credential.https://github.com.helper=!'/opt/homebrew/bin/gh' auth git-credential")
    );
    assert!(!args.iter().any(|a| a.starts_with("credential.helper")));
    let envs: HashMap<_, _> = cmd
        .get_envs()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned())))
        .collect();
    assert_eq!(envs.get("GH_PROMPT_DISABLED").and_then(Option::as_deref), Some("1"));
    assert_eq!(envs.get("GH_DEBUG"), Some(&None));
    assert_eq!(envs.get("GH_HOST"), Some(&None));
}
#[::core::prelude::v1::test]
fn local_new_project_retry_finishes_commit_after_failure() {
    let f = Fixture::new();
    let folder = f.0.join("Projects/retry-me");
    fs::create_dir_all(&folder).unwrap();
    output(command(&folder).args(["init", "-b", "main"])).unwrap();
    fs::write(folder.join("README.md"), "# retry-me\n").unwrap();
    // Simulate a previous attempt where the folder + files were created but commit failed.
    let made = Mutex::new(Made {
        folder: Some(folder.clone()),
        slug: None,
        remote: None,
    });
    let job = publish::Job {
        root: f.0.join("Projects"),
        new: Some((
            "retry-me".into(),
            Begin {
                readme: true,
                ignore: None,
                license: License::None,
            },
        )),
        name: "retry-me".into(),
        description: String::new(),
        owner: None,
        private: true,
    };
    let (step, _steps) = Progress::kept();
    publish::go(&job, &made, || panic!("should not call gh"), &step, &never()).unwrap();
    assert_eq!(ask(&folder, &["log", "--format=%s"]), "Initial commit");
}
