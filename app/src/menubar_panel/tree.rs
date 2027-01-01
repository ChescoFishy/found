//! Where one is in the panel, and the rows that makes: the folders someone put
//! there or one that was entered, with those opened in their place. Nothing
//! here reads a disk; `reading` brings what is in a folder.
use super::*;

/// What is known about a folder that is on show.
#[derive(Default)]
pub struct Listing {
    pub rows: Arc<Vec<Entry>>,
    /// Why it can't be read, as the engine numbers it.
    pub error: Option<i32>,
    /// It was read at least once, so having no rows means something.
    pub read: bool,
}
/// Two of the folders at the top can be one in the other. What is open in one
/// of them is not in the other.
type Spot = (PathBuf, PathBuf);
#[derive(Clone)]
pub enum Row {
    /// One of the folders that were put there, by its place in the list.
    Pin(PathBuf),
    Item {
        list: Arc<Vec<Entry>>,
        index: usize,
        depth: usize,
        /// The folder at the top that it is below.
        top: Arc<PathBuf>,
    },
    /// In place of what is in an open folder.
    Note {
        what: Note,
        depth: usize,
        dir: PathBuf,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Loading,
    Empty,
    Error(i32),
}
impl Row {
    pub fn path(&self) -> Option<&Path> {
        match self {
            Row::Pin(path) => Some(path),
            Row::Item { list, index, .. } => Some(&list[*index].path),
            Row::Note { .. } => None,
        }
    }
    pub fn entry(&self) -> Option<&Entry> {
        match self {
            Row::Item { list, index, .. } => Some(&list[*index]),
            _ => None,
        }
    }
    pub fn depth(&self) -> usize {
        match self {
            Row::Pin(_) => 0,
            Row::Item { depth, .. } | Row::Note { depth, .. } => *depth,
        }
    }
    /// Whether it can be opened in its place.
    pub fn is_folder(&self) -> bool {
        match self {
            Row::Pin(_) => true,
            _ => self.entry().is_some_and(Entry::is_folder),
        }
    }
    fn top_and_path(&self) -> Option<(&Path, &Path)> {
        let path = self.path()?;
        match self {
            Row::Item { top, .. } => Some((top.as_path(), path)),
            _ => Some((path, path)),
        }
    }
    fn spot(&self) -> Option<Spot> {
        let (top, path) = self.top_and_path()?;
        Some((top.to_owned(), path.to_owned()))
    }
}
/// A folder one was in before, and what the keyboard was on there.
struct Step {
    at: Option<PathBuf>,
    cursor: Option<Spot>,
}
#[derive(Default)]
pub struct Tree {
    pub pins: Vec<PathBuf>,
    /// The folder on show, or none for all that were put there.
    pub at: Option<PathBuf>,
    /// The panel of an icon for one folder begins there, and Back ends there.
    pub home: Option<PathBuf>,
    trail: Vec<Step>,
    /// Open paths grouped by their top-level folder so `is_open` allocates nothing.
    open: HashMap<PathBuf, HashSet<PathBuf>>,
    pub known: HashMap<PathBuf, Listing>,
    pub rows: Vec<Row>,
    /// Folders whose contents are on show, in display order (`at` first).
    shown: Vec<PathBuf>,
    pub cursor: Option<usize>,
    /// Where the keyboard was in a folder one came back to, until that is read.
    left: Option<Spot>,
    /// Goes up with every folder entered or left, for it to come from its side.
    pub arrival: u64,
    pub inward: bool,
}
impl Tree {
    pub fn new(pins: Vec<PathBuf>, home: Option<PathBuf>) -> Self {
        let mut tree = Self {
            pins,
            at: home.clone(),
            home,
            ..Default::default()
        };
        tree.lay();
        tree
    }
    pub fn is_open(&self, row: &Row) -> bool {
        if self.open.is_empty() {
            return false;
        }
        row.top_and_path()
            .is_some_and(|(top, path)| self.open.get(top).is_some_and(|set| set.contains(path)))
    }
    /// The folders whose contents are on show, the one that was entered first.
    pub fn shown(&self) -> &[PathBuf] {
        &self.shown
    }
    /// Put the rows together again. The keyboard stays on the same one.
    pub fn lay(&mut self) {
        let was = self.cursor;
        let spot = was.and_then(|i| self.rows.get(i)?.spot());
        let spot = spot.or_else(|| self.left.clone());
        let mut rows = vec![];
        let mut shown = vec![];
        match &self.at {
            Some(at) => {
                let top = Arc::new(at.clone());
                self.inside(at, &top, 0, &mut rows, &mut shown)
            }
            None => {
                for pin in &self.pins {
                    let row = Row::Pin(pin.clone());
                    let open = self.is_open(&row);
                    rows.push(row);
                    if open {
                        self.inside(pin, &Arc::new(pin.clone()), 1, &mut rows, &mut shown)
                    }
                }
            }
        }
        self.rows = rows;
        self.shown = shown;
        self.cursor = spot
            .and_then(|spot| self.find(&spot))
            // What took the place of one that is gone, or the last.
            .or_else(|| {
                let left = &self.rows[..self.rows.len().min(was? + 1)];
                left.iter().rposition(|r| r.path().is_some())
            });
        if self.cursor.is_some() {
            self.left = None
        }
    }
    fn find(&self, spot: &Spot) -> Option<usize> {
        let target = (spot.0.as_path(), spot.1.as_path());
        self.rows
            .iter()
            .position(|row| row.top_and_path() == Some(target))
    }
    fn inside(
        &self,
        dir: &Path,
        top: &Arc<PathBuf>,
        depth: usize,
        rows: &mut Vec<Row>,
        shown: &mut Vec<PathBuf>,
    ) {
        if !shown.iter().any(|p| p == dir) {
            shown.push(dir.to_owned());
        }
        let note = |what| Row::Note {
            what,
            depth,
            dir: dir.to_owned(),
        };
        let Some(known) = self.known.get(dir).filter(|k| k.read) else {
            return rows.push(note(Note::Loading));
        };
        if let Some(code) = known.error {
            return rows.push(note(Note::Error(code)));
        }
        if known.rows.is_empty() {
            return rows.push(note(Note::Empty));
        }
        let open_in_top = self.open.get(top.as_path());
        rows.reserve(known.rows.len());
        for index in 0..known.rows.len() {
            let entry = &known.rows[index];
            let open = open_in_top
                .is_some_and(|set| entry.is_folder() && set.contains(entry.path.as_path()));
            rows.push(Row::Item {
                list: known.rows.clone(),
                index,
                depth,
                top: top.clone(),
            });
            // A link can lead back to a folder around it.
            if open && depth < 40 {
                self.inside(&entry.path, top, depth + 1, rows, shown)
            }
        }
    }
    /// Open a folder in its place, or close it. What was open inside it is
    /// closed too. It says what has to be read for that.
    pub fn turn(&mut self, i: usize) -> Option<PathBuf> {
        let row = self.rows.get(i).filter(|r| r.is_folder())?;
        let spot = row.spot()?;
        let path = spot.1.clone();
        let opened = if let Some(set) = self.open.get_mut(&spot.0)
            && set.remove(&path)
        {
            set.retain(|p| !p.starts_with(&path));
            if set.is_empty() {
                self.open.remove(&spot.0);
            }
            false
        } else {
            self.open.entry(spot.0).or_default().insert(spot.1);
            true
        };
        self.lay();
        opened.then_some(path)
    }
    /// Go into a folder.
    pub fn enter(&mut self, dir: PathBuf) {
        if self.at.as_ref() == Some(&dir) {
            return;
        }
        let cursor = self.cursor.and_then(|i| self.rows.get(i)?.spot());
        self.trail.push(Step {
            at: self.at.take(),
            cursor,
        });
        self.at = Some(dir);
        (self.cursor, self.left) = (None, None);
        self.arrive(true)
    }
    pub fn can_go_back(&self) -> bool {
        !self.trail.is_empty() || self.at != self.home
    }
    /// Out of the folder again, to where one came from.
    pub fn back(&mut self) -> bool {
        if !self.can_go_back() {
            return false;
        }
        let from = self.at.take();
        let step = self.trail.pop();
        self.at = match &step {
            Some(step) => step.at.clone(),
            None => self.home.clone(),
        };
        // The folder one was in, if the keyboard was nowhere before.
        let came = from.map(|from| (self.at.clone().unwrap_or_else(|| from.clone()), from));
        self.left = step.and_then(|s| s.cursor).or(came);
        self.cursor = None;
        self.arrive(false);
        true
    }
    fn arrive(&mut self, inward: bool) {
        self.arrival += 1;
        self.inward = inward;
        self.lay()
    }
    /// The list in the settings changed.
    pub fn set_pins(&mut self, pins: Vec<PathBuf>) {
        if self.pins != pins {
            self.pins = pins;
            self.open
                .retain(|top, _| self.pins.contains(top) || self.at.as_ref() == Some(top));
            self.lay()
        }
    }
    /// Folders were moved or renamed, here or in a window.
    pub fn follow(&mut self, moves: &load::Moves) {
        let place = |p: &PathBuf| moves.place(p).unwrap_or_else(|| p.clone());
        let spot = |(a, b): &(PathBuf, PathBuf)| (place(a), place(b));
        let mut open: HashMap<PathBuf, HashSet<PathBuf>> = HashMap::with_capacity(self.open.len());
        for (top, paths) in &self.open {
            let entry = open.entry(place(top)).or_default();
            entry.extend(paths.iter().map(place));
        }
        self.open = open;
        for at in [&mut self.at, &mut self.home].into_iter().flatten() {
            *at = place(at)
        }
        for step in &mut self.trail {
            step.at = step.at.as_ref().map(place);
            step.cursor = step.cursor.as_ref().map(spot);
        }
        self.left = self.left.as_ref().map(spot);
        // The files in them are read again, by where they are now.
        self.known.retain(|p, _| moves.place(p).is_none());
        self.lay()
    }
    /// What was read of folders that are not on show is let go of.
    pub fn forget(&mut self) {
        let shown: HashSet<&Path> = self.shown.iter().map(PathBuf::as_path).collect();
        self.known.retain(|p, _| shown.contains(p.as_path()))
    }
    pub fn take(&mut self, dir: PathBuf, listing: Listing) {
        self.known.insert(dir, listing);
        self.lay()
    }

