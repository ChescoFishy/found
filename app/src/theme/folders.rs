//! The folders of the themes, rasterized on demand from build-time compiled
//! vector drawings (see `src/svg_art.rs` and `build.rs`).
use super::*;

const CLASSIC_KEYS: [&str; 10] = [
    "greenbar",
    "contact",
    "drift",
    "platform",
    "celadon",
    "cyanotype",
    "herbarium",
    "overprint",
    "twilight",
    "broadside",
];

/// Compiled folder key for a theme that has its own folder.
pub(super) fn key(look: &Look) -> Option<&'static str> {
    match look.theme.chrome.folder {
        Some(own) => Some(own),
        // The first ten crafted themes have theirs above.
        None if !look.theme.modern && (1..=10).contains(&look.id) => {
            Some(CLASSIC_KEYS[look.id - 1])
        }
        None => None,
    }
}

/// What takes the place of macOS's folder, for themes that draw their own.
pub fn folder(look: &Look, side: f32) -> Option<Arc<RenderImage>> {
    /// By theme, for dark or not, small or not, and how many pixels across.
    type Drawn = HashMap<(usize, bool, bool, u32), Option<Arc<RenderImage>>>;
    thread_local! {
        static ART: RefCell<Drawn> = RefCell::default();
    }
    let (dark, pixels) = (look.dark, raster(side * SCALE.get()));
    ART.with_borrow_mut(|art| {
        art.entry((look.id, dark, side <= SMALL, pixels))
            .or_insert_with(|| {
                key(look).and_then(|k| platform::vector::folder(k, dark, side <= SMALL, pixels))
            })
            .clone()
    })
}

/// The size of a row, where details are only noise.
const SMALL: f32 = 32.;
thread_local! {
    /// Pixels for each point where the window is that is being drawn.
    pub(super) static SCALE: Cell<f32> = const { Cell::new(2.) };
}

/// How many pixels across a folder is drawn. A picture loses thin lines when it
/// is shrunk a lot and gets a dark rim when it is shrunk a little, so one in a
/// row has just what it needs. Of large ones there are a few, for the slider.
fn raster(pixels: f32) -> u32 {
    const LARGE: [u32; 7] = [96, 128, 192, 256, 384, 512, 800];
    let exact = pixels.round().max(1.) as u32;
    if exact <= 64 {
        return exact;
    }
    LARGE.into_iter().find(|&w| exact <= w).unwrap_or(800)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn the_icon_slider_reuses_drawings_across_display_scales() {
        let look = resolve(1, false, false, Touches::default());
        let mut sizes = HashMap::new();
        for scale in [1., 2., 1., 2.] {
            SCALE.set(scale);
            for step in 400..=2000 {
                let side = step as f32 / 10.;
                let pic = folder(&look, side).unwrap();
                let pixels = raster(side * scale);
                let prior = sizes.entry(pixels).or_insert_with(|| pic.clone());
                assert!(Arc::ptr_eq(&pic, prior));
            }
        }
        let bytes = sizes.keys().map(|s| s * s * 4).sum::<u32>();
        assert!(bytes < 3 * 1024 * 1024);
    }
    /// Neither blurred nor so large that lines get lost.
    #[::core::prelude::v1::test]
    fn folders_are_drawn_near_the_size_they_have() {
        for pixels in 11..=64 {
            assert_eq!(raster(pixels as f32), pixels);
        }
        for pixels in 65..=512 {
            let drawn = raster(pixels as f32);
            assert!(
                (pixels..=pixels * 3 / 2).contains(&drawn),
                "{pixels}: {drawn}"
            );
        }
    }
}
