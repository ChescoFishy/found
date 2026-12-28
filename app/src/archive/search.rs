//! Finding inside an archive: by the same words and filters as in a folder, but
//! over the list that was read already.
use super::*;
use found_core::{content, search::Query};

/// As many as the engine shows for a folder.
const MOST: usize = 10_000;

/// Streaming chunk size for multi-needle content search.
const PIECE: usize = 128 << 10;
/// Check this many leading bytes for NUL to reject binary files early.
const BINARY_CHECK: usize = 8 << 10;

/// Streams `reader` to check whether every needle appears in the file,
/// rejecting binary files on NUL byte in the first 8 KiB and stopping early
/// once all needles match or `stop` is asked.
fn matches_stream(
    mut reader: &mut dyn Read,
    needles: &[content::Needle],
    space: &mut Vec<u8>,
    matched: &mut Vec<bool>,
    stop: &Stop,
) -> bool {
    if let [needle] = needles {
        return needle.is_read(&mut reader, space, || stop.is_asked());
    }
    let kept = needles
        .iter()
        .map(content::Needle::len)
        .max()
        .unwrap_or(1)
        .saturating_sub(1);
    space.resize(PIECE + kept, 0);
    matched.clear();
    matched.resize(needles.len(), false);
    let mut remaining = needles.len();
    let mut filled = 0usize;
    let mut checked = 0usize;
    loop {
        if stop.is_asked() {
            return false;
        }
        let n = match reader.read(&mut space[filled..]) {
            Ok(0) => return false,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return false,
        };
        if checked < BINARY_CHECK {
            let check_end = n.min(BINARY_CHECK - checked);
            if space[filled..filled + check_end].contains(&0) {
                return false;
            }
            checked += check_end;
        }
        filled += n;
        let hay = &space[..filled];
        for (needle, hit) in needles.iter().zip(matched.iter_mut()) {
            if !*hit && needle.find(hay).is_some() {
                *hit = true;
                remaining -= 1;
                if remaining == 0 {
                    return true;
                }
            }
        }
        let keep = filled.min(kept);
        space.copy_within(filled - keep..filled, 0);
        filled = keep;
    }
}

/// Hands over what fits as it is found, until `found` has had enough.
pub fn search(
    root: &Path,
    text: &str,
    hidden: listing::Hidden,
    stop: &Stop,
    mut found: impl FnMut(Vec<Entry>) -> bool,
) -> io::Result<()> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let query = Query::parse(text, now);
    let gone = || io::Error::from_raw_os_error(libc::ENOENT);
    let spot = enter(find(root, stop)?.ok_or_else(gone)?, stop)?;
    let archive = &spot.archive;
    let top = archive.behind(spot.node).ok_or_else(gone)?;
    if query.is_empty() {
        return Ok(());
    }
    let mut hits = vec![];
    let mut folders = vec![(top, root.to_owned())];
    while let Some((id, folder)) = folders.pop() {
        stop.check()?;
        for id in &archive.node(id).inside {
            let node = archive.node(*id);
            if !hidden.shows(node.name.as_bytes(), is_node_hidden(node)) {
                continue;
            }
            let e = archive.entry(*id, folder.join(&*node.name));
            if node.is_folder() {
                folders.push((*id, e.path.clone()))
            }
            if query.matches(root, &e) {
                hits.push((*id, e))
            }
        }
    }
    if query.texts.is_empty() {
        hits.truncate(MOST);
        found(hits.into_iter().map(|(_, e)| e).collect());
        return Ok(());
    }
    // In the order they are in, so that a packed tar is gone through once
    // and zip entries advance sequentially through the buffered reader.
    hits.retain(|(id, _)| {
        let node = archive.node(*id);
        let read = matches!(node.data, Data::Zip(_) | Data::Tar(_));
        read && (1..=content::LARGEST).contains(&node.size)
    });
    if hits.is_empty() {
        return Ok(());
    }
    hits.sort_by_key(|(id, _)| match archive.node(*id).data {
        Data::Zip(place) => place.at,
        Data::Tar(place) => place.at,
        _ => 0,
    });
    let mut space = vec![];
    let mut matched = vec![];
    let mut zip_file = if archive.is_zip {
        Some(zip::Reader::from_start(128 << 10, archive.reopen()?))
    } else {
        None
    };
    let mut tar = if !archive.is_zip {
        Some(tar::Source::new(archive.reopen()?, stop)?)
    } else {
        None
    };
    let mut some = 0;
    for (id, e) in hits {
        stop.check()?;
        let node = archive.node(id);
        let has = match node.data {
            Data::Zip(place) => {
                let Some(reader) = zip_file.as_mut() else {
                    continue;
                };
                match zip::open(reader, place, node.size, stop) {
                    Ok(mut from) => {
                        matches_stream(&mut *from, &query.texts, &mut space, &mut matched, stop)
                    }
                    Err(e) if is_stopped(&e) => return Err(e),
                    Err(_) => continue,
                }
            }
            Data::Tar(place) => {
                let Some(tar) = tar.as_mut() else {
                    continue;
                };
                // Another name for the one before starts where that did.
                match tar.go(place.at) {
                    Ok(()) => match tar.file(place, node.size) {
                        Ok(mut from) => {
                            matches_stream(&mut *from, &query.texts, &mut space, &mut matched, stop)
                        }
                        Err(e) if is_stopped(&e) => return Err(e),
                        Err(_) => continue,
                    },
                    Err(e) if is_stopped(&e) => return Err(e),
                    Err(_) => continue,
                }
            }
            _ => continue,
        };
        if has {
            some += 1;
            if !found(vec![e]) || some >= MOST {
                break;
            }
        }
    }
    Ok(())
}
