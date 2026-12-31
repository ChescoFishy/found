//! RAR has an owner, and what reads it may not be part of something free. macOS
//! itself can: its `bsdtar` turns one into a tar, which is read like any other
//! that was packed as a whole. Found makes none.
use super::{Stop, Trouble};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    process::{Child, ChildStdout, Command, Stdio},
    thread::JoinHandle,
};

pub const SIGN: &[u8] = b"Rar!\x1A\x07";
/// Goes from page to page of the archive without unpacking anything. What keeps
/// it from being read right has to be found here: of one that is cut, or in
/// several parts, bsdtar makes files with zeros in them and does not tell.
fn check(from: &mut (impl Read + Seek), len: u64, stop: &Stop) -> io::Result<()> {
    let mut sign = [0; SIGN.len() + 1];
    from.read_exact(&mut sign)?;
    let is_new = sign[SIGN.len()] == 1;
    if is_new {
        from.read_exact(&mut [0])?;
    }
    let mut at = from.stream_position()?;
    loop {
        stop.check()?;
        if at == len && !is_new {
            // Old ones need not say that they end.
            return Ok(());
        }
        let page = if is_new { new_page } else { old_page }(from)?;
        if page.ends {
            return Ok(());
        }
        at = from.stream_position()?.saturating_add(page.data);
        if at > len {
            return Err(Trouble::Broken.into());
        }
        from.seek(SeekFrom::Start(at))?;
    }
}
struct Page {
    /// The bytes that come after it.
    data: u64,
    ends: bool,
}
fn old_page(from: &mut impl Read) -> io::Result<Page> {
    let mut head = [0; 7];
    from.read_exact(&mut head)?;
    let two = |at: usize| u16::from_le_bytes([head[at], head[at + 1]]);
    let (kind, flags, size) = (head[2], two(3), two(5));
    let mut rest = vec![0; usize::from(size).checked_sub(7).ok_or(Trouble::Broken)?];
    from.read_exact(&mut rest)?;
    let four = |at: usize| {
        let bytes = rest.get(at..at + 4).ok_or(Trouble::Broken)?;
        Ok::<_, Trouble>(u64::from(u32::from_le_bytes(
            bytes.try_into().unwrap_or_default(),
        )))
    };
    let is_file = kind == 0x74;
    match kind {
        0x73 if flags & 0x80 != 0 => return Err(Trouble::Encrypted.into()),
        0x74 if flags & 4 != 0 => return Err(Trouble::Encrypted.into()),
        // One of several, begun in another one, or going on in the next.
        0x73 | 0x7B if flags & 1 != 0 => return Err(Trouble::Unsupported.into()),
        0x74 if flags & 3 != 0 => return Err(Trouble::Unsupported.into()),
        _ => {}
    }
    let mut data = 0;
    if is_file || flags & 0x8000 != 0 {
        data = four(0)?
    }
    if is_file && flags & 0x100 != 0 {
        data += four(25)? << 32
    }
    Ok(Page {
        data,
        ends: kind == 0x7B,
    })
}
fn new_page(from: &mut impl Read) -> io::Result<Page> {
    from.read_exact(&mut [0; 4])?;
    let size = number(from)?;
    // No page is larger than this.
    if size > 2 << 20 {
        return Err(Trouble::Broken.into());
    }
    let mut page = vec![0; size as usize];
    from.read_exact(&mut page)?;
    let whole = &page[..];
    let page = &mut &page[..];
    let (kind, flags) = (number(page)?, number(page)?);
    let more = if flags & 1 != 0 { number(page)? } else { 0 };
    let data = if flags & 2 != 0 { number(page)? } else { 0 };
    // What else there is to say about a file is at the end, one after another.
    let from = whole
        .len()
        .checked_sub(more as usize)
        .ok_or(Trouble::Broken)?;
    let mut more = &whole[from..];
    while kind == 2 && !more.is_empty() {
        let size = number(&mut more)? as usize;
        let (mut one, rest) = more.split_at_checked(size).ok_or(Trouble::Broken)?;
        if number(&mut one)? == 1 {
            return Err(Trouble::Encrypted.into());
        }
        more = rest
    }
    match kind {
        4 => return Err(Trouble::Encrypted.into()),
        _ if flags & 0x18 != 0 => return Err(Trouble::Unsupported.into()),
        1 | 5 if number(page)? & 1 != 0 => return Err(Trouble::Unsupported.into()),
        _ => {}
    }
    Ok(Page {
        data,
        ends: kind == 5,
    })
}
/// Seven bits in each byte, and one that says whether more come.
fn number(from: &mut impl Read) -> io::Result<u64> {
    let mut n = 0;
    for i in 0..9 {
        let mut byte = [0];
        from.read_exact(&mut byte)?;
        n |= u64::from(byte[0] & 0x7F) << (7 * i);
        if byte[0] & 0x80 == 0 {
            return Ok(n);
        }
    }
    Err(Trouble::Broken.into())
}
/// The archive as a tar. Whatever is wrong with it is told at the end, so it is
/// only good if it was read until there once.
pub struct Rar {
    child: Child,
    from: ChildStdout,
    says: Option<JoinHandle<String>>,
    done: bool,
}
pub fn open(mut file: File, stop: &Stop) -> io::Result<Rar> {
    let len = file.metadata()?.len();
    let mut from = BufReader::new(&mut file);
    check(&mut from, len, stop).map_err(super::broken)?;
    file.seek(SeekFrom::Start(0))?;
    let mut child = Command::new("/usr/bin/bsdtar")
        .args(["-cf", "-", "--format", "pax", "@-"])
        // Names come out as they are, and without notes about files on this Mac.
        .env("LC_ALL", "en_US.UTF-8")
        .env("COPYFILE_DISABLE", "1")
        .current_dir("/")
        .stdin(file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let from = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let says = child.stderr.take().map(|mut from| {
        std::thread::spawn(move || {
            let mut text = vec![];
            let _ = from.by_ref().take(4096).read_to_end(&mut text);
            let _ = io::copy(&mut from, &mut io::sink());
            String::from_utf8_lossy(&text).into_owned()
        })
    });
    Ok(Rar {
        child,
        from,
        says,
        done: false,
    })
}
impl Read for Rar {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(to)?;
        if n > 0 || to.is_empty() || self.done {
            return Ok(n);
        }
        let went_well = self.child.wait()?.success();
        let says = self.says.take().and_then(|says| says.join().ok());
        if went_well {
            self.done = true;
            return Ok(0);
        }
        let locked = says.is_some_and(|says| says.contains("ncrypt"));
        let why = if locked {
            Trouble::Encrypted
        } else {
            Trouble::Broken
        };
        Err(why.into())
    }
}
impl Drop for Rar {
    fn drop(&mut self) {
        // Whoever wanted one file of it does not wait for the rest.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn why(archive: &[&[u8]]) -> Option<Trouble> {
        let bytes = archive.concat();
        let mut from = io::Cursor::new(&bytes);
        let found = check(&mut from, bytes.len() as u64, &Stop::default());
        found
            .map_err(super::super::broken)
            .err()
            .map(|e| super::super::trouble(&e).unwrap())
    }
    #[test]
    fn an_old_one_that_is_not_whole_is_seen_before_it_is_read() {
        let page = |kind: u8, flags: u16, rest: &[u8]| {
            let size = (7 + rest.len() as u16).to_le_bytes();
            [&[0, 0, kind][..], &flags.to_le_bytes(), &size, rest].concat()
        };
        let main = |flags| page(0x73, flags, &[0; 6]);
        let mut about = [0; 25];
        about[0] = 5;
        let file = |flags: u16| page(0x74, 0x8000 | flags, &about);
        let sign = [SIGN, &[0]].concat();
        assert_eq!(why(&[&sign, &main(0), &file(0), b"12345"]), None);
        assert_eq!(
            why(&[&sign, &main(0), &file(0), b"12345", &page(0x7B, 0, &[])]),
            None
        );
        let cut = why(&[&sign, &main(0), &file(0), b"1234"]);
        assert_eq!(cut, Some(Trouble::Broken));
        assert_eq!(why(&[&sign, &main(1)]), Some(Trouble::Unsupported));
        let goes_on = why(&[&sign, &main(0), &file(2), b"12345"]);
        assert_eq!(goes_on, Some(Trouble::Unsupported));
        assert_eq!(why(&[&sign, &main(0x80)]), Some(Trouble::Encrypted));
        assert_eq!(
            why(&[&sign, &main(0), &file(4), b"12345"]),
            Some(Trouble::Encrypted)
        );
        // A page that says it is shorter than any would never end.
        assert_eq!(why(&[&sign, &[0; 7]]), Some(Trouble::Broken));
    }
    #[test]
    fn so_is_a_new_one() {
        let sign = [SIGN, &[1, 0]].concat();
        let page = |rest: &[u8]| [&[0, 0, 0, 0, rest.len() as u8], rest].concat();
        let (main, end) = (page(&[1, 0, 0]), page(&[5, 0, 0]));
        let file = page(&[2, 2, 0x85, 0]);
        assert_eq!(why(&[&sign, &main, &file, b"12345", &end]), None);
        assert_eq!(why(&[&sign, &main, &file, b"12345"]), Some(Trouble::Broken));
        assert_eq!(why(&[&sign, &main, &file, b"123"]), Some(Trouble::Broken));
        assert_eq!(why(&[&sign, &page(&[1, 0, 1])]), Some(Trouble::Unsupported));
        assert_eq!(
            why(&[&sign, &main, &page(&[5, 0, 1])]),
            Some(Trouble::Unsupported)
        );
        assert_eq!(why(&[&sign, &page(&[4, 0])]), Some(Trouble::Encrypted));
        // A file with a time, and one with a password too.
        let timed = page(&[2, 3, 3, 5, 0, 2, 3, 0]);
        assert_eq!(why(&[&sign, &main, &timed, b"12345", &end]), None);
        let locked = page(&[2, 3, 6, 5, 0, 2, 3, 0, 2, 1, 0]);
        let locked = why(&[&sign, &main, &locked, b"12345", &end]);
        assert_eq!(locked, Some(Trouble::Encrypted));
    }
}
