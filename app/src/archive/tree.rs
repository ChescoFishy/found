//! What an archive says is in it, as folders and files. An archive is written
//! by anyone: its names can lead anywhere and it can say more than there is, so
//! everything passes through here before it is shown or written.
use super::{Trouble, tar, zip};
use smallvec::SmallVec;
use std::{
    collections::HashMap,
    hash::{BuildHasher, RandomState},
};

/// More than this no archive has that someone wants to look through, and each
/// takes about a hundred bytes while the archive is on show.
pub const MOST: usize = 500_000;
/// The same for all their names together, and where their links lead.
const LETTERS: usize = 96 << 20;
/// Where a link leads is a path, and no Mac follows a longer one.
pub const PATH: usize = 1024;
/// Folders inside folders. Paths on a Mac end long before.
const DEEP: usize = 200;
/// How many of those left out are kept by name.
const TOLD: usize = 50;
/// A date the archive doesn't have.
pub const NO_DATE: i64 = i64::MIN;

pub enum Kind {
    Folder,
    File,
    /// Where it leads, as written.
    Link(Box<str>),
}
/// Where the bytes of a file are.
pub enum Data {
    None,
    Zip(zip::Place),
    Tar(tar::Place),
    /// It is there, but can't be read.
    Bad(Trouble),
}
pub struct Node {
    pub name: Box<str>,
    pub up: u32,
    pub kind: Kind,
    pub size: u64,
    /// Milliseconds since 1970, or `NO_DATE`.
    pub modified: i64,
    pub mode: u32,
    pub data: Data,
    /// By name, once the tree is finished.
    pub inside: Vec<u32>,
}
impl Node {
    pub fn is_folder(&self) -> bool {
        matches!(self.kind, Kind::Folder)
    }
}
/// What the archive tells about one item, before it has a place.
pub struct Item {
    pub kind: Kind,
    pub size: u64,
    pub modified: i64,
    pub mode: u32,
    pub data: Data,
}
#[derive(Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    /// Items that are not shown, and why; the first by name.
    pub left_out: Vec<(String, Trouble)>,
    pub left: usize,
    /// It ends before it should.
    pub cut: bool,
    letters: usize,
    known: HashMap<(u32, u64), u32>,
    hasher: RandomState,
}
/// The steps of a name inside an archive. A slash in front only means the top.
/// One that leads out of its folder is nobody's idea of a name.
pub fn steps(name: &str) -> Result<SmallVec<[&str; 8]>, Trouble> {
    let mut out = SmallVec::new();
    for step in name.split('/') {
        match step {
            "" | "." => {}
            ".." => return Err(Trouble::Outside),
            step if step.contains('\0') => return Err(Trouble::Outside),
            step => out.push(step),
        }
    }
    if out.len() > DEEP {
        return Err(Trouble::Unsupported);
    }
    Ok(out)
}
impl Tree {
    pub fn new() -> Self {
        let mut tree = Self::default();
        tree.nodes.push(Node {
            name: "".into(),
            up: 0,
            kind: Kind::Folder,
            size: 0,
            modified: NO_DATE,
            mode: 0,
            data: Data::None,
            inside: vec![],
        });
        tree
    }
    pub fn leave_out(&mut self, name: &str, why: Trouble) {
        self.left += 1;
        if self.left_out.len() < TOLD {
            let name = name.chars().take(PATH).collect();
            self.left_out.push((name, why))
        }
    }
    /// Notes how much more there is to remember, if there is room for it.
    fn hold(&mut self, letters: usize) -> Result<(), Trouble> {
        self.letters += letters;
        if self.nodes.len() > MOST || self.letters > LETTERS {
            return Err(Trouble::TooMany);
        }
        Ok(())
    }
    /// Turn an item into a link, for when it says so only in its bytes.
    pub fn link(&mut self, id: u32, to: String) -> Result<(), Trouble> {
        self.hold(to.len())?;
        let node = &mut self.nodes[id as usize];
        (node.kind, node.data) = (Kind::Link(to.into()), Data::None);
        Ok(())
    }
    fn child(&self, up: u32, name: &str) -> Option<u32> {
        let key = (up, self.hasher.hash_one(name));
        self.known.get(&key).copied()
    }
    /// What a hard link stands for: only something that came before it.
    pub fn at(&self, name: &str) -> Option<u32> {
        let steps = steps(name).ok()?;
        steps.iter().try_fold(0, |up, step| self.child(up, step))
    }
    fn put(&mut self, up: u32, name: &str, item: Item) -> Result<u32, Trouble> {
        self.hold(name.len())?;
        let id = self.nodes.len() as u32;
        self.known.insert((up, self.hasher.hash_one(name)), id);
        self.nodes[up as usize].inside.push(id);
        self.nodes.push(Node {
            name: name.into(),
            up,
            kind: item.kind,
            size: item.size,
            modified: item.modified,
            mode: item.mode,
            data: item.data,
            inside: vec![],
        });
        Ok(id)
    }
    /// Fails only if there is no room for more. Of two items with one name the
    /// later counts, as for every program that unpacks them one after the other;
    /// but a folder is never lost to a file, or what is in it would be too.
    pub fn add(&mut self, name: &str, item: Item) -> Result<Option<u32>, Trouble> {
        let steps = match steps(name) {
            Ok(steps) => steps,
            Err(why) => {
                self.leave_out(name, why);
                return Ok(None);
            }
        };
        let Some((last, above)) = steps.split_last() else {
            return Ok(None);
        };
        // A few bytes can say "the same as that one" about a long one.
        if let Kind::Link(to) = &item.kind {
            if to.len() > PATH {
                self.leave_out(name, Trouble::Unsupported);
                return Ok(None);
            }
            self.hold(to.len())?
        }
        let folder = || Item {
            kind: Kind::Folder,
            size: 0,
            modified: NO_DATE,
            mode: 0,
            data: Data::None,
        };
        let mut up = 0;
        for step in above {
            up = match self.child(up, step) {
                Some(id) => {
                    let node = &mut self.nodes[id as usize];
                    if !node.is_folder() {
                        // A link here could lead what comes next anywhere.
                        (node.kind, node.data) = (Kind::Folder, Data::None);
                        node.size = 0
                    }
                    id
                }
                None => self.put(up, step, folder())?,
            }
        }
        let Some(id) = self.child(up, last) else {
            return self.put(up, last, item).map(Some);
        };
        let node = &mut self.nodes[id as usize];
        let is_folder = matches!(item.kind, Kind::Folder);
        if node.is_folder() && !is_folder {
            return Ok(None);
        }
        (node.modified, node.mode) = (item.modified, item.mode);
        (node.kind, node.data) = (item.kind, item.data);
        node.size = item.size;
        Ok(Some(id))
    }
    /// No more is coming: put names in order and add up what is in folders.
    pub fn finish(&mut self) {
        self.known = HashMap::new();
        // Whatever is in a folder came after it.
        for id in (1..self.nodes.len()).rev() {
            let (size, up) = (self.nodes[id].size, self.nodes[id].up as usize);
            self.nodes[up].size = self.nodes[up].size.saturating_add(size)
        }
        for id in 0..self.nodes.len() {
            let mut inside = std::mem::take(&mut self.nodes[id].inside);
            inside.sort_unstable_by(|a, b| {
                let name = |id: &u32| &self.nodes[*id as usize].name;
                name(a).cmp(name(b))
            });
            inside.shrink_to_fit();
            self.nodes[id].inside = inside
        }
        self.nodes.shrink_to_fit()
    }
}
