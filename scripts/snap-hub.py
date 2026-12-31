#!/usr/bin/python3
"""Stands in for `gh` in the made-up home, with made-up people and nothing of
anyone's account. It keeps what it is told in a file, so that what is created,
closed or merged is that way afterwards. scripts/snap-hub.sh sets it up."""
import json
import os
import pathlib
import subprocess
import sys
import time

run = pathlib.Path(os.environ["FOUND_HUB"])
state = os.environ.get("FOUND_HUB_STATE", "on")
kept = run / "hub.json"
DAY = 86400


def ago(days, hours=3):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() - days * DAY - hours * 3600))


def fail(code, text, body=None):
    if body is not None:
        print(json.dumps(body))
    print(text, file=sys.stderr)
    sys.exit(code)


TAGS = {
    "bug": "d73a4a", "drawing": "a2eeef", "docs": "0075ca", "speed": "fbca04",
    "good first issue": "7057ff", "physics": "0e8a16", "question": "d876e3",
}


def item(number, title, author, days, tags=(), state="OPEN", body="", comments=(), **more):
    return dict(number=number, title=title, author=author, created=ago(days), tags=list(tags),
                state=state, body=body, comments=list(comments), **more)


def beginning():
    trails = """Every body leaves a trail now, as long as `System::trail` says.

## What changes

- The renderer keeps the last places of each body in a **ring buffer**
- `src/trails/mod.rs` fades them out from the oldest one
- [x] Works on the older machines
- [ ] A setting for the color

```rust
let trail = Trail::with_length(120);
renderer.draw(&trail, Fade::Linear);
```

> Trails were asked for in #21.

![A comet with its trail](https://example.invalid/comet.png)
"""
    talk = [
        dict(author="tomasz-k", at=ago(2), body="Lovely. On the big scene it still runs at **60 frames**, so I have nothing against the buffer."),
        dict(author="mira-holt", at=ago(1), body="Thanks! I renamed `fade` as you suggested and added a test for the wrap around."),
    ]
    checks = [
        dict(name="build (macos)", status="COMPLETED", conclusion="SUCCESS"),
        dict(name="test", status="COMPLETED", conclusion="SUCCESS"),
        dict(name="lint", status="COMPLETED", conclusion="SUCCESS"),
    ]
    pulls = [
        item(34, "Trails behind every body", "mira-holt", 3, ["drawing"], body=trails, comments=talk,
             head="feature/trails", checks="SUCCESS", runs=checks, review="APPROVED",
             reviews=[dict(author="tomasz-k", state="APPROVED", at=ago(1, 9), body="Reads well.")],
             added=184, removed=37, files=9, commits=4, mergeable="MERGEABLE"),
        item(33, "Keep the energy of the system constant over long runs with a symplectic integrator", "someone", 5,
             ["physics", "speed"], head="fix/energy", checks="FAILURE", review="CHANGES_REQUESTED",
             body="Leapfrog instead of Euler. The test for a thousand orbits still drifts.",
             runs=[dict(name="test (long orbits)", status="COMPLETED", conclusion="FAILURE"), checks[0], checks[2]],
             added=62, removed=48, files=3, commits=2, mergeable="CONFLICTING",
             comments=[dict(author="mira-holt", at=ago(4), body="The drift comes from the first half step, I think.")]),
        item(31, "Read bodies from a table", "ines-roldan", 9, ["good first issue"], head="tables", checks="PENDING",
             review="REVIEW_REQUIRED", body="For #18.", runs=[dict(name="test", status="IN_PROGRESS", conclusion=None)],
             added=97, removed=4, files=4, commits=3, mergeable="UNKNOWN", crosses="ines-roldan/orbit"),
        item(29, "Try a darker background", "tomasz-k", 16, [], head="dark", draft=True, checks="", review="",
             body="", runs=[], added=3, removed=3, files=1, commits=1, mergeable="MERGEABLE"),
        item(26, "Update the pictures of the guide", "docs-robot", 44, ["docs"], head="pictures", checks="SUCCESS",
             review="", body="", runs=checks[:1], added=0, removed=0, files=6, commits=1, mergeable="MERGEABLE"),
        item(24, "Zoom with two fingers", "mira-holt", 60, ["drawing"], state="MERGED", head="zoom", checks="SUCCESS",
             review="APPROVED", body="", runs=checks, added=51, removed=12, files=3, commits=2, mergeable="UNKNOWN"),
        item(22, "Use a quadtree", "ines-roldan", 75, ["speed"], state="CLOSED", head="quadtree", checks="FAILURE",
             review="", body="", runs=[], added=420, removed=88, files=11, commits=9, mergeable="UNKNOWN"),
    ]
    issues = [
        item(35, "The moon leaves its orbit after about 400 days", "ines-roldan", 1, ["bug", "physics"],
             body="""With the settings of `config.json` the moon is gone after a year and a bit.

1. Open the sun, earth and moon
2. Set the speed to **1 day per second**
3. Wait for about seven minutes

I expected it to stay, or at least to come back.""",
             comments=[dict(author="someone", at=ago(0, 20), body="I can see it too. It is the step size: with half of it the moon stays."),
                       dict(author="tomasz-k", at=ago(0, 5), body="#33 should help with that.")]),
        item(32, "Names next to the planets", "tomasz-k", 6, ["drawing", "good first issue"], body="At least for the large ones."),
        item(28, "Explain the units in the guide", "mira-holt", 17, ["docs"], body="Is `mass` in kilograms or in suns?"),
        item(18, "Read bodies from a table", "ines-roldan", 80, [], body="A CSV file would be enough.",
             comments=[dict(author="someone", at=ago(70), body="Good idea.")]),
        item(21, "Trails", "tomasz-k", 65, ["drawing"], state="CLOSED", reason="COMPLETED", body=""),
        item(15, "Support for black holes", "mira-holt", 120, ["question"], state="CLOSED", reason="NOT_PLANNED", body=""),
    ]
    return {
        "repos": {
            "someone/orbit": dict(pulls=pulls, issues=issues, branches=["main", "feature/trails", "tables"]),
            "nightowl/tide-api": dict(pulls=[], issues=[], branches=["main"], forks=[], theirs=True),
            "nightowl/no-forks": dict(pulls=[], issues=[], branches=["main"], forks=[], theirs=True, closed=True),
        },
    }


