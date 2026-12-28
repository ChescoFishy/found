//! How many items a folder has, where a file has its size. Asked only for the
//! folders on screen, once per version of each.
use super::*;

/// More than this nobody compares, and counting on would take a while.
const MOST: usize = 10_000;

pub struct Count {
    changed: i64,
    hidden: listing::Hidden,
    items: Option<usize>,
}
pub fn count(path: &Path, hidden: listing::Hidden) -> Option<usize> {
    // Looking into some folders makes macOS ask, and others are far away. A
    // number is not worth either.
    if archive::is_within(path) {
        // Its list was read already, or this folder would not be on show.
        return archive::count(path, hidden);
    }
    let near = platform::is_allowed(path)
        && found_core::sys::is_local_volume(path)
        && !found_core::sys::is_cloud_storage(path);
    near.then(|| listing::count(path, hidden, MOST).ok())?
}
pub fn words(items: usize) -> String {
    if items >= MOST {
        locale::trf("%d+ items", &[&MOST])
    } else {
        locale::count(items)
    }
}
impl Browser {
    pub(super) fn count_of(
        &mut self,
        e: &Entry,
        hidden: listing::Hidden,
        cx: &mut Cx,
    ) -> Option<usize> {
        let known = self.counts.get(&e.path);
        if let Some(known) = known
            && (known.changed, known.hidden) == (e.changed, hidden)
        {
            return known.items;
        }
        // What was there stays until the new one is known, or it would blink.
        let items = known.and_then(|k| k.items);
        if self.counts.len() > 8192 {
            self.counts.clear()
        }
        let changed = e.changed;
        let asked = Count {
            changed,
            hidden,
            items,
        };
        self.counts.insert(e.path.clone(), asked);
        let path = e.path.clone();
        let task = cx.background_executor().spawn(async move {
            let items = count(&path, hidden);
            (path, items)
        });
        cx.spawn(async move |this, cx| {
            let (path, items) = task.await;
            this.update(cx, |app, cx| {
                if let Some(known) = app.counts.get_mut(&path)
                    && (known.changed, known.hidden) == (changed, hidden)
                    && known.items != items
                {
                    known.items = items;
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
        items
    }
}
#[::core::prelude::v1::test]
fn folders_say_how_much_is_in_them() {
    let dir = std::env::temp_dir().join(format!("found-counts-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("in")).unwrap();
    std::fs::write(dir.join(".env"), "").unwrap();
    assert_eq!(count(&dir, listing::Hidden::None), Some(1));
    assert_eq!(count(&dir, listing::Hidden::All), Some(2));
    assert_eq!(count(&dir.join("gone"), listing::Hidden::All), None);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(words(1), "1 item");
    assert_eq!(words(MOST), "10000+ items");
}
