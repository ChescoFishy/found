//! The list at the end of a zip, and the files it points to. Only what the list
//! says is believed; the copy in front of each file is just stepped over.
use super::{
    Stop, Trouble,
    tree::{Data, Item, Kind, NO_DATE, Tree},
};
use std::io::{self, BufReader, Read, Seek, SeekFrom};

/// Where a file begins in the zip and how it is packed.
#[derive(Clone, Copy)]
pub struct Place {
    pub at: u64,
    packed: u64,
    crc: u32,
    method: u16,
}
const END: usize = 22;
/// A link says where it leads in its contents. A path is not longer than this.
const PATH: u64 = 4096;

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
        add(&head, &name, &extra, shift, tree, &mut links)?
    }
    drop(from);
    for id in links {
        stop.check()?;
        let node = &tree.nodes[id as usize];
        let (Data::Zip(place), true) = (&node.data, node.size <= PATH) else {
            continue;
        };
        let to = open(file, *place, node.size).and_then(|mut from| {
            let mut to = vec![];
            from.read_to_end(&mut to)?;
            Ok(to)
        });
        let node = &mut tree.nodes[id as usize];
        match to {
            Ok(to) => {
                node.kind = Kind::Link(words(&to, true).into());
                node.data = Data::None
            }
            Err(e) if e.raw_os_error().is_some() => return Err(e),
            Err(_) => node.data = Data::Bad(Trouble::Broken),
        }
        node.size = 0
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
) -> io::Result<()> {
    let flags = u16_at(head, 8);
    let host = head[5];
    let mode = u32_at(head, 38) >> 16;
    let mut packed = u64::from(u32_at(head, 20));
    let mut size = u64::from(u32_at(head, 24));
    let mut at = u64::from(u32_at(head, 42));
    let mut modified = dos_date(u16_at(head, 14), u16_at(head, 12));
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
                modified = i64::from(u32_at(field, 1) as i32) * 1000
            }
            // The name again in Unicode, if it is about this one.
            0x7075 if field.len() > 5 && u32_at(field, 1) == crc(name) => {
                told = std::str::from_utf8(&field[5..]).ok().map(str::to_owned)
            }
            _ => {}
        }
        rest = after
    }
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
/// The bytes of one file, unpacked and compared with what the list says.
pub fn open<'a>(
    file: &'a mut (impl Read + Seek),
    place: Place,
    size: u64,
) -> io::Result<Box<dyn Read + 'a>> {
    file.seek(SeekFrom::Start(place.at))?;
    let mut head = [0; 30];
    file.read_exact(&mut head).map_err(super::broken)?;
    if !head.starts_with(b"PK\x03\x04") {
        return Err(Trouble::Broken.into());
    }
    let skip = i64::from(u16_at(&head, 26)) + i64::from(u16_at(&head, 28));
    file.seek(SeekFrom::Current(skip))?;
    let packed = file.take(place.packed);
    let inner: Box<dyn Read + 'a> = match place.method {
        0 => Box::new(packed),
        8 => Box::new(flate2::read::DeflateDecoder::new(packed)),
        12 => Box::new(bzip2::read::BzDecoder::new(packed)),
        95 => Box::new(super::tar::xz(BufReader::new(packed))),
        _ => return Err(Trouble::Unsupported.into()),
    };
    Ok(Box::new(Checked {
        inner,
        left: size,
        crc: flate2::Crc::new(),
        wanted: place.crc,
        done: false,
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
}
impl Read for Checked<'_> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.done || to.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            self.done = true;
            let more = self.inner.read(&mut [0]).map_err(super::broken)?;
            return if more > 0 || self.crc.sum() != self.wanted {
                Err(Trouble::Broken.into())
            } else {
                Ok(0)
            };
        }
        let most = to.len().min(self.left.min(usize::MAX as u64) as usize);
        let n = self.inner.read(&mut to[..most]).map_err(super::broken)?;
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
    const HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{A0}";
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) if unicode => String::from_utf8_lossy(bytes).into_owned(),
        Err(_) => {
            let high: Vec<char> = HIGH.chars().collect();
            let letter = |b: &u8| match b {
                0..0x80 => char::from(*b),
                _ => high[usize::from(*b) - 0x80],
            };
            bytes.iter().map(letter).collect()
        }
    }
}
/// The date as MS-DOS wrote it: by the clock on the wall, every two seconds.
fn dos_date(date: u16, time: u16) -> i64 {
    let (day, month) = (date & 31, date >> 5 & 15);
    if !(1..=31).contains(&day) || !(1..=12).contains(&month) {
        return NO_DATE;
    }
    // SAFETY: only numbers, and a structure of numbers is fine as zeros.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = i32::from(date >> 9) + 80;
    tm.tm_mon = i32::from(month) - 1;
    tm.tm_mday = i32::from(day);
    tm.tm_hour = i32::from(time >> 11);
    tm.tm_min = i32::from(time >> 5 & 63);
    tm.tm_sec = i32::from(time & 31) * 2;
    tm.tm_isdst = -1;
    match unsafe { libc::mktime(&mut tm) } {
        -1 => NO_DATE,
        seconds => seconds * 1000,
    }
}
#[::core::prelude::v1::test]
fn old_names_have_the_letters_of_the_first_pcs() {
    assert_eq!(words(b"A\xA4o.txt", false), "Año.txt");
    assert_eq!(words(b"\xFF\x80", false), "\u{A0}Ç");
    assert_eq!(words("Año".as_bytes(), false), "Año");
    assert_eq!(dos_date(0, 0), NO_DATE);
}
