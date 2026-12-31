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
/// Hashes an extension case-insensitively without allocating a lowercased String.
struct LowerExt<'a>(&'a str);
impl std::hash::Hash for LowerExt<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        if self.0.is_ascii() {
            state.write_usize(self.0.len());
            for &b in self.0.as_bytes() {
                state.write_u8(b.to_ascii_lowercase());
            }
        } else {
            self.0.to_lowercase().hash(state);
        }
    }
}

/// Paths compare piece by piece; as plain bytes they are read in one go.
fn whole(path: &Path) -> &[u8] {
    path.as_os_str().as_encoded_bytes()
}
struct Known {
    /// Nothing while it is being read, or if there is nothing to show.
    picture: Option<Picture>,
    /// Text is set in the colors of the theme instead, so it has no picture.
    text: Option<Arc<inspector::Start>>,
    folder: Folder,
    preview: bool,
    used: u64,
}
#[derive(Default)]
pub struct Icons {
    known: HashMap<Key, Known>,
    clock: u64,
    /// The clock when this drawing began and the one before it.
    drawing: [u64; 2],
    /// What all pictures take in memory.
    bytes: usize,
}
/// Room for the pictures. A preview at the largest size takes 640 KB, so what
/// counts is their size and not how many they are.
const ROOM: usize = 64 << 20;
/// Entries without a picture take little, but not nothing.
const MOST: usize = 4096;
impl Icons {
    /// Called before each drawing.
    pub fn draw(&mut self) {
        self.drawing = [self.clock, self.drawing[0]]
    }
    /// It is being read, and has nothing to show yet.
    fn expect(&mut self, key: Key, preview: bool) {
        let known = Known {
            picture: None,
            text: None,
            folder: Folder::Own,
            preview,
            used: self.clock,
        };
        self.known.insert(key, known);
    }
    fn set(&mut self, key: Key, picture: Picture, folder: Folder) -> bool {
        let Some(known) = self.known.get_mut(&key) else {
            return false;
        };
        self.bytes += picture.bytes();
        self.bytes -= known.picture.as_ref().map_or(0, Picture::bytes);
        known.picture = Some(picture);
        known.folder = folder;
        true
    }
    /// Down to two thirds, so that this isn't done for every new picture. What
    /// is on screen stays even if it takes more than all the room: it would be
    /// read again at once, without end.
    fn forget(&mut self) -> Vec<Picture> {
        if self.bytes <= ROOM && self.known.len() <= MOST {
            return vec![];
        }
        let unseen = self.known.iter().filter(|(_, k)| k.used <= self.drawing[1]);
        let mut old: Vec<_> = unseen.map(|(key, k)| (k.used, *key)).collect();
        old.sort_unstable();
        let mut gone = vec![];
        for (_, key) in old {
            if self.bytes <= ROOM / 3 * 2 && self.known.len() <= MOST / 3 * 2 {
                break;
            }
            if let Some(picture) = self.known.remove(&key).and_then(|k| k.picture) {
                self.bytes -= picture.bytes();
                gone.push(picture)
            }
        }
        gone
    }
}