    /// Move the keyboard by so many rows. Notes are nothing to be on.
    pub fn step(&mut self, by: isize) {
        let n = self.rows.len() as isize;
        if n == 0 {
            return;
        }
        let from = match self.cursor {
            Some(i) => i as isize + by,
            None if by > 0 => 0,
            None => n - 1,
        };
        let way = by.signum();
        let from = from.clamp(0, n - 1);
        let ok = |i: &isize| self.rows[*i as usize].path().is_some();
        let on = std::iter::successors(Some(from), |i| Some(i + way))
            .take_while(|i| (0..n).contains(i))
            .find(ok);
        // At the end there may only be a note left: the last one before it.
        let back = || {
            std::iter::successors(Some(from), |i| Some(i - way))
                .take_while(|i| (0..n).contains(i))
                .find(ok)
        };
        if let Some(i) = on.or_else(back) {
            self.cursor = Some(i as usize)
        }
    }
    /// The folder that a row is in, if that has a row too.
    pub fn above(&self, i: usize) -> Option<usize> {
        let depth = self.rows.get(i)?.depth();
        let mut before = self.rows[..i].iter();
        before.rposition(|r| r.depth() < depth && r.path().is_some())
    }
    /// The next one whose name begins like this, from the keyboard on.
    pub fn named(&self, begin: &str, name: impl Fn(&Row) -> String) -> Option<usize> {
        let begin = begin.to_lowercase();
        let n = self.rows.len();
        let from = self.cursor.unwrap_or(0);
        // While more letters come the one it is on may still be right.
        let from = from + usize::from(begin.chars().count() == 1 && self.cursor.is_some());
        (0..n).map(|i| (from + i) % n).find(|i| {
            let row = &self.rows[*i];
            row.path().is_some() && name(row).to_lowercase().starts_with(&begin)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A folder for each test, with what is said in it.
    struct Place(PathBuf);
    impl Place {
        fn new(name: &str, files: &[&str]) -> Self {
            let id = std::process::id();
            let dir = std::env::temp_dir().join(format!("found-menubar-{name}-{id}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let dir = dir.canonicalize().unwrap();
            for file in files {
                let path = dir.join(file);
                if let Some(folder) = file.strip_suffix('/') {
                    std::fs::create_dir_all(dir.join(folder)).unwrap()
                } else {
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(path, "").unwrap()
                }
            }
            Self(dir)
        }
        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    /// What the panel does in the background, at once.
    fn read(tree: &mut Tree) {
        loop {
            let next = tree
                .shown()
                .iter()
                .find(|p| !tree.known.contains_key(*p))
                .cloned();
            let Some(dir) = next else { return };
            let listing = reading::read(
                &dir,
                Default::default(),
                settings::Options::default().order(),
                &Default::default(),
            );
            tree.take(dir, listing)
        }
    }
    fn told(tree: &Tree) -> Vec<String> {
        let rows = tree.rows.iter().map(|row| {
            let what = match row {
                Row::Note { what, .. } => format!("({what:?})"),
                row => name(row.path().unwrap()),
            };
            format!("{}{what}", "-".repeat(row.depth()))
        });
        rows.collect()
    }
    fn on(tree: &Tree) -> String {
        name(tree.rows[tree.cursor.unwrap()].path().unwrap())
    }

    #[::core::prelude::v1::test]
    fn folders_open_in_their_place() {
        let p = Place::new("open", &["a/in/deep.txt", "a/x.txt", "b/"]);
        let mut t = Tree::new(vec![p.at("a"), p.at("b")], None);
        assert_eq!(told(&t), ["a", "b"]);
        assert_eq!(t.turn(0), Some(p.at("a")), "it has to be read");
        assert_eq!(told(&t), ["a", "-(Loading)", "b"]);
        read(&mut t);
        assert_eq!(told(&t), ["a", "-in", "-x.txt", "b"]);
        t.turn(1);
        t.turn(3 + 1);
        read(&mut t);
        assert_eq!(
            told(&t),
            ["a", "-in", "--deep.txt", "-x.txt", "b", "-(Empty)"]
        );
        assert_eq!(t.turn(3), None, "a file does not open like that");
        // Closed and opened again, nothing in it is open.
        assert_eq!(t.turn(0), None);
        assert_eq!(told(&t), ["a", "b", "-(Empty)"]);
        t.turn(0);
        assert_eq!(told(&t), ["a", "-in", "-x.txt", "b", "-(Empty)"]);
    }
    #[::core::prelude::v1::test]
    fn one_in_the_other_opens_on_its_own() {
        let p = Place::new("nested", &["a/b/c.txt"]);
        let mut t = Tree::new(vec![p.at("a"), p.at("a/b")], None);
        t.turn(1);
        read(&mut t);
        t.turn(0);
        read(&mut t);
        assert_eq!(told(&t), ["a", "-b", "b", "-c.txt"]);
        t.turn(1);
        assert_eq!(told(&t), ["a", "-b", "--c.txt", "b", "-c.txt"]);
        t.turn(3);
        assert_eq!(told(&t), ["a", "-b", "--c.txt", "b"]);
    }
    #[::core::prelude::v1::test]
    fn in_and_back_out() {
        let p = Place::new("in", &["a/in/deep.txt", "a/x.txt", "b/y"]);
        let mut t = Tree::new(vec![p.at("a"), p.at("b")], None);
        assert!(!t.can_go_back() && !t.back());
        t.turn(0);
        read(&mut t);
        t.cursor = Some(1);
        t.enter(p.at("a/in"));
        read(&mut t);
        assert_eq!((told(&t), t.cursor), (vec!["deep.txt".to_owned()], None));
        assert!(t.inward);
        assert!(t.back() && !t.inward);
        // All is as it was left.
        assert_eq!(told(&t), ["a", "-in", "-x.txt", "b"]);
        assert_eq!(on(&t), "in");
        assert!(!t.can_go_back());
        // What is not on show is let go of, and is read again on the way back.
        t.enter(p.at("a"));
        read(&mut t);
        t.cursor = Some(0);
        t.enter(p.at("a/in"));
        t.forget();
        t.back();
        assert_eq!((told(&t), t.cursor), (vec!["(Loading)".to_owned()], None));
        read(&mut t);
        assert_eq!(on(&t), "in");
    }
    #[::core::prelude::v1::test]
    fn an_icon_for_one_folder_begins_and_ends_there() {
        let p = Place::new("own", &["a/in/deep.txt"]);
        let mut t = Tree::new(vec![p.at("a")], Some(p.at("a")));
        read(&mut t);
        assert_eq!(told(&t), ["in"]);
        assert!(!t.can_go_back());
        t.enter(p.at("a/in"));
        assert!(t.back() && !t.back());
        assert_eq!(t.at, Some(p.at("a")));
        assert_eq!(on(&t), "in");
    }
    #[::core::prelude::v1::test]
    fn the_keyboard_goes_over_what_is_nothing() {
        let p = Place::new("keys", &["a/", "b/c.txt"]);
        let mut t = Tree::new(vec![p.at("a"), p.at("b")], None);
        t.turn(0);
        read(&mut t);
        assert_eq!(told(&t), ["a", "-(Empty)", "b"]);
        t.step(1);
        assert_eq!(on(&t), "a");
        t.step(1);
        assert_eq!(on(&t), "b");
        t.step(1);
        assert_eq!(on(&t), "b", "it is the last one");
        t.step(-1);
        assert_eq!(on(&t), "a");
        t.step(-1);
        assert_eq!(on(&t), "a");
        t.turn(2);
        read(&mut t);
        t.step(isize::from(i16::MAX));
        assert_eq!(on(&t), "c.txt");
        assert_eq!(t.above(3), Some(2));
        assert_eq!(t.above(2), None);
        // Up from the end of a list that ends with a note.
        let mut t = Tree::new(vec![p.at("a")], None);
        t.turn(0);
        read(&mut t);
        t.step(-1);
        assert_eq!(on(&t), "a");
    }
    #[::core::prelude::v1::test]
    fn letters_find_a_name() {
        let p = Place::new("letters", &["a/Beta", "a/Bravo", "a/alpha", "a/brown"]);
        let mut t = Tree::new(vec![], Some(p.at("a")));
        read(&mut t);
        let find = |t: &Tree, s: &str| t.named(s, |r| name(r.path().unwrap()));
        t.cursor = find(&t, "b");
        assert_eq!(on(&t), "Beta");
        t.cursor = find(&t, "b");
        assert_eq!(on(&t), "Bravo", "the same letter goes on");
        t.cursor = find(&t, "br");
        assert_eq!(on(&t), "Bravo", "more letters stay");
        t.cursor = find(&t, "bro");
        assert_eq!(on(&t), "brown");
        assert_eq!(find(&t, "zz"), None);
        assert_eq!(find(&Tree::default(), "a"), None);
    }
    #[::core::prelude::v1::test]
    fn missing_and_moved_folders() {
        let p = Place::new("missing", &["a/x.txt", "a/y.txt", "b/z.txt"]);
        let mut t = Tree::new(vec![p.at("gone"), p.at("a")], None);
        t.turn(0);
        read(&mut t);
        assert_eq!(told(&t), ["gone", "-(Error(2))", "a"]);
        t.turn(0);
        t.turn(1);
        read(&mut t);
        t.cursor = Some(3);
        assert_eq!(on(&t), "y.txt");
        std::fs::rename(p.at("a"), p.at("c")).unwrap();
        t.follow(&load::Moves::new(&vec![(p.at("a"), p.at("c"))], vec![]));
        t.set_pins(vec![p.at("gone"), p.at("c")]);
        assert_eq!(told(&t), ["gone", "c", "-(Loading)"]);
        assert_eq!(on(&t), "c");
        read(&mut t);
        assert_eq!(told(&t), ["gone", "c", "-x.txt", "-y.txt"]);
        // A moved folder also updates the saved cursor on the trail back.
        t.cursor = Some(1);
        t.enter(p.at("c"));
        read(&mut t);
        std::fs::rename(p.at("c"), p.at("d")).unwrap();
        t.follow(&load::Moves::new(&vec![(p.at("c"), p.at("d"))], vec![]));
        t.set_pins(vec![p.at("gone"), p.at("d")]);
        assert_eq!(t.at, Some(p.at("d")));
        assert!(t.back());
        assert_eq!(on(&t), "d");
    }
    #[::core::prelude::v1::test]
    fn large_folder_shown_and_lay_stay_fast() {
        let dir = PathBuf::from("/bench/big");
        let rows: Vec<Entry> = (0..20_000)
            .map(|i| {
                let name = format!("file_{i:05}.txt");
                Entry::made(dir.join(&name), name, i % 10 == 0, Some(128))
            })
            .collect();
        let mut t = Tree::new(vec![dir.clone()], Some(dir.clone()));
        t.take(
            dir.clone(),
            Listing {
                rows: Arc::new(rows),
                error: None,
                read: true,
            },
        );
        assert_eq!(t.rows.len(), 20_000);
        assert_eq!(t.shown(), std::slice::from_ref(&dir));
        t.turn(0);
        let first = dir.join("file_00000.txt");
        assert_eq!(t.shown(), [dir.clone(), first.clone()]);
        t.take(
            first.clone(),
            Listing {
                rows: Arc::new(vec![]),
                error: None,
                read: true,
            },
        );
        assert_eq!(t.shown(), [dir, first]);
        t.lay();
        assert_eq!(t.rows.len(), 20_001);
    }
}
