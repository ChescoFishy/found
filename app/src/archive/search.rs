//! Finding inside an archive: by the same words and filters as in a folder, but
//! over the list that was read already.
use super::*;
use found_core::{content, search::Query};

/// As many as the engine shows for a folder.
const MOST: usize = 10_000;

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
            let e = archive.entry(*id, folder.join(&*node.name));
            if !hidden.shows(e.name.as_bytes(), e.is_hidden) {
                continue;
            }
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
    // In the order they are in, so that a packed tar is gone through once.
    hits.retain(|(id, _)| {
        let node = archive.node(*id);
        let read = matches!(node.data, Data::Zip(_) | Data::Tar(_));
        read && (1..=content::LARGEST).contains(&node.size)
    });
    hits.sort_by_key(|(id, _)| match archive.node(*id).data {
        Data::Zip(place) => place.at,
        Data::Tar(place) => place.at,
        _ => 0,
    });
    let mut space = vec![];
    let mut bytes = vec![];
    let mut tar = None;
    let mut some = 0;
    for (id, e) in hits {
        stop.check()?;
        let node = archive.node(id);
        bytes.clear();
        let read = match node.data {
            Data::Zip(place) => zip::open(&mut archive.reopen()?, place, node.size)
                .and_then(|mut from| from.read_to_end(&mut bytes)),
            Data::Tar(place) => {
                let tar = match &mut tar {
                    Some(tar) => tar,
                    None => tar.insert(tar::Source::new(archive.reopen()?, stop)?),
                };
                // Another name for the one before starts where that did.
                match tar.go(place.at) {
                    Ok(()) => tar
                        .file(place, node.size)
                        .and_then(|mut from| from.read_to_end(&mut bytes)),
                    Err(_) => continue,
                }
            }
            _ => continue,
        };
        if read.is_err() {
            continue;
        }
        let stopped = || stop.is_asked();
        let mut has =
            |text: &content::Needle| text.is_read(&mut bytes.as_slice(), &mut space, stopped);
        if query.texts.iter().all(&mut has) {
            some += 1;
            if !found(vec![e]) || some >= MOST {
                break;
            }
        }
    }
    Ok(())
}
