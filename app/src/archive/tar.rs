//! A tar is one file after the other with a page about each in front. Packed as
//! a whole, the way to a file leads through all those before it.
use super::{
    Stop, Trouble,
    tree::{Data, Item, Kind, NO_DATE, Tree},
};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
};

/// Where a file begins, once unpacked.
#[derive(Clone, Copy)]
pub struct Place {
    pub at: u64,
    /// What it takes in there, if its holes were left out, or else zero.
    holes: u64,
}
const PAGE: usize = 512;
/// Long names and other facts about a file.
const FACTS: u64 = 1 << 20;
/// Parts of a file with holes between them.
const PARTS: usize = 1 << 20;
/// How much memory xz may ask for. Its strongest setting takes 64 MB.
const XZ: u32 = 200 << 10;

pub fn xz<R: Read>(from: R) -> impl Read {
    lzma_rust2::XzReader::new_mem_limit(from, true, XZ)
}
enum From {
    Plain(BufReader<File>, u64),
    Packed(Box<dyn Read>),
}
/// The tar as it was before it was packed. It only goes forward.
pub struct Source {
    from: From,
    pos: u64,
    /// Where to give up. A few megabytes can unpack to more than any disk has.
    most: u64,
    /// Nothing in it is to be trusted if anything is wrong with it.
    whole: bool,
    stop: Stop,
}
impl Source {
    pub fn new(mut file: File, stop: &Stop) -> io::Result<Self> {
        let len = file.metadata()?.len();
        file.seek(SeekFrom::Start(0))?;
        let mut first = [0; 6];
        let n = file.read(&mut first)?;
        file.seek(SeekFrom::Start(0))?;
        let file = BufReader::with_capacity(128 << 10, file);
        let mut whole = false;
        let from = match &first[..n] {
            [0x1F, 0x8B, ..] => From::Packed(Box::new(flate2::bufread::MultiGzDecoder::new(file))),
            [b'B', b'Z', b'h', ..] => {
                From::Packed(Box::new(bzip2::bufread::MultiBzDecoder::new(file)))
            }
            [0xFD, b'7', b'z', b'X', b'Z', 0] => From::Packed(Box::new(xz(file))),
            super::rar::SIGN => {
                whole = true;
                From::Packed(Box::new(super::rar::open(file.into_inner(), stop)?))
            }
            _ => From::Plain(file, len),
        };
        let most = match from {
            From::Plain(..) => u64::MAX,
            From::Packed(_) => (4 << 30) + len.saturating_mul(200),
        };
        Ok(Self {
            from,
            pos: 0,
            most,
            whole,
            stop: stop.clone(),
        })
    }
    #[cfg(test)]
    pub fn limit(&mut self, most: u64) {
        self.most = most
    }
    /// As far as this byte, or an error if it ends before.
    pub fn go(&mut self, to: u64) -> io::Result<()> {
        let mut left = to.checked_sub(self.pos).ok_or(Trouble::Broken)?;
        if let From::Plain(file, len) = &mut self.from {
            if to > *len {
                return Err(Trouble::Broken.into());
            }
            file.seek_relative(left as i64)?;
            self.pos = to;
            return Ok(());
        }
        let mut space = [0; 32 << 10];
        while left > 0 {
            let most = left.min(space.len() as u64) as usize;
            match self.read(&mut space[..most])? {
                0 => return Err(Trouble::Broken.into()),
                n => left -= n as u64,
            }
        }
        Ok(())
    }
    /// The file that begins here, where `go` went before.
    pub fn file(&mut self, place: Place, size: u64) -> io::Result<Box<dyn Read + '_>> {
        Ok(if place.holes == 0 {
            Box::new(self.take(size))
        } else {
            Box::new(Holes::new(self.take(place.holes), size)?)
        })
    }
    fn is_note(&mut self, name: &str, size: u64) -> io::Result<bool> {
        let last = name.rsplit('/').next().unwrap_or_default();
        if !last.starts_with("._") || size < 26 {
            return Ok(false);
        }
        let mut first = [0; 4];
        match self.read_exact(&mut first) {
            Ok(()) => Ok(first == [0, 5, 0x16, 7]),
            // Cut right here, which is told by whoever goes on.
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
            Err(e) if super::trouble(&e) == Some(Trouble::Broken) => Ok(false),
            Err(e) => Err(e),
        }
    }
    /// The next page, or nothing if this is the end.
    fn page(&mut self) -> io::Result<Option<[u8; PAGE]>> {
        let mut page = [0; PAGE];
        let mut n = 0;
        while n < PAGE {
            match self.read(&mut page[n..])? {
                0 if n == 0 => return Ok(None),
                0 => return Err(Trouble::Broken.into()),
                more => n += more,
            }
        }
        Ok(Some(page))
    }
    fn facts(&mut self, size: u64) -> io::Result<Vec<u8>> {
        if size > FACTS {
            return Err(Trouble::Unsupported.into());
        }
        let mut facts = vec![];
        self.take(size).read_to_end(&mut facts)?;
        if (facts.len() as u64) < size {
            return Err(Trouble::Broken.into());
        }
        self.go(self.pos.next_multiple_of(PAGE as u64))?;
        Ok(facts)
    }
}
impl Read for Source {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        self.stop.check()?;
        if self.pos > self.most {
            return Err(Trouble::TooLarge.into());
        }
        let n = match &mut self.from {
            From::Plain(file, _) => file.read(to)?,
            From::Packed(from) => from.read(to).map_err(super::broken)?,
        };
        self.pos += n as u64;
        Ok(n)
    }
}
/// A file whose holes were left out, with them. This is how the tar of macOS
/// packs any file that has some. The parts that are there come one after the
/// other, behind a list of where each begins and how long it is.
struct Holes<R> {
    from: R,
    parts: std::vec::IntoIter<(u64, u64)>,
    /// Where the current part begins and ends.
    part: (u64, u64),
    at: u64,
    size: u64,
}
impl<R: Read> Holes<R> {
    fn new(mut from: R, size: u64) -> io::Result<Self> {
        let mut page = [0; PAGE];
        let mut next = PAGE;
        // Numbers in digits, each on a line of its own, first how many follow.
        let mut number = || {
            let mut n = None;
            loop {
                if next == PAGE {
                    from.read_exact(&mut page).map_err(|_| Trouble::Broken)?;
                    next = 0
                }
                let byte = page[next];
                next += 1;
                match (byte, n) {
                    (b'\n', Some(n)) => return Ok::<u64, Trouble>(n),
                    (b'0'..=b'9', _) => {
                        let more = n.unwrap_or(0u64).checked_mul(10);
                        let more = more.and_then(|n| n.checked_add(u64::from(byte - b'0')));
                        n = Some(more.ok_or(Trouble::Broken)?)
                    }
                    _ => return Err(Trouble::Broken),
                }
            }
        };
        let count = number()?;
        if count > PARTS as u64 {
            return Err(Trouble::Unsupported.into());
        }
        let mut parts = vec![];
        let mut last = 0;
        for _ in 0..count {
            let (from, len) = (number()?, number()?);
            let to = from.checked_add(len).filter(|to| *to <= size);
            let to = to.filter(|_| from >= last).ok_or(Trouble::Broken)?;
            parts.push((from, to));
            last = to
        }
        Ok(Self {
            from,
            parts: parts.into_iter(),
            part: (0, 0),
            at: 0,
            size,
        })
    }
}
impl<R: Read> Read for Holes<R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        while self.at >= self.part.1
            && let Some(next) = self.parts.next()
        {
            self.part = next
        }
        let (from, end) = self.part;
        let is_hole = self.at < from || self.at >= end;
        let until = if self.at < from {
            from
        } else if is_hole {
            self.size
        } else {
            end
        };
        let most = (until - self.at).min(to.len() as u64) as usize;
        let to = &mut to[..most];
        let n = if is_hole {
            to.fill(0);
            most
        } else {
            self.from.read(to)?
        };
        if n == 0 && most > 0 {
            return Err(Trouble::Broken.into());
        }
        self.at += n as u64;
        Ok(n)
    }
}
/// What pages before a file say about it, in the place of its own.
#[derive(Default)]
struct Facts {
    name: Option<String>,
    link: Option<String>,
    size: Option<u64>,
    modified: Option<i64>,
    /// Its holes were left out, and then its name and size are not the real ones.
    sparse: bool,
    /// In the one way of telling where they are that is understood here.
    mapped: bool,
    real_name: Option<String>,
    real_size: Option<u64>,
}
pub fn read(file: File, tree: &mut Tree, stop: &Stop) -> io::Result<()> {
    let mut from = Source::new(file, stop)?;
    let mut some = false;
    let mut facts = Facts::default();
    loop {
        match next(&mut from, tree, &mut facts, some) {
            Ok(true) => some = true,
            Ok(false) => {
                if from.whole && tree.cut {
                    // The reason comes after what is there.
                    io::copy(&mut from, &mut io::sink())?;
                    return Err(Trouble::Broken.into());
                }
                // What a packed one is checked by comes at its very end.
                if let From::Packed(_) = from.from
                    && !tree.cut
                    && let Err(e) = io::copy(&mut from, &mut io::sink())
                {
                    if from.whole || super::trouble(&e) != Some(Trouble::Broken) {
                        return Err(e);
                    }
                    tree.cut = true
                }
                return Ok(());
            }
            // Whatever came before the damage is still worth having.
            Err(e) if some && !from.whole && super::trouble(&e) == Some(Trouble::Broken) => {
                tree.cut = true;
                return Ok(());
            }
            Err(e) => return Err(e),
        }
    }
}
/// Goes through one item. Says whether there may be more.
fn next(from: &mut Source, tree: &mut Tree, facts: &mut Facts, some: bool) -> io::Result<bool> {
    let Some(page) = from.page()? else {
        // Two empty pages should end it, but not every program writes them.
        return if some {
            Ok(false)
        } else {
            Err(Trouble::Broken.into())
        };
    };
    if page.iter().all(|b| *b == 0) {
        return Ok(false);
    }
    if !adds_up(&page) {
        return Err(Trouble::Broken.into());
    }
    let size = number(&page[124..136]).ok_or(Trouble::Broken)?;
    let kind = page[156];
    match kind {
        b'x' => {
            let all = from.facts(size)?;
            learn(&all, facts);
            return Ok(true);
        }
        b'L' | b'K' => {
            let all = from.facts(size)?;
            let text = words(until_zero(&all));
            if kind == b'L' {
                facts.name = Some(text)
            } else {
                facts.link = Some(text)
            }
            return Ok(true);
        }
        // About all of them, and about a volume.
        b'g' | b'V' | b'M' => {
            from.go(from.pos + size.next_multiple_of(PAGE as u64))?;
            return Ok(true);
        }
        _ => {}
    }
    let facts = std::mem::take(facts);
    let size = facts.size.unwrap_or(size);
    let name = facts.real_name.or(facts.name).unwrap_or_else(|| {
        let name = words(until_zero(&page[..100]));
        let above = words(until_zero(&page[345..500]));
        if &page[257..263] == b"ustar\0" && !above.is_empty() {
            format!("{above}/{name}")
        } else {
            name
        }
    });
    let link = facts
        .link
        .unwrap_or_else(|| words(until_zero(&page[157..257])));
    let seconds = number(&page[136..148]).map(|n| (n as i64).saturating_mul(1000));
    let modified = facts.modified.or(seconds).unwrap_or(NO_DATE);
    let mode = number(&page[100..108]).unwrap_or(0) as u32 & 0o7777;
    let item = |kind, size, data| Item {
        kind,
        size,
        modified,
        mode,
        data,
    };
    if kind == b'S' {
        // More pages about the holes come before the file itself.
        let mut more = page[482] != 0;
        while more {
            more = from.page()?.ok_or(Trouble::Broken)?[504] != 0
        }
    }
    let at = from.pos;
    let mut skip = size;
    match kind {
        b'S' => {
            let whole = number(&page[483..495]).unwrap_or(size);
            let bad = Data::Bad(Trouble::Unsupported);
            tree.add(&name, item(Kind::File, whole, bad))?;
        }
        b'5' => {
            tree.add(&name, item(Kind::Folder, 0, Data::None))?;
        }
        0 if name.ends_with('/') => {
            tree.add(&name, item(Kind::Folder, 0, Data::None))?;
        }
        b'2' => {
            skip = 0;
            tree.add(&name, item(Kind::Link(link.into()), 0, Data::None))?;
        }
        b'1' => {
            // Another name for a file that came before. Some repeat the size of
            // that one without its bytes.
            skip = 0;
            let of = tree.at(&link).map(|id| &tree.nodes[id as usize]);
            let same = match of.map(|node| (&node.kind, &node.data, node.size)) {
                Some((Kind::File, Data::Tar(place), size)) => {
                    item(Kind::File, size, Data::Tar(*place))
                }
                Some((Kind::File, Data::Bad(why), size)) => item(Kind::File, size, Data::Bad(*why)),
                Some((Kind::Link(to), ..)) => item(Kind::Link(to.clone()), 0, Data::None),
                // Nothing in here, so perhaps something of yours.
                _ => item(Kind::File, 0, Data::Bad(Trouble::Outside)),
            };
            tree.add(&name, same)?;
        }
        0 | b'0' | b'7' => {
            let whole = facts.real_size.unwrap_or(size);
            let data = if !facts.sparse {
                Data::Tar(Place { at, holes: 0 })
            } else if facts.mapped && size > 0 {
                Data::Tar(Place { at, holes: size })
            } else {
                Data::Bad(Trouble::Unsupported)
            };
            // The tar of macOS puts what only a Mac knows about a file in another
            // one in front of it. It takes them for one, and so does this.
            let id = if from.is_note(&name, size)? {
                None
            } else {
                tree.add(&name, item(Kind::File, whole, data))?
            };
            if let Err(e) = from.go(at.checked_add(size).ok_or(Trouble::Broken)?) {
                if super::trouble(&e) != Some(Trouble::Broken) {
                    return Err(e);
                }
                // This is where it was cut.
                if let Some(id) = id {
                    tree.nodes[id as usize].data = Data::Bad(Trouble::Broken)
                }
                tree.cut = true;
                return Ok(false);
            }
        }
        // Devices and pipes, which no one wants out of an archive.
        b'3' | b'4' | b'6' => tree.leave_out(&name, Trouble::Unsupported),
        _ => {}
    }
    let end = at.checked_add(skip).ok_or(Trouble::Broken)?;
    from.go(end
        .checked_next_multiple_of(PAGE as u64)
        .ok_or(Trouble::Broken)?)?;
    Ok(true)
}
/// The page has the sum of its bytes in it, with spaces where that is.
fn adds_up(page: &[u8; PAGE]) -> bool {
    let bytes = || {
        let blank = |(i, b): (usize, &u8)| if (148..156).contains(&i) { b' ' } else { *b };
        page.iter().enumerate().map(blank)
    };
    let Some(sum) = number(&page[148..156]) else {
        return false;
    };
    // Some old programs took bytes for numbers with a sign.
    bytes().map(u64::from).sum::<u64>() == sum
        || bytes().map(|b| i64::from(b as i8)).sum::<i64>() == sum as i64
}
/// In digits up to seven, or as plain bytes when it is too large for that.
fn number(field: &[u8]) -> Option<u64> {
    if field[0] & 0x80 != 0 {
        // Below zero no size is, and no date worth showing.
        if field[0] & 0x40 != 0 {
            return None;
        }
        let first = u64::from(field[0] & 0x3F);
        return field[1..].iter().try_fold(first, |n, b| {
            Some(n.checked_mul(256)? + u64::from(*b)).filter(|n| *n < 1 << 62)
        });
    }
    let text = std::str::from_utf8(until_zero(field)).ok()?.trim();
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok().filter(|n| *n < 1 << 62)
}
fn until_zero(bytes: &[u8]) -> &[u8] {
    bytes.split(|b| *b == 0).next().unwrap_or_default()
}
/// Names have no alphabet of their own. What isn't UTF-8 is most often Latin.
fn words(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    }
}
/// Lines such as "25 path=somewhere/else", each beginning with its own length.
fn learn(mut all: &[u8], facts: &mut Facts) {
    while let Some(space) = all.iter().position(|b| *b == b' ') {
        let len = std::str::from_utf8(&all[..space]).ok();
        let Some(len) = len.and_then(|n| n.parse::<usize>().ok()) else {
            return;
        };
        if len <= space + 1 || len > all.len() {
            return;
        }
        let line = &all[space + 1..len];
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        all = &all[len..];
        let Some(is) = line.iter().position(|b| *b == b'=') else {
            continue;
        };
        let (key, value) = (&line[..is], &line[is + 1..]);
        let text = || words(value);
        match key {
            b"path" => facts.name = Some(text()),
            b"linkpath" => facts.link = Some(text()),
            b"size" => facts.size = text().parse().ok().filter(|n| *n < 1 << 62),
            b"mtime" => {
                let seconds = text().parse::<f64>().ok().filter(|s| s.is_finite());
                facts.modified = seconds.map(|s| (s * 1000.) as i64)
            }
            key if key.starts_with(b"GNU.sparse.") => {
                facts.sparse = true;
                match &key[11..] {
                    b"major" => facts.mapped = value == b"1",
                    b"name" => facts.real_name = Some(text()),
                    b"realsize" | b"size" => {
                        facts.real_size = text().parse().ok().filter(|n| *n < 1 << 62)
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