def load():
    if kept.exists():
        return json.loads(kept.read_text())
    return beginning()


def save(all):
    kept.write_text(json.dumps(all))


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def bare(slug):
    return run / "github.com" / f"{slug}.git"


def node(v, full=False):
    out = dict(
        number=v["number"], title=v["title"], state=v["state"], isDraft=v.get("draft", False),
        stateReason=v.get("reason"), createdAt=v["created"], author=dict(login=v["author"]),
        labels=dict(nodes=[dict(name=t, color=TAGS[t]) for t in v["tags"]]),
        comments=dict(totalCount=len(v["comments"])), reviewDecision=v.get("review") or None,
        commits=dict(nodes=[dict(commit=dict(statusCheckRollup=dict(state=v["checks"]) if v.get("checks") else None))]),
    )
    if not full:
        return out
    out.update(
        body=v["body"], locked=False, viewerCanUpdate=True,
        comments=dict(totalCount=len(v["comments"]), nodes=[
            dict(author=dict(login=c["author"]), createdAt=c["at"], body=c["body"]) for c in v["comments"]]),
    )
    if "head" in v:
        rollup = dict(state=v["checks"], contexts=dict(nodes=[dict(__typename="CheckRun", **r) for r in v["runs"]])) if v["checks"] else None
        out.update(
            baseRefName="main", headRefName=v["head"], headRefOid="a" * 40, isCrossRepository="crosses" in v,
            headRepository=dict(nameWithOwner=v.get("crosses", "someone/orbit")), mergeable=v["mergeable"],
            mergeStateStatus="CLEAN", additions=v["added"], deletions=v["removed"], changedFiles=v["files"],
            size=dict(totalCount=v["commits"]),
            commits=dict(nodes=[dict(commit=dict(statusCheckRollup=rollup))]),
            reviews=dict(nodes=[dict(author=dict(login=r["author"]), state=r["state"], submittedAt=r["at"], body=r["body"])
                                for r in v.get("reviews", [])]),
        )
    return out


ORGS = [dict(login="orbit-club", viewerCanCreateRepositories=True), dict(login="old-observatory", viewerCanCreateRepositories=False)]
VIEWER = dict(login="someone", organizations=dict(nodes=ORGS))


def ask(query, values):
    all = load()
    data = {}
    if "viewer{" in query:
        data["viewer"] = VIEWER
    if "repository(" not in query:
        return data
    slug = f'{values["owner"]}/{values["name"]}'
    repo = all["repos"].get(slug)
    if repo is None:
        fail(1, "gh: Could not resolve to a Repository", dict(data=dict(repository=None), errors=[
            dict(type="NOT_FOUND", message=f"Could not resolve to a Repository with the name '{slug}'.")]))
    out = dict(nameWithOwner=slug, isFork=bool(repo.get("parent")), hasIssuesEnabled=True, isPrivate=False, isArchived=False,
               viewerPermission="READ" if repo.get("theirs") else "ADMIN", mergeCommitAllowed=True, squashMergeAllowed=True,
               rebaseMergeAllowed=True, forkingAllowed=not repo.get("closed"), defaultBranchRef=dict(name="main"),
               parent=dict(nameWithOwner=repo["parent"], defaultBranchRef=dict(name="main"), pullRequests=dict(nodes=[]),
                           refs=dict(nodes=[dict(name="main")])) if repo.get("parent") else None,
               forks=dict(nodes=[dict(nameWithOwner=f) for f in repo.get("forks", [])]))
    if "states" in values:
        part = "pullRequests" if "pullRequests(first:$first" in query else "issues"
        some = [v for v in repo["pulls" if part == "pullRequests" else "issues"] if v["state"] in values["states"]]
        some.sort(key=lambda v: v["created"], reverse=True)
        out[part] = dict(totalCount=len(some), pageInfo=dict(hasNextPage=False, endCursor=None), nodes=[node(v) for v in some])
    elif "number" in values:
        part = "pulls" if "pullRequest(" in query else "issues"
        found = [v for v in repo[part] if v["number"] == values["number"]]
        out["item"] = node(found[0], True) if found else None
    elif "ref" in values:
        head = git("-C", str(bare(slug)), "rev-parse", "--verify", "--quiet", values["ref"]).stdout.strip()
        out["ref"] = dict(target=dict(oid=head)) if head else None
        out["refs"] = dict(nodes=[dict(name=b) for b in repo["branches"]])
        open_ones = [v for v in repo["pulls"] if v.get("head") == values["branch"] and v["state"] == "OPEN"]
        out["pullRequests"] = dict(nodes=[dict(number=v["number"], headRepositoryOwner=dict(login=slug.split("/")[0])) for v in open_ones])
    data["repository"] = out
    return data


