//! The history of a repository, made small enough to look at. Nodes are where
//! something is or happens: a branch, a version, a worktree, a fork. An edge
//! is all the commits between two of them. What came in with a branch that is
//! gone belongs to the edge it was merged in, so that every commit is in one.
use super::*;
use git::{Result, output, passive};
use std::io::{BufRead, BufReader, Read, Write};

/// More are not read. The oldest ones shown then have others before them.
const MOST: usize = 40_000;
const NONE: u32 = u32::MAX;

#[derive(Debug)]
pub struct Commit {
    pub hash: Box<str>,
    /// Those that were read, the one it continues first.
    parents: Vec<u32>,
    /// Seconds since 1970.
    pub when: i64,
    pub author: Box<str>,
    pub email: Box<str>,
    pub subject: Box<str>,
}
impl Commit {
    pub fn is_merge(&self) -> bool {
        self.parents.len() > 1
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Local,
    Remote,
    Tag,
}
#[derive(Debug)]
struct Ref {
    name: String,
    kind: Kind,
    at: u32,
}
#[derive(Default, Debug)]
pub struct History {
    /// None comes after one of its parents.
    pub commits: Vec<Commit>,
    refs: Vec<Ref>,
    trees: Vec<(PathBuf, u32)>,
    /// The branch the others are compared with.
    main: Option<String>,
    pub has_remote: bool,
    pub has_tags: bool,
    /// There are older ones that were not read.
    pub cut: bool,
}
/// What someone wants to see.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Scope {
    Local,
    Global,
    #[default]
    Both,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct View {
    pub scope: Scope,
    pub trees: bool,
    pub versions: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            scope: Scope::Both,
            trees: true,
            versions: true,
        }
    }
}

/// The name of a remote branch without its remote.
fn short(name: &str) -> &str {
    name.split_once('/').map_or(name, |(_, branch)| branch)
}
pub fn read(root: &Path, trees: &[(PathBuf, String)]) -> Result<History> {
    let refs = output(passive(root).args([
        "for-each-ref",
        "--format=%(objectname)%1f%(*objectname)%1f%(refname)%1f%(symref)",
        "refs/heads",
        "refs/remotes",
        "refs/tags",
    ]))?;
    let refs = String::from_utf8_lossy(&refs).into_owned();
    let mut history = History::default();
    let mut named = vec![];
    for line in refs.lines() {
        let mut parts = line.split('\x1f');
        let mut part = || parts.next().unwrap_or_default();
        let (object, peeled, name, symbolic) = (part(), part(), part(), part());
        if !symbolic.is_empty() {
            if name.ends_with("/HEAD") {
                let main = symbolic.strip_prefix("refs/remotes/").map(short);
                history.main = main.map(str::to_owned)
            }
            continue;
        }
        let hash = if peeled.is_empty() { object } else { peeled };
        let kinds = [
            ("refs/heads/", Kind::Local),
            ("refs/remotes/", Kind::Remote),
            ("refs/tags/", Kind::Tag),
        ];
        for (prefix, kind) in kinds {
            if let Some(name) = name.strip_prefix(prefix) {
                named.push((name.to_owned(), kind, hash.to_owned()))
            }
        }
    }
    let mut log = passive(root);
    let count = format!("--max-count={}", MOST + 1);
    log.args(["log", "--topo-order", "--no-show-signature", &count]);
    log.args([
        "--format=%H%x1f%P%x1f%ct%x1f%an%x1f%ae%x1f%s",
        "--branches",
        "--remotes",
    ]);
    // Also what is only checked out. A repository without commits has zeros.
    let heads = trees.iter().map(|(_, head)| head);
    log.args(heads.filter(|h| h.bytes().any(|b| b != b'0')));
    let raw = output(log.arg("--"))?;
    let raw = String::from_utf8_lossy(&raw);
    let lines: Vec<_> = raw.lines().take(MOST).collect();
    history.cut = raw.lines().nth(MOST).is_some();
    let field =
        |line: &'_ str, n: usize| line.splitn(6, '\x1f').nth(n).unwrap_or_default().to_owned();
    let hashes: Vec<_> = lines.iter().map(|line| field(line, 0)).collect();
    let place: HashMap<&str, u32> = hashes.iter().zip(0..).map(|(h, i)| (&**h, i)).collect();
    for (line, hash) in lines.iter().zip(&hashes) {
        let parents = field(line, 1);
        let parents = parents.split(' ').filter_map(|p| place.get(p).copied());
        history.commits.push(Commit {
            hash: hash.as_str().into(),
            parents: parents.collect(),
            when: field(line, 2).parse().unwrap_or_default(),
            author: field(line, 3).into(),
            email: field(line, 4).into(),
            subject: field(line, 5).into(),
        })
    }
    for (name, kind, hash) in named {
        if let Some(&at) = place.get(&*hash) {
            history.has_remote |= kind == Kind::Remote;
            history.has_tags |= kind == Kind::Tag;
            history.refs.push(Ref { name, kind, at })
        }
    }
    let trees = trees.iter();
    history.trees = trees
        .filter_map(|(root, head)| Some((root.clone(), *place.get(&**head)?)))
        .collect();
    Ok(history)
}

