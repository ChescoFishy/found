//! The list at the end of a zip, and the files it points to. Only what the list
//! says is believed; the copy in front of each file is just stepped over.
use super::{
    Stop, Trouble,
    tree::{Data, Item, Kind, NO_DATE, PATH, Tree},
};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
};

/// Where a file begins in the zip and how it is packed.
#[derive(Clone, Copy)]
pub struct Place {
    pub at: u64,
    packed: u64,
    crc: u32,
    method: u16,
}
const END: usize = 22;

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from(u32_at(b, at)) | u64::from(u32_at(b, at + 4)) << 32
}
/// Where the list is, and what has to be added to the places in it when
/// something was put in front of the zip, such as a program that unpacks it.
fn list(file: &mut (impl Read + Seek), len: u64) -> io::Result<(u64, u64, u64)> {
    // A note of up to 64 KB can follow the end.
    let from = len.saturating_sub(END as u64 + 0xFFFF);
    file.seek(SeekFrom::Start(from))?;
    let mut tail = vec![];
    file.take(len - from).read_to_end(&mut tail)?;
    let ends = |at: &usize| tail[*at..].starts_with(b"PK\x05\x06");
    let all = (0..(tail.len() + 1).saturating_sub(END)).rev().filter(ends);
    // The one whose note goes to the end, or the last one there is.
    let whole = |at: &usize| at + END + usize::from(u16_at(&tail, at + 20)) == tail.len();
    let at = all.clone().find(whole).or_else(|| all.clone().next());
    let at = at.ok_or(Trouble::Broken)?;
    let end = &tail[at..];
    let mut size = u64::from(u32_at(end, 12));
    let mut start = u64::from(u32_at(end, 16));
    let mut disks = u32::from(u16_at(end, 4)) | u32::from(u16_at(end, 6));
    let mut after = from + at as u64;
    // Larger ones have another end, and just before this one where that is.
    if at >= 20 && tail[at - 20..].starts_with(b"PK\x06\x07") {
        let place = u64_at(&tail, at - 20 + 8);
        file.seek(SeekFrom::Start(place))?;
        let mut large = [0; 56];
        file.read_exact(&mut large).map_err(super::broken)?;
        if !large.starts_with(b"PK\x06\x06") {
            return Err(Trouble::Broken.into());
        }
        disks = u32_at(&large, 16) | u32_at(&large, 20);
        (size, start) = (u64_at(&large, 40), u64_at(&large, 48));
        after = place
    }
    if disks != 0 && disks != 0xFFFF {
        return Err(Trouble::Unsupported.into());
    }
    let real = after.checked_sub(size).ok_or(Trouble::Broken)?;
    let shift = real.checked_sub(start).ok_or(Trouble::Broken)?;
    Ok((real, size, shift))
}
pub fn read(
    file: &mut (impl Read + Seek),
    len: u64,
    tree: &mut Tree,
    stop: &Stop,
) -> io::Result<()> {
    let (start, size, shift) = list(file, len)?;
    file.seek(SeekFrom::Start(start))?;
    let mut links = vec![];
    let mut dates = HashMap::new();
    let mut from = BufReader::with_capacity(64 << 10, (&mut *file).take(size));
    let mut left = size;
    let mut name = vec![];
    let mut extra = vec![];
    while left > 0 {
        stop.check()?;
        let mut head = [0; 46];
        from.read_exact(&mut head).map_err(super::broken)?;
        if !head.starts_with(b"PK\x01\x02") {
            return Err(Trouble::Broken.into());
        }
        let [names, extras, note] = [28, 30, 32].map(|at| usize::from(u16_at(&head, at)));
        left = left
            .checked_sub((46 + names + extras + note) as u64)
            .ok_or(Trouble::Broken)?;
        name.resize(names, 0);
        extra.resize(extras, 0);
        from.read_exact(&mut name).map_err(super::broken)?;
        from.read_exact(&mut extra).map_err(super::broken)?;
        io::copy(&mut (&mut from).take(note as u64), &mut io::sink())?;
        add(&head, &name, &extra, shift, tree, &mut links, &mut dates)?
    }
    drop(from);
    if !links.is_empty() {
        let mut reader = Reader::new(8 << 10, file);
        for id in links {
            stop.check()?;
            let node = &tree.nodes[id as usize];
            // A link says where it leads in its contents.
            let (Data::Zip(place), true) = (&node.data, node.size <= PATH as u64) else {
                continue;
            };
            let to = open(&mut reader, *place, node.size, stop).and_then(|mut from| {
                let mut to = vec![];
                from.read_to_end(&mut to)?;
                Ok(to)
            });
            match to {
                Ok(to) => tree.link(id, words(&to, true))?,
                Err(e) if super::is_stopped(&e) || e.raw_os_error().is_some() => return Err(e),
                Err(_) => tree.nodes[id as usize].data = Data::Bad(Trouble::Broken),
            }
            tree.nodes[id as usize].size = 0
        }
    }
    Ok(())
}
fn add(
    head: &[u8; 46],
    name: &[u8],
    extra: &[u8],
    shift: u64,
    tree: &mut Tree,
    links: &mut Vec<u32>,
    dates: &mut HashMap<(u16, u8), i64>,
) -> io::Result<()> {
    let flags = u16_at(head, 8);
    let host = head[5];
    let mode = u32_at(head, 38) >> 16;
    let mut packed = u64::from(u32_at(head, 20));
    let mut size = u64::from(u32_at(head, 24));
    let mut at = u64::from(u32_at(head, 42));
    let mut modified = None;
    let mut told = None;
    let mut rest = extra;
    while let [a, b, c, d, more @ ..] = rest {
        let len = usize::from(u16::from_le_bytes([*c, *d])).min(more.len());
        let (field, after) = more.split_at(len);
        match u16::from_le_bytes([*a, *b]) {
            // Only what did not fit in its place is here, in this order.
            1 => {
                let mut at_field = 0;
                for value in [&mut size, &mut packed, &mut at] {
                    if *value == 0xFFFF_FFFF && field.len() >= at_field + 8 {
                        *value = u64_at(field, at_field);
                        at_field += 8
                    }
                }
            }
            0x5455 if field.len() >= 5 && field[0] & 1 != 0 => {
                modified = Some(i64::from(u32_at(field, 1) as i32) * 1000)
            }
            // The name again in Unicode, if it is about this one.
            0x7075 if field.len() > 5 && u32_at(field, 1) == crc(name) => {
                told = std::str::from_utf8(&field[5..]).ok().map(str::to_owned)
            }
            _ => {}
        }
        rest = after
    }
    let modified = modified.unwrap_or_else(|| dos_date(u16_at(head, 14), u16_at(head, 12), dates));
    let mut name = told.unwrap_or_else(|| words(name, flags & 0x800 != 0));
    // Some programs for Windows write their own kind of slash.
    if matches!(host, 0 | 10 | 11) && !name.contains('/') && name.contains('\\') {
        name = name.replace('\\', "/")
    }
    let method = u16_at(head, 10);
    let locked = flags & 0x2041 != 0 || method == 99;
    let place = Place {
        at: at.saturating_add(shift),
        packed,
        crc: u32_at(head, 16),
        method,
    };
    let is_link = mode & 0o170_000 == 0o120_000;
    let folder = name.ends_with('/') || mode & 0o170_000 == 0o040_000;
    let id = tree.add(
        &name,
        Item {
            kind: if folder { Kind::Folder } else { Kind::File },
            size: if folder { 0 } else { size },
            modified,
            mode: mode & 0o7777,
            data: match method {
                _ if folder => Data::None,
                _ if locked => Data::Bad(Trouble::Encrypted),
                0 | 8 | 12 | 95 => Data::Zip(place),
                _ => Data::Bad(Trouble::Unsupported),
            },
        },
    )?;
    if is_link && !folder {
        links.extend(id)
    }
    Ok(())
}
/// A buffered zip file that tracks its position so nearby entries can advance
/// inside the buffer with `seek_relative` instead of issuing an `lseek` per entry.
pub struct Reader<R> {
    inner: BufReader<R>,
    pos: Option<u64>,
}
impl<R: Read + Seek> Reader<R> {
    pub fn from_start(capacity: usize, file: R) -> Self {
        Self {
            inner: BufReader::with_capacity(capacity, file),
            pos: Some(0),
        }
    }
    pub fn new(capacity: usize, file: R) -> Self {
        Self {
            inner: BufReader::with_capacity(capacity, file),
            pos: None,
        }
    }
    pub fn get_ref(&self) -> &R {
        self.inner.get_ref()
    }
    fn seek_to(&mut self, to: u64) -> io::Result<()> {
        if let Some(cur) = self.pos
            && let Ok(delta) = i64::try_from(to as i128 - cur as i128)
        {
            if delta == 0 {
                return Ok(());
            }
            self.pos = None;
            self.inner.seek_relative(delta)?;
            self.pos = Some(to);
            return Ok(());
        }
        self.pos = None;
        self.inner.seek(SeekFrom::Start(to))?;
        self.pos = Some(to);
        Ok(())
    }
    fn skip(&mut self, by: u64) -> io::Result<()> {
        if by == 0 {
            return Ok(());
        }
        if let Some(cur) = self.pos
            && let Some(to) = cur.checked_add(by)
        {
            return self.seek_to(to);
        }
        let delta = i64::try_from(by).map_err(|_| Trouble::Broken)?;
        self.pos = None;
        let at = self.inner.seek(SeekFrom::Current(delta))?;
        self.pos = Some(at);
        Ok(())
    }
}
impl<R: Read> Read for Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = match self.inner.read(buf) {
            Ok(n) => n,
            Err(e) => {
                self.pos = None;
                return Err(e);
            }
        };
        if let Some(cur) = &mut self.pos {
            *cur += n as u64;
        }
        Ok(n)
    }
}
impl<R: Read> BufRead for Reader<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.inner.fill_buf()
    }
    fn consume(&mut self, amt: usize) {
        self.inner.consume(amt);
        if let Some(cur) = &mut self.pos {
            *cur += amt as u64;
        }
    }
}
/// Checks cancellation on every buffered read so decompressing a large entry
/// stops promptly when nobody is waiting for it anymore.
struct StopBuf<R> {
    inner: R,
    stop: Stop,
}
impl<R: Read> Read for StopBuf<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stop.check()?;
        self.inner.read(buf)
    }
}
impl<R: BufRead> BufRead for StopBuf<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.stop.check()?;
        self.inner.fill_buf()
    }
    fn consume(&mut self, amt: usize) {
        self.inner.consume(amt)
    }
}
/// The bytes of one file, unpacked and compared with what the list says.
pub fn open<'a, R: Read + Seek>(
    file: &'a mut Reader<R>,
    place: Place,
    size: u64,
    stop: &Stop,
) -> io::Result<Box<dyn Read + 'a>> {
    stop.check()?;
    file.seek_to(place.at)?;
    let mut head = [0; 30];
    file.read_exact(&mut head).map_err(super::broken)?;
    if !head.starts_with(b"PK\x03\x04") {
        return Err(Trouble::Broken.into());
    }
    let skip = u64::from(u16_at(&head, 26)) + u64::from(u16_at(&head, 28));
    file.skip(skip)?;
    let packed = StopBuf {
        inner: file.take(place.packed),
        stop: stop.clone(),
    };
    let inner: Box<dyn Read + 'a> = match place.method {
        0 => Box::new(packed),
        8 => Box::new(flate2::bufread::DeflateDecoder::new(packed)),
        12 => Box::new(bzip2::bufread::BzDecoder::new(packed)),
        95 => Box::new(super::tar::xz(packed)),
        _ => return Err(Trouble::Unsupported.into()),
    };
    Ok(Box::new(Checked {
        inner,
        left: size,
        crc: flate2::Crc::new(),
        wanted: place.crc,
        done: false,
        stop: stop.clone(),
    }))
}
/// Gives exactly as much as was promised, and fails if there is less, more or
/// something else. A small file that says so and unpacks to a full disk is
/// stopped by this.
struct Checked<'a> {
    inner: Box<dyn Read + 'a>,
    left: u64,
    crc: flate2::Crc,
    wanted: u32,
    done: bool,
    stop: Stop,
}
impl Read for Checked<'_> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        self.stop.check()?;
        if self.done || to.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            self.done = true;
            let more = self.inner.read(&mut [0]).map_err(|e| {
                if self.stop.is_asked() {
                    Trouble::Stopped.into()
                } else {
                    super::broken(e)
                }
            })?;
            return if more > 0 || self.crc.sum() != self.wanted {
                Err(Trouble::Broken.into())
            } else {
                Ok(0)
            };
        }
        let most = to.len().min(self.left.min(usize::MAX as u64) as usize);
        let n = self.inner.read(&mut to[..most]).map_err(|e| {
            if self.stop.is_asked() {
                Trouble::Stopped.into()
            } else {
                super::broken(e)
            }
        })?;
        if n == 0 {
            return Err(Trouble::Broken.into());
        }
        self.crc.update(&to[..n]);
        self.left -= n as u64;
        Ok(n)
    }
}
fn crc(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    crc.sum()
}
/// Zips from before Unicode have the letters of the first PCs. Many write UTF-8
/// without saying so, which is never anything else by chance.
fn words(bytes: &[u8], unicode: bool) -> String {
    const HIGH: [char; 128] = [
        'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å',
        'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ',
        'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»',
        '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐',
        '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧',
        '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀',
        'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩',
        '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{A0}',
    ];
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) if unicode => String::from_utf8_lossy(bytes).into_owned(),
        Err(_) => bytes
            .iter()
            .map(|b| match *b {
                0..0x80 => char::from(*b),
                b => HIGH[usize::from(b) - 0x80],
            })
            .collect(),
    }
}
/// The date as MS-DOS wrote it: by the clock on the wall, every two seconds.
/// Caches `mktime` per `(date, hour)` to preserve local wall-clock DST rules
/// without calling into libc for every entry.
fn dos_date(date: u16, time: u16, cache: &mut HashMap<(u16, u8), i64>) -> i64 {
    let (day, month) = (date & 31, date >> 5 & 15);
    if !(1..=31).contains(&day) || !(1..=12).contains(&month) {
        return NO_DATE;
    }
    let hour = (time >> 11) as u8;
    let base = *cache.entry((date, hour)).or_insert_with(|| {
        // SAFETY: only numbers, and a structure of numbers is fine as zeros.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        tm.tm_year = i32::from(date >> 9) + 80;
        tm.tm_mon = i32::from(month) - 1;
        tm.tm_mday = i32::from(day);
        tm.tm_hour = i32::from(hour);
        tm.tm_isdst = -1;
        match unsafe { libc::mktime(&mut tm) } {
            -1 => NO_DATE,
            seconds => seconds,
        }
    });
    if base == NO_DATE {
        return NO_DATE;
    }
    let min = i64::from(time >> 5 & 63);
    let sec = i64::from(time & 31) * 2;
    (base + min * 60 + sec) * 1000
}
#[::core::prelude::v1::test]
fn old_names_have_the_letters_of_the_first_pcs() {
    assert_eq!(words(b"A\xA4o.txt", false), "Año.txt");
    assert_eq!(words(b"\xFF\x80", false), "\u{A0}Ç");
    assert_eq!(words("Año".as_bytes(), false), "Año");
    let mut cache = HashMap::new();
    assert_eq!(dos_date(0, 0, &mut cache), NO_DATE);
    // Same (date, hour) reuses the cached mktime base and offsets min/sec accurately.
    let d = 44u16 << 9 | 6 << 5 | 15; // 2024-06-15
    let t0 = 14u16 << 11; // 14:00:00
    let t1 = (14u16 << 11) | (23 << 5) | 17; // 14:23:34
    let m0 = dos_date(d, t0, &mut cache);
    let m1 = dos_date(d, t1, &mut cache);
    assert_ne!(m0, NO_DATE);
    assert_eq!(m1 - m0, (23 * 60 + 34) * 1000);
    assert_eq!(cache.len(), 1);
}
