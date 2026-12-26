//! The pictures of files. The shared icon of a type is there at once; what
//! belongs to one file alone, its own icon or a preview, takes its place when
//! it has been read. Only what is on screen is ever asked for.
use super::*;
use platform::{Folder, Picture};

/// Stands for what a picture shows and at which size. A number, because every
/// icon on screen is looked up in every frame and long paths take time to write.
type Key = u64;
fn key(of: impl std::hash::Hash, size: f32) -> Key {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (of, size.to_bits()).hash(&mut h);
    h.finish()
}
/// Paths compare piece by piece; as plain bytes they are read in one go.
fn whole(path: &Path) -> &[u8] {
    path.as_os_str().as_encoded_bytes()
}
struct Known {
    /// Nothing while it is being read, or if there is nothing to show.
    picture: Option<Picture>,
    folder: Folder,
    preview: bool,
    used: u64,
}
#[derive(Default)]
pub struct Icons {
    known: HashMap<Key, Known>,
    clock: u64,
}
/// Small icons are light; this many previews are about 40 MB.
const MOST: usize = 700;

/// Previews come in a few sizes and are scaled to fit, so resizing icons asks
/// for a new one at most twice.
fn drawn(side: f32) -> f32 {
    match side {
        s if s <= 32. => s,
        s if s <= 64. => 64.,
        s if s <= 128. => 128.,
        _ => 200.,
    }
}
/// Everything of one type looks the same, except what can carry its own icon.
fn is_own(e: &Entry) -> bool {
    e.is_dir || e.is_symlink || platform::extension(&e.name).is_empty()
}
impl Browser {
    fn known(&mut self, key: Key) -> Option<&Known> {
        self.icons.clock += 1;
        let clock = self.icons.clock;
        let known = self.icons.known.get_mut(&key)?;
        known.used = clock;
        Some(known)
    }
    fn read_icon(
        &mut self,
        key: Key,
        read: impl FnOnce() -> Option<(Picture, Folder)> + Send + 'static,
        preview: bool,
        cx: &mut Cx,
    ) {
        let used = self.icons.clock;
        self.icons.known.insert(
            key,
            Known {
                picture: None,
                folder: Folder::Own,
                preview,
                used,
            },
        );
        let task = cx.background_executor().spawn(async move { read() });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            this.update(cx, |app, cx| {
                if let Some(known) = app.icons.known.get_mut(&key)
                    && let Some((picture, folder)) = found
                {
                    known.picture = Some(picture);
                    known.folder = folder;
                    cx.notify()
                }
                app.forget_icons(cx)
            })
            .ok();
        })
        .detach()
    }
    /// Let go of the ones not seen for longest, in memory and on the GPU.
    fn forget_icons(&mut self, cx: &mut Cx) {
        if self.icons.known.len() < MOST {
            return;
        }
        let mut ages: Vec<_> = self.icons.known.values().map(|k| k.used).collect();
        ages.sort_unstable();
        let limit = ages[ages.len() / 3];
        for (_, known) in self.icons.known.extract_if(|_, k| k.used <= limit) {
            if let Some(p) = known.picture {
                cx.drop_image(p.image, None)
            }
        }
    }
    /// Theme folders and previews are drawn anew with another look or content.
    pub fn picture(&mut self, e: &Entry, side: f32, cx: &mut Cx) -> Div {
        let size = drawn(side);
        let kind = if e.is_folder() {
            "/".to_owned()
        } else {
            platform::extension(&e.name).to_lowercase()
        };
        // An application's extension says nothing about its icon.
        let shared = key(("type", &kind), size);
        let own = |what: &str| key((what, whole(&e.path), e.changed), size);
        let mut shown = None;
        let mut folder = Folder::Plain;
        let mut previewed = false;
        if side > 32. && !e.is_dir {
            let key = own("preview");
            match self.known(key) {
                Some(k) => {
                    shown = k.picture.clone();
                    previewed = shown.is_some() && k.preview
                }
                None => {
                    let path = e.path.clone();
                    let read = move || Some((platform::thumbnail(&path, size)?, Folder::Own));
                    self.read_icon(key, read, true, cx)
                }
            }
        }
        if shown.is_none() && is_own(e) {
            let own = own("icon");
            match self.known(own) {
                Some(k) => {
                    shown = k.picture.clone();
                    if shown.is_some() {
                        folder = k.folder
                    }
                }
                None => {
                    let path = e.path.clone();
                    let read = move || platform::icon_of(&path, size);
                    self.read_icon(own, read, false, cx)
                }
            }
        }
        let t = theme::look();
        if e.is_folder()
            && folder != Folder::Own
            && let Some(art) = theme::folder(t, side)
        {
            return div()
                .relative()
                .size(px(side))
                .flex_shrink_0()
                .child(img(art).size_full())
                .when(folder == Folder::Locked, |d| d.child(lock(side)));
        }
        if shown.is_none() {
            match self.known(shared) {
                Some(k) => shown = k.picture.clone(),
                None => {
                    let sample = e.is_folder();
                    let read = move || {
                        let picture = if sample {
                            platform::plain_folder(size)
                        } else {
                            platform::type_icon(&kind, size)
                        };
                        Some((picture?, Folder::Plain))
                    };
                    self.read_icon(shared, read, false, cx)
                }
            }
        }
        framed(shown, previewed, side)
    }
    /// The same for a file of which only the path is known.
    pub fn picture_at(&mut self, path: &Path, side: f32, cx: &mut Cx) -> Div {
        let size = drawn(side);
        let key = key(("path", whole(path)), size);
        let (shown, folder) = match self.known(key) {
            Some(k) => (k.picture.clone(), k.folder),
            None => {
                let path = path.to_owned();
                self.read_icon(key, move || platform::icon_of(&path, size), false, cx);
                (None, Folder::Own)
            }
        };
        match theme::folder(theme::look(), side).filter(|_| folder != Folder::Own) {
            Some(art) => div()
                .size(px(side))
                .flex_shrink_0()
                .child(img(art).size_full()),
            None => framed(shown, false, side),
        }
    }
}
fn framed(shown: Option<Picture>, previewed: bool, side: f32) -> Div {
    let t = theme::look();
    let place = div()
        .size(px(side))
        .flex()
        .flex_shrink_0()
        .justify_center()
        // Pictures stand on a common line, like things on a shelf.
        .items_end();
    let Some(p) = shown else { return place };
    let scale = side / p.width.max(p.height);
    let image = img(p.image.clone())
        .w(px(p.width * scale))
        .h(px(p.height * scale))
        .flex_shrink_0();
    // White paper on a white window needs an edge to be seen at all.
    place.child(if previewed && p.is_page {
        div()
            .rounded(px(3.))
            .shadow_sm()
            .border(px(0.5))
            .border_color(rgba(if t.dark { 0xFFFFFF_2E } else { 0x000000_2E }))
            .overflow_hidden()
            .child(image)
            .into_any_element()
    } else {
        image.into_any_element()
    })
}
/// The badge of a folder that can't be opened.
fn lock(side: f32) -> Div {
    div()
        .absolute()
        .right(px(side * 0.08))
        .bottom(px(side * 0.08))
        .size(px(side * 0.26))
        .rounded_full()
        .bg(rgb(0xFF3B30))
        .flex()
        .items_center()
        .justify_center()
        .child(div().w(relative(0.52)).h(relative(0.14)).bg(rgb(0xFFFFFF)))
}