/// What stands at a node, each on a card of its own.
#[derive(Clone, PartialEq, Debug)]
pub enum Card {
    /// The branch, and whether it is here and on the remote.
    Branch(SharedString, bool, bool),
    Tree(PathBuf),
    /// The tag, and the number of a version if it is one.
    Tag(SharedString, Option<SharedString>),
}
#[derive(Debug)]
pub struct Node {
    pub commit: u32,
    pub cards: Vec<Card>,
    /// History begins here, or what was read of it.
    pub first: bool,
    pub middle: (f32, f32),
    pub height: f32,
    pub lane: usize,
    pub incoming: Option<usize>,
    row: usize,
    line: usize,
}
#[derive(Debug)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    /// The newest first.
    pub commits: Vec<u32>,
    /// None of them is on the remote, or none is in a branch here.
    pub unpushed: bool,
    pub away: bool,
    pub points: Vec<(f32, f32)>,
}
type Merge = (usize, usize, Vec<(f32, f32)>);

#[derive(Default, Debug)]
pub struct Plan {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// What was merged from where into where last.
    pub merges: Vec<Merge>,
    pub size: (f32, f32),
}
pub const CARD: (f32, f32) = (164., 26.);
pub const APART: f32 = 4.;
pub const DOT: f32 = 12.;
/// Between the middles of two lanes, and between two rows.
const LANE: f32 = CARD.0 + 36.;
const GAP: f32 = 52.;
const MARGIN: f32 = 24.;
/// What floats over the map is there when it is all the way up.
pub const TOP: f32 = 56.;