def change(method, path, body):
    all = load()
    parts = path.split("/")
    if method == "POST" and (path == "user/repos" or parts[0] == "orgs"):
        owner = "someone" if path == "user/repos" else parts[1]
        slug = f'{owner}/{body["name"]}'
        if slug in all["repos"] or body["name"] == "taken":
            fail(1, "gh: Validation Failed (HTTP 422)", dict(message="Repository creation failed.", errors=[
                dict(resource="Repository", code="custom", field="name", message="name already exists on this account")]))
        bare(slug).parent.mkdir(parents=True, exist_ok=True)
        git("init", "--quiet", "--bare", str(bare(slug)))
        all["repos"][slug] = dict(pulls=[], issues=[], branches=[], private=body["private"])
        save(all)
        return dict(full_name=slug)
    slug = "/".join(parts[1:3])
    repo = all["repos"].get(slug)
    if repo is None:
        fail(1, "gh: Not Found (HTTP 404)", dict(message="Not Found", status="404"))
    rest = parts[3:]
    if method == "GET":
        if rest == ["branches"]:
            return [dict(name=b) for b in repo["branches"]]
        return dict(full_name=slug)
    if rest == ["forks"]:
        fork = f'{body.get("organization", "someone")}/{body["name"]}'
        bare(fork).parent.mkdir(parents=True, exist_ok=True)
        git("clone", "--quiet", "--bare", str(bare(slug)), str(bare(fork)))
        all["repos"][fork] = dict(pulls=[], issues=[], branches=repo["branches"], parent=slug)
        repo.setdefault("forks", []).append(fork)
        save(all)
        return dict(full_name=fork)
    number = max([v["number"] for v in repo["pulls"] + repo["issues"]] or [0]) + 1
    if rest == ["issues"]:
        repo["issues"].append(item(number, body["title"], "someone", 0, body=body["body"]))
    elif rest == ["pulls"]:
        repo["pulls"].append(item(number, body["title"], "someone", 0, body=body["body"], head=body["head"], draft=body["draft"],
                                  checks="", review="", runs=[], added=5, removed=1, files=1, commits=1, mergeable="MERGEABLE"))
    else:
        number = int(rest[1])
        v = [v for v in repo["pulls"] + repo["issues"] if v["number"] == number][0]
        if rest[-1] == "comments":
            v["comments"].append(dict(author="someone", at=ago(0, 0), body=body["body"]))
        elif rest[-1] == "merge":
            v["state"] = "MERGED"
        else:
            v["state"] = body["state"].upper().replace("CLOSED", "CLOSED")
            v["reason"] = (body.get("state_reason") or "").upper() or None
    save(all)
    return dict(number=number)


args = sys.argv[1:]
if args[:2] == ["config", "get"]:
    print("https")
    sys.exit(0)
if args[:1] != ["api"]:
    fail(1, f"unknown command {args[:1]}")
if state == "signed-out":
    fail(4, "To get started with GitHub CLI, please run:  gh auth login")
if state == "offline":
    fail(1, "error connecting to api.github.com\ncheck your internet connection or https://githubstatus.com")
if state == "limited":
    fail(1, "gh: API rate limit exceeded for user ID 1. (HTTP 403)", dict(message="API rate limit exceeded for user ID 1."))
if state == "hidden":
    fail(1, "gh: Not Found (HTTP 404)", dict(message="Not Found", data=dict(repository=None), errors=[dict(type="NOT_FOUND", message="Could not resolve")]))
if state == "slow":
    time.sleep(60)
body = json.load(sys.stdin) if "--input" in args else None
if "graphql" in args:
    print(json.dumps(dict(data=ask(body["query"], body["variables"]))))
else:
    method = args[args.index("--method") + 1]
    path = [a for a in args if a.split("/")[0] in ("repos", "user", "orgs")][0]
    print(json.dumps(change(method, path, body)))