/// Pictures come in a few sizes and are scaled to fit, so resizing icons seldom
/// asks for new ones. macOS has drawings of their own for the smallest.
fn drawn(side: f32) -> f32 {
    match side {
        s if s <= 16. => 16.,
        s if s <= 24. => 24.,
        s if s <= 32. => 32.,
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
        self.icons.expect(key, preview);
        if self.icons.known.len() > MOST {
            self.forget_icons(cx);
        }
        let task = cx.background_executor().spawn(async move { read() });
        cx.spawn(async move |this, cx| {
            let Some((picture, folder)) = task.await else {
                return;
            };
            this.update(cx, |app, cx| {
                if app.icons.set(key, picture, folder) {
                    cx.notify()
                }
                app.forget_icons(cx)
            })
            .ok();
        })
        .detach()
    }
    /// What is in a file: its first lines, or else a picture of it.
    fn read_preview(&mut self, key: Key, path: PathBuf, size: f32, cx: &mut Cx) {
        // Nothing until then, which also keeps it from being asked for again.
        self.icons.expect(key, true);
        let task = cx.background_executor().spawn(async move {
            match inspector::start(&path) {
                Some(text) => Err(text),
                None => Ok(platform::thumbnail(&path, size)),
            }
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            this.update(cx, |app, cx| {
                let news = match found {
                    Ok(Some(picture)) => app.icons.set(key, picture, Folder::Own),
                    Ok(None) => false,
                    Err(text) => app.icons.known.get_mut(&key).is_some_and(|known| {
                        known.text = Some(Arc::new(text));
                        true
                    }),
                };
                if news {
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
        for picture in self.icons.forget() {
            cx.drop_image(picture.image, None)
        }
    }
    /// Theme folders and previews are drawn anew with another look or content.
    pub fn picture(&mut self, e: &Entry, side: f32, cx: &mut Cx) -> Div {
        let size = drawn(side);
        let own = |what: &str| key((what, whole(&e.path), e.changed), size);
        let mut shown = None;
        let mut folder = Folder::Plain;
        let mut previewed = false;
        // One that is only in an archive has nothing to read these from.
        let there = !archive::is_inside(&e.path);
        if side > 32. && !e.is_dir && there {
            let key = own("preview");
            match self.known(key) {
                Some(Known { text: Some(t), .. }) => {
                    return sheet(t, side);
                }
                Some(k) => {
                    shown = k.picture.clone();
                    previewed = shown.is_some() && k.preview
                }
                None => self.read_preview(key, e.path.clone(), size, cx),
            }
        }
        if shown.is_none() && is_own(e) && there {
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
            && let Some(art) = theme::folder(&t, side)
        {
            return div()
                .relative()
                .size(px(side))
                .flex_shrink_0()
                .child(platform::paint(art).size_full())
                .when(folder == Folder::Locked, |d| d.child(lock(side)));
        }
        if shown.is_none() {
            let ext = if e.is_folder() {
                "/"
            } else {
                platform::extension(&e.name)
            };
            shown = self.shared(ext, size, cx)
        }
        framed(shown, previewed, side)
    }
    /// What `picture` shows, as far as it is there, to be drawn at any size.
    pub fn still(&mut self, e: &Entry, side: f32, cx: &mut Cx) -> Option<Still> {
        let size = drawn(side);
        let own = |what: &str| key((what, whole(&e.path), e.changed), size);
        if side > 32.
            && !e.is_dir
            && let Some(known) = self.known(own("preview"))
        {
            if let Some(text) = &known.text {
                return Some(Still::Text(text.clone()));
            }
            if let Some(picture) = &known.picture {
                return Some(Still::Picture(picture.clone(), known.preview));
            }
        }
        let icon = is_own(e).then(|| self.known(own("icon"))).flatten();
        let icon = icon.and_then(|k| Some((k.picture.clone()?, k.folder)));
        if e.is_folder()
            && icon.as_ref().is_none_or(|(_, folder)| *folder != Folder::Own)
            && let Some(image) = theme::folder(&theme::look(), side)
        {
            let art = Picture {
                image,
                width: side,
                height: side,
                is_page: false,
            };
            return Some(Still::Picture(art, false));
        }
        if let Some((picture, _)) = icon {
            return Some(Still::Picture(picture, false));
        }
        let ext = if e.is_folder() { "/" } else { platform::extension(&e.name) };
        Some(Still::Picture(self.shared(ext, size, cx)?, false))
    }
    /// A picture that is itself an icon, without paper around it. Nothing until
    /// it is read, or if it can't be.
    pub fn image_at(&mut self, path: &Path, side: f32, cx: &mut Cx) -> Option<Div> {
        let size = drawn(side);
        let key = key(("image", whole(path)), size);
        let Some(known) = self.known(key) else {
            let path = path.to_owned();
            let svg = cx.svg_renderer();
            let read = move || Some((platform::image(&path, size, &svg)?, Folder::Own));
            self.read_icon(key, read, false, cx);
            return None;
        };
        let picture = known.picture.clone()?;
        Some(framed(Some(picture), false, side).items_center())
    }
    /// The icon of everything with this ending, or of folders for "/".
    fn shared(&mut self, kind: &str, size: f32, cx: &mut Cx) -> Option<Picture> {
        let key = key(("type", LowerExt(kind)), size);
        if let Some(k) = self.known(key) {
            return k.picture.clone();
        }
        let kind = if kind == "/" {
            "/".to_owned()
        } else {
            kind.to_lowercase()
        };
        let read = move || {
            let picture = if kind == "/" {
                platform::plain_folder(size)
            } else {
                platform::type_icon(&kind, size)
            };
            Some((picture?, Folder::Plain))
        };
        self.read_icon(key, read, false, cx);
        None
    }
    /// A folder like any other, for the previews of the themes.
    pub fn sample_folder(&mut self, side: f32, cx: &mut Cx) -> Option<Picture> {
        self.shared("/", drawn(side), cx)
    }
    /// The icon of a folder that is not there, so nothing can be read for it.
    pub fn plain_folder(&mut self, side: f32, cx: &mut Cx) -> Div {
        match theme::folder(&theme::look(), side) {
            Some(art) => {
                let cell = div().size(px(side)).flex_shrink_0();
                cell.child(platform::paint(art).size_full())
            }
            None => framed(self.sample_folder(side, cx), false, side),
        }
    }
    /// The same for a file of which only the path is known.
    pub fn picture_at(&mut self, path: &Path, side: f32, cx: &mut Cx) -> Div {
        let size = drawn(side);
        let key = key(("path", whole(path)), size);
        let (shown, folder) = match self.known(key) {
            Some(k) => (k.picture.clone(), k.folder),
            None => {
                let path = path.to_owned();
                self.read_icon(
                    key,
                    move || {
                        if path.symlink_metadata().is_ok() {
                            platform::icon_of(&path, size)
                        } else {
                            let file = name(&path);
                            let ext = platform::extension(&file);
                            platform::type_icon(ext, size).map(|p| (p, Folder::Own))
                        }
                    },
                    false,
                    cx,
                );
                (None, Folder::Own)
            }
        };
        let shown = shown.or_else(|| {
            let file = name(path);
            let ext = platform::extension(&file);
            (!ext.is_empty())
                .then(|| self.shared(ext, size, cx))
                .flatten()
        });
        match theme::folder(&theme::look(), side).filter(|_| folder != Folder::Own) {
            Some(art) => div()
                .relative()
                .size(px(side))
                .flex_shrink_0()
                .child(platform::paint(art).size_full())
                .when(folder == Folder::Locked, |d| d.child(lock(side))),
            None => framed(shown, false, side),
        }
    }
}
/// The picture of a file that may no longer be there.
#[derive(Clone)]
pub enum Still {
    /// And whether it is of what is inside.
    Picture(Picture, bool),
    Text(Arc<inspector::Start>),
}
impl Still {
    pub fn show(&self, side: f32) -> Div {
        match self {
            Self::Picture(picture, previewed) => framed(Some(picture.clone()), *previewed, side),
            Self::Text(text) => sheet(text, side),
        }
    }
}
fn sheet(text: &inspector::Start, side: f32) -> Div {
    let sheet = inspector::small_sheet(text, side);
    div().size(px(side)).flex().justify_center().child(sheet)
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
    let image = platform::paint(p.image.clone())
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

#[cfg(test)]
mod tests {
    use super::*;
    fn add(icons: &mut Icons, key: Key, side: u32) {
        icons.clock += 1;
        let used = icons.clock;
        let known = Known {
            picture: None,
            text: None,
            folder: Folder::Own,
            preview: true,
            used,
        };
        icons.known.insert(key, known);
        icons.set(key, Picture::blank(side), Folder::Own);
    }
    #[::core::prelude::v1::test]
    fn pictures_stay_within_their_room() {
        let mut icons = Icons::default();
        for key in 0..400 {
            // Four to a screen, each 400 by 400 pixels.
            if key % 4 == 0 {
                icons.draw()
            }
            add(&mut icons, key, 400);
            icons.forget();
            assert!(icons.bytes <= ROOM);
        }
        let all: usize = icons
            .known
            .values()
            .flat_map(|k| &k.picture)
            .map(Picture::bytes)
            .sum();
        assert_eq!(icons.bytes, all);
        assert!(icons.known.contains_key(&399) && !icons.known.contains_key(&0));
    }
    #[::core::prelude::v1::test]
    fn what_is_on_screen_is_never_forgotten() {
        let mut icons = Icons::default();
        icons.draw();
        for key in 0..200 {
            add(&mut icons, key, 400)
        }
        assert!(icons.bytes > ROOM);
        assert!(icons.forget().is_empty());
        icons.draw();
        icons.draw();
        assert!(!icons.forget().is_empty());
        assert!(icons.bytes <= ROOM);
    }
}