struct Line {
    /// The oldest first.
    commits: Vec<u32>,
    from: Option<u32>,
}
/// "v0.3.5" is a version, "before-the-move" only a name.
fn version(tag: &str) -> Option<SharedString> {
    let number = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let mut parts = number.split('.');
    let whole = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let first = parts.next().is_some_and(whole);
    let second = parts
        .next()
        .is_some_and(|p| p.starts_with(|c: char| c.is_ascii_digit()));
    (first && second).then(|| number.to_owned().into())
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRef {
    pub name: String,
    pub kind: RefKind,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Branch {
    pub name: String,
    pub remote: bool,
}

impl History {
    pub fn refs_at(&self, commit: u32) -> Vec<CommitRef> {
        let mut out = Vec::new();
        for r in &self.refs {
            if r.at != commit {
                continue;
            }
            let kind = match r.kind {
                Kind::Local => RefKind::Local,
                Kind::Remote => RefKind::Remote,
                Kind::Tag => RefKind::Tag,
            };
            out.push(CommitRef {
                name: r.name.clone(),
                kind,
            });
        }
        out
    }

    /// Resolve a display label on a remote branch card back to its full remote
    /// ref name (e.g. `"feature/foo"` -> `"origin/feature/foo"`).
    pub fn remote_ref_for(&self, commit: u32, label: &str) -> Option<String> {
        self.of(Kind::Remote)
            .find(|r| r.at == commit && (r.name == label || short(&r.name) == label))
            .map(|r| r.name.clone())
    }

    pub fn commit_for_hash(&self, hash: &str) -> Option<u32> {
        self.commits
            .iter()
            .position(|c| c.hash.as_ref() == hash)
            .map(|i| i as u32)
    }

    pub fn branches(&self) -> impl Iterator<Item = Branch> + '_ {
        self.refs
            .iter()
            .filter(|r| r.kind != Kind::Tag)
            .map(|r| Branch {
                name: r.name.clone(),
                remote: r.kind == Kind::Remote,
            })
    }

    /// Git's topological order already puts each commit before its parents.
    /// Follow both sides of merges and keep each ancestor only once.
    pub fn log(&self, root: &Path, branch: Option<&Branch>) -> Vec<u32> {
        let tip = match branch {
            Some(b) => {
                let kind = if b.remote { Kind::Remote } else { Kind::Local };
                self.of(kind).find(|r| r.name == b.name).map(|r| r.at)
            }
            None => self
                .trees
                .iter()
                .find(|(p, _)| p == root)
                .map(|(_, at)| *at),
        };
        self.reach(tip.into_iter())
            .into_iter()
            .enumerate()
            .filter_map(|(c, seen)| seen.then_some(c as u32))
            .collect()
    }

    /// Choose the best branch for viewing `commit` in History, preferring the
    /// branch that owns `edge_to` on the Map. Returns `None` when the current
    /// checkout (`root`) is the best match.
    pub fn branch_for(
        &self,
        root: &Path,
        commit: u32,
        plan: &Plan,
        edge_to: Option<usize>,
    ) -> Option<Branch> {
        let contains = |branch: Option<&Branch>| self.log(root, branch).contains(&commit);
        let ref_at = |at: u32| -> Option<Option<Branch>> {
            if self.trees.iter().any(|(p, head)| p == root && *head == at) && contains(None) {
                return Some(None);
            }
            for kind in [Kind::Local, Kind::Remote] {
                if let Some(r) = self.of(kind).find(|r| r.at == at) {
                    let b = Branch {
                        name: r.name.clone(),
                        remote: kind == Kind::Remote,
                    };
                    if contains(Some(&b)) {
                        return Some(Some(b));
                    }
                }
            }
            None
        };
        if let Some(to) = edge_to
            && let Some(node) = plan.nodes.get(to)
        {
            if let Some(chosen) = ref_at(node.commit) {
                return chosen;
            }
            // Walk forward along the same lineage (line) in the plan to reach its tip branch.
            let line = node.line;
            let mut cur = to;
            let mut seen = HashSet::new();
            while seen.insert(cur) {
                let next = plan
                    .edges
                    .iter()
                    .find(|e| e.from == cur && plan.nodes[e.to].line == line)
                    .map(|e| e.to);
                let Some(next) = next else { break };
                if let Some(chosen) = ref_at(plan.nodes[next].commit) {
                    return chosen;
                }
                cur = next;
            }
            // Any descendant node on the map that has a branch card.
            let mut stack = vec![to];
            let mut visited = HashSet::new();
            while let Some(n) = stack.pop() {
                if !visited.insert(n) {
                    continue;
                }
                if let Some(chosen) = ref_at(plan.nodes[n].commit) {
                    return chosen;
                }
                for e in plan.edges.iter().filter(|e| e.from == n) {
                    stack.push(e.to);
                }
            }
        }
        if contains(None) {
            return None;
        }
        for kind in [Kind::Local, Kind::Remote] {
            for r in self.of(kind) {
                let b = Branch {
                    name: r.name.clone(),
                    remote: kind == Kind::Remote,
                };
                if contains(Some(&b)) {
                    return Some(b);
                }
            }
        }
        None
    }

    /// All that `tips` have in their history.
    fn reach(&self, tips: impl Iterator<Item = u32>) -> Vec<bool> {
        let mut found = vec![false; self.commits.len()];
        tips.for_each(|tip| found[tip as usize] = true);
        for at in 0..found.len() {
            if found[at] {
                for &p in &self.commits[at].parents {
                    found[p as usize] = true
                }
            }
        }
        found
    }
    fn of(&self, kind: Kind) -> impl Iterator<Item = &Ref> {
        self.refs.iter().filter(move |r| r.kind == kind)
    }
    /// One line for each branch: what it has that none before it has, along
    /// the first parents. One that goes on from the end of another is the same.
    fn lines(&self, tips: &[u32], owner: &mut [(u32, u32)]) -> Vec<Line> {
        let mut lines: Vec<Line> = vec![];
        for &tip in tips {
            let mut own = vec![];
            let mut at = Some(tip);
            while let Some(c) = at.filter(|&c| owner[c as usize].0 == NONE) {
                own.push(c);
                at = self.commits[c as usize].parents.first().copied()
            }
            if own.is_empty() {
                continue;
            }
            own.reverse();
            let continued = at.map(|c| owner[c as usize].0 as usize);
            let continued = continued.filter(|&l| lines[l].commits.last().copied() == at);
            let line = continued.unwrap_or_else(|| {
                lines.push(Line {
                    commits: vec![],
                    from: at,
                });
                lines.len() - 1
            });
            for c in own {
                owner[c as usize] = (line as u32, lines[line].commits.len() as u32);
                lines[line].commits.push(c)
            }
        }
        lines
    }
    pub fn plan(&self, view: View) -> Plan {
        let here = view.scope != Scope::Global;
        let there = view.scope != Scope::Local && self.has_remote;
        let trees: Vec<_> = self.trees.iter().filter(|_| here && view.trees).collect();
        let mut branches: Vec<_> = self.refs.iter().collect();
        branches.retain(|r| match r.kind {
            Kind::Local => here,
            Kind::Remote => there,
            Kind::Tag => false,
        });
        // The main one first, so that the others part from it.
        let mains = [self.main.as_deref(), Some("main"), Some("master")];
        let main = |r: &Ref| {
            let name = if r.kind == Kind::Remote {
                short(&r.name)
            } else {
                &r.name
            };
            let at = mains.iter().position(|m| *m == Some(name));
            at.unwrap_or(mains.len())
        };
        branches.sort_by_key(|r| {
            let when = self.commits[r.at as usize].when;
            (main(r), r.kind == Kind::Remote, std::cmp::Reverse(when))
        });
        let mut tips: Vec<_> = branches.iter().map(|r| r.at).collect();
        tips.extend(trees.iter().map(|(_, at)| at));
        let shown = self.reach(tips.iter().copied());
        let tags = self.of(Kind::Tag);
        let tags: Vec<_> = tags
            .filter(|t| view.versions && shown[t.at as usize])
            .collect();
        // One that was made on a branch which is gone still has its place.
        tips.extend(tags.iter().map(|t| t.at));
        let mut owner = vec![(NONE, 0); self.commits.len()];
        let lines = self.lines(&tips, &mut owner);

        // Whatever else is in there came with a merge, the earliest that has it.
        let mut brought: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut merges: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
        for c in (0..self.commits.len() as u32).rev() {
            let (line, place) = owner[c as usize];
            let direct =
                line != NONE && lines[line as usize].commits.get(place as usize) == Some(&c);
            if !direct {
                continue;
            }
            for &p in self.commits[c as usize].parents.iter().skip(1) {
                let from = owner[p as usize].0;
                let with = lines
                    .get(from as usize)
                    .is_some_and(|l| l.commits.get(owner[p as usize].1 as usize) == Some(&p));
                if with && from != line {
                    // From old to new, so the last one stays.
                    merges.insert((from, line), (p, c));
                }
                let mut next = vec![p];
                while let Some(p) = next.pop() {
                    if owner[p as usize].0 == NONE {
                        // No commit of a line is ever in this place.
                        owner[p as usize] = (line, NONE);
                        brought.entry(c).or_default().push(p);
                        next.extend(&self.commits[p as usize].parents)
                    }
                }
            }
        }
        let mut key: HashSet<u32> = tips.iter().copied().collect();
        key.extend(lines.iter().filter_map(|l| l.from));
        key.extend(
            lines
                .iter()
                .filter(|l| l.from.is_none())
                .map(|l| l.commits[0]),
        );
        key.extend(merges.values().flat_map(|&(a, b)| [a, b]));

        let mut plan = Plan::default();
        // Precompute per-commit lookup tables once so building cards is O(N)
        // instead of O(N^2) on repositories with many branches or tags.
        let several = {
            let remotes = self.of(Kind::Remote).filter_map(|r| r.name.split_once('/'));
            remotes
                .map(|(remote, _)| remote)
                .collect::<HashSet<_>>()
                .len()
                > 1
        };
        let local_names: HashSet<&str> = branches
            .iter()
            .filter(|b| b.kind == Kind::Local)
            .map(|b| b.name.as_str())
            .collect();
        let mut branches_at: HashMap<u32, Vec<&Ref>> = HashMap::new();
        for &r in &branches {
            branches_at.entry(r.at).or_default().push(r);
        }
        let mut trees_at: HashMap<u32, Vec<&PathBuf>> = HashMap::new();
        for &(root, at) in &trees {
            trees_at.entry(*at).or_default().push(root);
        }
        let mut tags_at: HashMap<u32, Vec<&Ref>> = HashMap::new();
        for &t in &tags {
            tags_at.entry(t.at).or_default().push(t);
        }
        // Parents before what comes after them.
        let mut keys: Vec<_> = key.into_iter().collect();
        keys.sort_unstable_by(|a, b| b.cmp(a));
        let node: HashMap<u32, usize> = keys.iter().zip(0..).map(|(&c, n)| (c, n)).collect();
        for &commit in &keys {
            let line = owner[commit as usize].0 as usize;
            let first = lines[line].from.is_none() && lines[line].commits[0] == commit;
            let cards = Self::cards_at(
                several,
                &local_names,
                branches_at.get(&commit).map_or(&[], Vec::as_slice),
                trees_at.get(&commit).map_or(&[], Vec::as_slice),
                tags_at.get(&commit).map_or(&[], Vec::as_slice),
            );
            let height = match cards.len() as f32 {
                0. => DOT,
                n => n * CARD.1 + (n - 1.) * APART,
            };
            plan.nodes.push(Node {
                commit,
                cards,
                first,
                middle: (0., 0.),
                height,
                lane: 0,
                incoming: None,
                row: 0,
                line,
            })
        }
        let pushed = self.reach(self.of(Kind::Remote).map(|r| r.at));
        let local = self.of(Kind::Local).map(|r| r.at);
        let local = self.reach(local.chain(self.trees.iter().map(|t| t.1)));
        for line in &lines {
            let mut from = line.from.map(|c| node[&c]);
            let mut commits = vec![];
            for &c in &line.commits {
                commits.push(c);
                commits.extend(brought.remove(&c).unwrap_or_default());
                let Some(&to) = node.get(&c) else { continue };
                let mut commits = std::mem::take(&mut commits);
                if let Some(from) = from {
                    commits.sort_unstable();
                    let none = |found: &[bool]| commits.iter().all(|&c| !found[c as usize]);
                    plan.edges.push(Edge {
                        from,
                        to,
                        unpushed: self.has_remote && none(&pushed),
                        away: none(&local),
                        commits,
                        points: vec![],
                    })
                }
                from = Some(to)
            }
        }
        let merges = merges.values().map(|(a, b)| (node[a], node[b], vec![]));
        plan.merges = merges.collect();
        plan.merges.sort_unstable_by_key(|m| (m.0, m.1));
        plan.place(&lines, &node);
        plan
    }
    fn cards_at(
        several: bool,
        local_names: &HashSet<&str>,
        branches: &[&Ref],
        trees: &[&PathBuf],
        tags: &[&Ref],
    ) -> Vec<Card> {
        let mut cards = vec![];
        for r in branches.iter().filter(|r| r.kind == Kind::Local) {
            cards.push(Card::Branch(r.name.clone().into(), true, false))
        }
        for r in branches.iter().filter(|r| r.kind == Kind::Remote) {
            let short_name = short(&r.name);
            let same = cards.iter_mut().find_map(|card| match card {
                Card::Branch(name, true, there) if *name == *short_name => Some(there),
                _ => None,
            });
            match same {
                Some(there) => *there = true,
                None => {
                    // Its name alone would be the one of the branch here.
                    let both = local_names.contains(short_name);
                    let name = if several || both {
                        &r.name
                    } else {
                        short_name
                    };
                    cards.push(Card::Branch(name.to_owned().into(), false, true))
                }
            }
        }
        cards.extend(trees.iter().map(|root| Card::Tree((*root).clone())));
        cards.extend(
            tags.iter()
                .map(|t| Card::Tag(t.name.clone().into(), version(&t.name))),
        );
        cards
    }
}
impl Plan {
    /// Rows go down with time and every line has a lane, to the right of the
    /// one it comes from. The latest are the nearest, so that few lines cross.
    fn place(&mut self, lines: &[Line], node: &HashMap<u32, usize>) {
        if self.nodes.is_empty() {
            return;
        }
        let mut before: Vec<Vec<usize>> = vec![vec![]; self.nodes.len()];
        for (from, to) in (self.edges.iter().map(|e| (e.from, e.to)))
            .chain(self.merges.iter().map(|m| (m.0, m.1)))
        {
            before[to].push(from)
        }
        for n in 0..self.nodes.len() {
            let rows = before[n].iter().map(|&b| self.nodes[b].row + 1);
            self.nodes[n].row = rows.max().unwrap_or(0)
        }
        // From the row it leaves to its last one.
        let spans: Vec<(usize, usize)> = lines
            .iter()
            .map(|line| {
                let last = line.commits.iter().rev().find_map(|c| node.get(c));
                let last = last.map_or(0, |&n| self.nodes[n].row);
                let from = line.from.map(|c| self.nodes[node[&c]].row);
                (from.map_or(0, |row| row + 1).min(last), last)
            })
            .collect();
        let mut children: Vec<Vec<usize>> = vec![vec![]; lines.len()];
        let mut waiting = vec![];
        for (n, line) in lines.iter().enumerate() {
            match line.from {
                Some(c) => children[self.nodes[node[&c]].line].push(n),
                None => waiting.push((n, 0)),
            }
        }
        waiting.reverse();
        let mut taken: Vec<Vec<(usize, usize)>> = vec![];
        let mut lanes = vec![0; lines.len()];
        while let Some((line, least)) = waiting.pop() {
            let (top, end) = spans[line];
            let free = |lane: &usize| {
                let taken = taken.get(*lane).map_or(&[][..], |t| t);
                taken.iter().all(|&(a, b)| b < top || end < a)
            };
            let lane = (least..).find(free).unwrap_or(least);
            taken.resize(taken.len().max(lane + 1), vec![]);
            taken[lane].push((top, end));
            lanes[line] = lane;
            // The last one put there is the next one to be placed.
            children[line].sort_by_key(|&c| (spans[c].0, std::cmp::Reverse(c)));
            waiting.extend(children[line].iter().map(|&c| (c, lane + 1)))
        }
        let rows = self.nodes.iter().map(|n| n.row).max().unwrap_or(0) + 1;
        let mut heights = vec![DOT; rows];
        for n in &mut self.nodes {
            n.lane = lanes[n.line];
            heights[n.row] = heights[n.row].max(n.height)
        }
        let mut tops = vec![TOP];
        for (row, height) in heights.iter().enumerate() {
            tops.push(tops[row] + height + GAP)
        }
        for n in &mut self.nodes {
            let x = MARGIN + CARD.0 / 2. + n.lane as f32 * LANE;
            n.middle = (x, tops[n.row] + heights[n.row] / 2.)
        }
        let lanes = taken.len() as f32;
        self.size = (
            2. * MARGIN + CARD.0 + (lanes - 1.) * LANE,
            tops[rows] - GAP + MARGIN,
        );
        for (index, e) in self.edges.iter_mut().enumerate() {
            self.nodes[e.to].incoming = Some(index);
            let (a, b) = (&self.nodes[e.from], &self.nodes[e.to]);
            // Give the longer forks a higher track so they do not cover
            // shorter branches leaving the same commit.
            let skip = b.lane.saturating_sub(a.lane + 1).min(3);
            let turn = tops[a.row] + heights[a.row] + 16. - 4. * skip as f32;
            let down = (b.middle.0, b.middle.1 - b.height / 2.);
            let up = (a.middle.0, a.middle.1 + a.height / 2.);
            e.points = if a.lane == b.lane {
                vec![up, down]
            } else {
                rounded(&[up, (up.0, turn), (down.0, turn), down])
            }
        }
        // Between the lanes and over the row where they arrive, behind no card.
        for (n, (from, to, points)) in self.merges.iter_mut().enumerate() {
            let (a, b) = (&self.nodes[*from], &self.nodes[*to]);
            let half = |n: &Node| {
                if n.cards.is_empty() {
                    DOT / 2.
                } else {
                    CARD.0 / 2.
                }
            };
            let shift = (n % 3) as f32 * 5. - 5.;
            let way = if b.lane >= a.lane { 1. } else { -1. };
            // Two in one lane have to go around what is between them.
            let into = if b.lane == a.lane { 1. } else { -way };
            let out = a.middle.0 + way * (LANE / 2. + shift);
            let near = b.middle.0 + into * (LANE / 2. + shift);
            // Next to each other, both sides are the same.
            let near = if (out - near).abs() < 20. { out } else { near };
            let over = tops[b.row] - 5. + shift * 0.5;
            let mut all = vec![(a.middle.0 + way * half(a), a.middle.1), (out, a.middle.1)];
            if (out - near).abs() > 1. {
                all.extend([(out, over), (near, over)])
            }
            all.extend([
                (near, b.middle.1),
                (b.middle.0 + into * half(b), b.middle.1),
            ]);
            *points = rounded(&all)
        }
    }
    /// The edge that passes here, or nearly.
    pub fn edge_at(&self, x: f32, y: f32, near: f32) -> Option<usize> {
        let off = |e: &Edge| {
            let parts = e.points.windows(2).map(|p| {
                let (a, b) = (p[0], p[1]);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let t = ((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(0.001);
                let t = t.clamp(0., 1.);
                (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
            });
            parts.fold(f32::MAX, f32::min)
        };
        let all = self.edges.iter().map(off).enumerate();
        let nearest = all.min_by(|a, b| a.1.total_cmp(&b.1));
        nearest.filter(|(_, off)| *off <= near).map(|(n, _)| n)
    }
}

/// Sample each bend once, so paint, hit tests and the moving highlight all
/// follow exactly the same route. The short ends of merges stay straight.
fn rounded(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut route = vec![points[0]];
    for triple in points.windows(3) {
        let [a, corner, b] = triple else { continue };
        let toward = |p: &(f32, f32)| {
            let (dx, dy) = (p.0 - corner.0, p.1 - corner.1);
            let part = (18. / dx.hypot(dy).max(0.01)).min(0.5);
            (dx * part, dy * part)
        };
        let (start, end) = (toward(a), toward(b));
        for step in 0..=8 {
            let t = step as f32 / 8.;
            let blend = |x, y| (1. - t).powi(2) * x + t * t * y;
            route.push((
                corner.0 + blend(start.0, end.0),
                corner.1 + blend(start.1, end.1),
            ));
        }
    }
    route.push(points[points.len() - 1]);
    route
}

/// Lines that a commit added and removed, and how many files it is about.
pub type Sum = [usize; 3];
#[cfg(test)]
pub fn sums(root: &Path, hashes: &[Box<str>]) -> Result<HashMap<Box<str>, Sum>> {
    sums_with_stop(root, hashes, &archive::Stop::default())
}
/// What some commits changed, in the order asked for. A merge has nothing of
/// its own. Cancels and reaps the child when `stop` is requested.
pub fn sums_with_stop(
    root: &Path,
    hashes: &[Box<str>],
    stop: &archive::Stop,
) -> Result<HashMap<Box<str>, Sum>> {
    if stop.is_asked() {
        return Err(String::new());
    }
    let mut cmd = passive(root);
    cmd.args(["diff-tree", "--stdin", "--root", "-r", "-M", "--numstat"]);
    cmd.args(["--no-ext-diff", "--no-textconv"]);
    cmd.stdin(std::process::Stdio::piped());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("Git • {e}"))?;
    let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Git".into());
    };
    let mut all: HashMap<Box<str>, Sum> = hashes.iter().map(|h| (h.clone(), [0; 3])).collect();
    let asked = hashes.iter().map(|h| format!("{h}\n")).collect::<String>();
    let mut cancelled = false;
    std::thread::scope(|s| {
        // It can answer before it has read everything.
        s.spawn(move || to.write_all(asked.as_bytes()));
        let mut from = BufReader::new(from);
        let mut line = vec![];
        let mut current: Option<Box<str>> = None;
        loop {
            if stop.is_asked() {
                cancelled = true;
                let _ = child.kill();
                break;
            }
            line.clear();
            // A name can be long, but not endless.
            match (&mut from).take(1 << 20).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&line);
            let mut parts = text.trim_end().splitn(3, '\t');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(added), Some(removed), Some(_)) => {
                    if let Some(sum) = current.as_ref().and_then(|c| all.get_mut(c)) {
                        sum[0] += added.parse::<usize>().unwrap_or(0);
                        sum[1] += removed.parse::<usize>().unwrap_or(0);
                        sum[2] += 1
                    }
                }
                (Some(hash), None, None) => current = Some(hash.into()),
                _ => {}
            }
        }
    });
    let done = child.wait().map_err(|e| format!("Git • {e}"))?;
    if cancelled {
        Err(String::new())
    } else if done.success() {
        Ok(all)
    } else {
        Err("Git".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::tests::{Fixture, run};

    fn commit(root: &Path, words: &str) {
        fs::write(root.join(words), "a line\nanother\n").unwrap();
        run(root, &["add", "."]);
        run(root, &["commit", "-m", words]);
    }
    fn history(root: &Path) -> History {
        let trees = git::list_worktrees(root).unwrap();
        let trees: Vec<_> = trees.into_iter().map(|t| (t.root, t.head)).collect();
        read(root, &trees).unwrap()
    }
    fn only(scope: Scope) -> View {
        View {
            scope,
            trees: false,
            versions: false,
        }
    }
    /// "main 3 dev" for three commits from one to the other.
    fn told(h: &History, plan: &Plan) -> Vec<String> {
        let name = |n: usize| {
            let node = &plan.nodes[n];
            match node.cards.first() {
                Some(Card::Branch(name, here, there)) => {
                    let signs = [("", *here && *there), ("~", !*here), ("*", !*there)];
                    let sign = signs.iter().find(|s| s.1).unwrap().0;
                    format!("{name}{sign}")
                }
                Some(Card::Tag(name, _)) => name.to_string(),
                Some(Card::Tree(root)) => format!("[{}]", root.file_name().unwrap().display()),
                None => h.commits[node.commit as usize].subject.to_string(),
            }
        };
        let edges = plan.edges.iter();
        let mut all: Vec<_> = edges
            .map(|e| format!("{} {} {}", name(e.from), e.commits.len(), name(e.to)))
            .chain(
                plan.merges
                    .iter()
                    .map(|m| format!("{} > {}", name(m.0), name(m.1))),
            )
            .collect();
        all.sort();
        all
    }
    /// No two cards on top of each other, and nothing before its parents.
    fn is_tidy(plan: &Plan) {
        for (n, a) in plan.nodes.iter().enumerate() {
            for b in &plan.nodes[n + 1..] {
                let apart = (a.middle.1 - b.middle.1).abs() >= (a.height + b.height) / 2.;
                assert!((a.middle.0 - b.middle.0).abs() >= CARD.0 || apart);
            }
            assert!(a.middle.0 > 0. && a.middle.0 < plan.size.0);
            assert!(a.middle.1 > 0. && a.middle.1 < plan.size.1);
        }
        for (from, to) in (plan.edges.iter().map(|e| (e.from, e.to)))
            .chain(plan.merges.iter().map(|m| (m.0, m.1)))
        {
            assert!(plan.nodes[from].middle.1 < plan.nodes[to].middle.1)
        }
    }
    #[::core::prelude::v1::test]
    fn commits_are_between_the_branches_they_are_in() {
        let f = Fixture::new();
        let root = f.init();
        commit(&root, "one");
        run(&root, &["switch", "-c", "dev"]);
        commit(&root, "two");
        commit(&root, "three");
        run(&root, &["switch", "main"]);
        commit(&root, "four");
        // A branch that is gone after its merge is in the commits of main.
        run(&root, &["switch", "-c", "gone"]);
        commit(&root, "five");
        commit(&root, "six");
        run(&root, &["switch", "main"]);
        run(&root, &["merge", "--no-ff", "-m", "with gone", "gone"]);
        run(&root, &["branch", "-d", "gone"]);
        let h = history(&root);
        let plan = h.plan(only(Scope::Both));
        assert_eq!(
            told(&h, &plan),
            ["one 2 dev*", "one 4 main*", "start 1 one"]
        );
        is_tidy(&plan);
        // Every commit but the first is in one edge.
        let all: Vec<_> = plan.edges.iter().flat_map(|e| &e.commits).collect();
        assert_eq!((all.len(), h.commits.len()), (7, 8));
        assert!(!h.has_remote && plan.edges.iter().all(|e| !e.unpushed));

        run(&root, &["switch", "dev"]);
        run(&root, &["merge", "--no-ff", "-m", "with main", "main"]);
        commit(&root, "seven");
        let h = history(&root);
        let plan = h.plan(only(Scope::Both));
        let main = h.branches().find(|b| b.name == "main").unwrap();
        let rows = h.log(&root, Some(&main));
        assert_eq!(rows.len(), 6);
        assert_eq!(&*h.commits[rows[0] as usize].subject, "with gone");
        assert!(told(&h, &plan).contains(&"main* > with main".into()));
        is_tidy(&plan)
    }
    #[::core::prelude::v1::test]
    fn here_there_and_both() {
        let f = Fixture::new();
        let root = f.init();
        let hub = f.0.join("hub.git");
        run(&root, &["branch", "far"]);
        run(&root, &["clone", "--bare", ".", hub.to_str().unwrap()]);
        run(&root, &["branch", "-D", "far"]);
        run(&root, &["remote", "add", "origin", hub.to_str().unwrap()]);
        run(&root, &["fetch"]);
        commit(&root, "mine");
        let h = history(&root);
        assert!(h.has_remote);
        let far = h.branches().find(|b| b.name == "origin/far").unwrap();
        assert_eq!(h.log(&root, None).len(), 2);
        let remote = h.log(&root, Some(&far));
        assert_eq!(remote.len(), 1);
        assert_eq!(&*h.commits[remote[0] as usize].subject, "start");
        let shown = |scope| {
            let plan = h.plan(only(scope));
            is_tidy(&plan);
            let cards = plan.nodes.into_iter().flat_map(|n| n.cards);
            let mut cards: Vec<_> = cards
                .map(|c| match c {
                    Card::Branch(name, here, there) => (name.to_string(), here, there),
                    _ => unreachable!(),
                })
                .collect();
            cards.sort();
            cards
        };
        let main = || "main".to_owned();
        assert_eq!(shown(Scope::Local), [(main(), true, false)]);
        let far = ("far".to_owned(), false, true);
        assert_eq!(shown(Scope::Global), [far.clone(), (main(), false, true)]);
        assert_eq!(
            shown(Scope::Both),
            [
                far,
                (main(), true, false),
                ("origin/main".into(), false, true)
            ]
        );
        let plan = h.plan(only(Scope::Both));
        assert!(plan.edges.len() == 1 && plan.edges[0].unpushed && !plan.edges[0].away);
    }
    #[::core::prelude::v1::test]
    fn versions_and_worktrees_are_where_their_commit_is() {
        let f = Fixture::new();
        let root = f.init();
        run(&root, &["tag", "-a", "v0.3.5", "-m", "It is out"]);
        commit(&root, "one");
        let linked = f.0.join("apart");
        let to = linked.to_str().unwrap();
        run(&root, &["worktree", "add", "--detach", to, "HEAD"]);
        commit(&linked, "two");
        let h = history(&root);
        let view = View::default();
        let plan = h.plan(view);
        is_tidy(&plan);
        let cards = |plan: &Plan, words: &str| {
            let mut nodes = plan.nodes.iter();
            let at = nodes.find(|n| &*h.commits[n.commit as usize].subject == words);
            at.map(|n| n.cards.clone())
        };
        let tag = Card::Tag("v0.3.5".into(), Some("0.3.5".into()));
        assert_eq!(cards(&plan, "start"), Some(vec![tag]));
        assert_eq!(cards(&plan, "two"), Some(vec![Card::Tree(linked)]));
        let main = Card::Branch("main".into(), true, false);
        assert_eq!(cards(&plan, "one"), Some(vec![main, Card::Tree(root)]));
        // What is only there because of a worktree goes with it.
        let plan = h.plan(only(Scope::Both));
        assert_eq!(cards(&plan, "two"), None);
        assert_eq!(cards(&plan, "start"), Some(vec![]));
        for (tag, number) in [
            ("v1.2", Some("1.2")),
            ("2.0.0-beta.1", Some("2.0.0-beta.1")),
            ("before", None),
            ("v2", None),
            ("app-1.2", None),
        ] {
            assert_eq!(version(tag).as_deref(), number)
        }
    }
    #[::core::prelude::v1::test]
    fn sums_are_those_of_each_commit() {
        let f = Fixture::new();
        let root = f.init();
        commit(&root, "one");
        fs::write(root.join("one"), "a line\n").unwrap();
        commit(&root, "ünd\tzwei");
        let h = history(&root);
        let hashes: Vec<_> = h.commits.iter().map(|c| c.hash.clone()).collect();
        let sums = sums(&root, &hashes).unwrap();
        let sums: Vec<_> = hashes.iter().map(|h| sums[h]).collect();
        assert_eq!(sums, [[2, 1, 2], [2, 0, 1], [2, 0, 2]]);
    }
    #[::core::prelude::v1::test]
    fn an_edge_is_found_where_it_passes() {
        let f = Fixture::new();
        let root = f.init();
        run(&root, &["branch", "side"]);
        commit(&root, "one");
        run(&root, &["switch", "side"]);
        commit(&root, "two");
        let plan = history(&root).plan(only(Scope::Both));
        assert_eq!(plan.edges.len(), 2);
        for (n, e) in plan.edges.iter().enumerate() {
            assert_eq!(plan.nodes[e.to].incoming, Some(n));
            // The final bend is unique to this lane. Check the curve too,
            // where the old right-angled hit area missed the visible stroke.
            if e.points.len() > 2 {
                let bend = e.points[e.points.len() - 6];
                assert_eq!(plan.edge_at(bend.0, bend.1, 0.1), Some(n));
            }
            let [.., a, b] = e.points[..] else { panic!() };
            assert_eq!(
                plan.edge_at((a.0 + b.0) / 2. + 3., (a.1 + b.1) / 2., 6.),
                Some(n)
            );
        }
        assert_eq!(plan.edge_at(-50., -50., 6.), None);
    }
    #[::core::prelude::v1::test]
    fn a_long_history_is_planned_at_once() {
        // Twenty branches that merge each other all the time.
        let mut h = History::default();
        let count = 40_000u32;
        for c in 0..count {
            let parents = [c + 20, c + 1 + c * 7 % 90];
            let parents = parents.into_iter().filter(|p| *p < count);
            h.commits.push(Commit {
                hash: c.to_string().into(),
                parents: parents.collect(),
                when: (count - c).into(),
                author: "".into(),
                email: "".into(),
                subject: "".into(),
            })
        }
        h.refs = (0..20)
            .map(|n| Ref {
                name: format!("b{n}"),
                kind: Kind::Local,
                at: n,
            })
            .collect();
        let start = std::time::Instant::now();
        let plan = h.plan(View::default());
        assert!(start.elapsed().as_secs() < 2);
        is_tidy(&plan);
        let edges = plan.edges.iter().map(|e| e.commits.len()).sum::<usize>();
        let first = plan.nodes.iter().filter(|n| n.first).count();
        assert_eq!(edges + first, count as usize)
    }

    #[::core::prelude::v1::test]
    fn branch_for_picks_the_branch_owning_the_edge() {
        let f = Fixture::new();
        let root = f.init();
        commit(&root, "base");
        run(&root, &["switch", "-c", "feature/wing"]);
        commit(&root, "feat-1");
        commit(&root, "feat-2");
        run(&root, &["switch", "main"]);
        commit(&root, "main-1");
        let h = history(&root);
        let plan = h.plan(View::default());
        let feat_edge = plan
            .edges
            .iter()
            .find(|e| {
                e.commits
                    .iter()
                    .any(|&c| &*h.commits[c as usize].subject == "feat-1")
            })
            .unwrap();
        let feat_commit = *feat_edge
            .commits
            .iter()
            .find(|&&c| &*h.commits[c as usize].subject == "feat-1")
            .unwrap();
        let picked = h.branch_for(&root, feat_commit, &plan, Some(feat_edge.to));
        assert_eq!(
            picked,
            Some(Branch {
                name: "feature/wing".into(),
                remote: false,
            })
        );
        // The main edge resolves to the current checkout (None).
        let main_edge = plan
            .edges
            .iter()
            .find(|e| {
                e.commits
                    .iter()
                    .any(|&c| &*h.commits[c as usize].subject == "main-1")
            })
            .unwrap();
        let main_commit = main_edge.commits[0];
        assert_eq!(
            h.branch_for(&root, main_commit, &plan, Some(main_edge.to)),
            None
        );
    }

    #[::core::prelude::v1::test]
    fn refs_at_and_remote_ref_lookup_match_commits() {
        let f = Fixture::new();
        let root = f.init();
        let hub = f.0.join("hub.git");
        run(&root, &["branch", "far"]);
        run(&root, &["tag", "v1.0.0"]);
        run(&root, &["clone", "--bare", ".", hub.to_str().unwrap()]);
        run(&root, &["branch", "-D", "far"]);
        run(&root, &["remote", "add", "origin", hub.to_str().unwrap()]);
        run(&root, &["fetch"]);
        let h = history(&root);
        let tip = h.commit_for_hash(&h.commits[0].hash).unwrap();
        let refs = h.refs_at(tip);
        assert!(refs.iter().any(|r| r.kind == RefKind::Local && r.name == "main"));
        assert!(refs.iter().any(|r| r.kind == RefKind::Tag && r.name == "v1.0.0"));
        assert_eq!(
            h.remote_ref_for(tip, "far").as_deref(),
            Some("origin/far")
        );
        assert_eq!(
            h.remote_ref_for(tip, "origin/far").as_deref(),
            Some("origin/far")
        );
    }
}
