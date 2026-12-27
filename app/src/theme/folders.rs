//! The folders of the themes, as drawings. gpui turns each into pixels once.
use super::*;

// The folder drawings share a 100-point square. Keeping vector source in
// memory lets gpui cache the raster for each theme and appearance by image ID.
fn drawing(id: usize, dark: bool, small: bool) -> String {
    let shade = |day, night| if dark { night } else { day };
    let front = shade(0x3F9464, 0x4E9E71);
    match id{
        1=>format!(r##"<path fill="#235237" d="M5 87V15Q5 12 8 12H38L45 20H95V87Z"/>
            <path fill="#e4f0e4" d="M10 23H90V45H10Z"/>
            <path stroke="#aacdb3" stroke-width="4" d="M10 26H90M10 34H90"/>
            <path stroke="#235237" stroke-dasharray="1.6 2.4" stroke-width="1.7" d="M13 25V40M87 25V40"/>
            <rect fill="#{front:06x}" x="5" y="39" width="90" height="48" rx="3"/>
            <path stroke="#fff" stroke-opacity=".10" stroke-width="10" d="M5 54H95M5 73H95"/>"##),
        2=>format!(r##"<path fill="#525252" d="M5 83V18Q5 15 8 15H38L44 22H94V83Z"/>
            <g transform="rotate(5 68 40)"><rect x="46" y="11" width="43" height="40" fill="#151515"/>
            <path stroke="#aaa" stroke-width="3" stroke-dasharray="3 2.5" d="M48 15H87"/>
            <path fill="#ccc" d="M49 19H66V45H49ZM69 19H86V45H69Z"/>
            <path fill="#737373" d="M49 28H66V45H49ZM69 31H86V45H69Z"/>
            <circle cx="60" cy="24" r="2" fill="white"/><circle cx="75" cy="26" r="2" fill="white"/></g>
            <rect x="5" y="34" width="90" height="54" rx="4" fill="#{:06x}"/>"##,shade(0x989898,0x6a6a6a)),
        3=>format!(r##"<path fill="#a5d0de" d="M4 56V24Q4 12 16 12H37C47 12 46 23 56 23H84Q96 23 96 35V70H4Z"/>
            <path fill="#88bccc" d="M4 47Q50 40 67 35T96 38V73H4Z"/>
            <path fill="#{:06x}" d="M4 38C37 19 61 61 96 41V78Q96 90 84 90H16Q4 90 4 78Z"/>
            <path d="M4 38C37 19 61 61 96 41" fill="none" stroke="#e0ffff" stroke-width="1.5"/>"##,shade(0x519ab3,0x659fb5)),
        4=>format!(r##"<path fill="#ffc72c" d="M5 55V20Q5 14 11 14H39L45 22H89Q95 22 95 28V55Z"/>
            <rect x="5" y="30" width="90" height="57" rx="6" fill="#{:06x}"/>
            <path stroke="#ffc72c" stroke-width="6" d="M5 67H95M20 67V57M42 67V57M86 67V57"/>
            <circle cx="64" cy="67" r="8" stroke="#ffc72c" stroke-width="5" fill="white"/>"##,shade(0x14855e,0x22986c)),
        5=>r##"<linearGradient id="glaze" x2="0" y2="1"><stop stop-color="#b1d0c0"/><stop offset="1" stop-color="#578574"/></linearGradient>
            <path fill="#517b69" d="M6 70V25Q6 14 17 14H33C43 14 42 23 52 23H83Q94 23 94 34V70Z"/>
            <rect x="3" y="32" width="94" height="58" rx="14" fill="#784329"/>
            <path d="M3 49Q3 35 17 35H83Q97 35 97 49V77C83 74 78 76 66 80S43 68 30 73S10 73 3 75Z" fill="url(#glaze)"/>"##.into(),
        // Squared paper is only noise at the size of a row.
        6 if small=>format!(r##"<path fill="#{paper:06x}" stroke="#{ink:06x}" stroke-width="5" d="M7 84V14H37L47 24H93V84ZM7 32H93"/>"##,ink=shade(0x005BCA,0xA8DEFF),paper=shade(0xFBFDFF,0x0A305D)),
        6=>format!(r##"<g stroke="#{ink:06x}" fill="#{paper:06x}" stroke-width="2.4"><path d="M6 84V14H37L47 23H94V84Z"/>
            <path fill="#{ink:06x}" fill-opacity=".23" d="M6 31V14H37L47 23H94V31Z"/>
            <path d="M6 31H94"/></g>
            <path fill="none" stroke="#{ink:06x}" opacity=".24" d="M14 31V84M23 31V84M32 31V84M41 31V84M50 31V84M59 31V84M68 31V84M77 31V84M86 31V84M6 40H94M6 49H94M6 58H94M6 67H94M6 76H94"/>
            <path stroke="#{ink:06x}" d="M0 94H100M6 88V100M94 88V100M3 97L9 91M91 97L97 91"/>"##,ink=shade(0x005BCA,0xA8DEFF),paper=shade(0xFBFDFF,0x0A305D)),
        7=>format!(r##"<path fill="#bc914c" d="M6 82V14H38L44 22H94V82Z"/><path fill="#fff9dd" d="M9 27H91V63H9Z"/>
            <rect x="4" y="33" width="92" height="54" rx="4" fill="#{:06x}" stroke="#986e35"/>
            <path fill="none" stroke="#43552b" stroke-width="1.5" d="M18 79Q37 62 37 43"/>
            <path fill="#43552b" d="M27 70Q16 64 17 53Q28 56 27 70M29 66Q40 53 49 62Q41 68 29 66"/>
            <path fill="#963353" d="M37 52C17 55 21 39 32 43C27 28 44 29 42 41C55 34 58 53 44 50C51 62 34 64 37 52Z"/>
            <circle cx="38" cy="46" r="4" fill="#ffdc82"/>
            <rect x="55" y="54" width="32" height="22" fill="#fffaea"/>
            <path stroke="#957b54" d="M59 60H83M59 65H83M59 70H73"/>"##,shade(0xeed294,0xd6b679)),
        8=>format!(r##"<path d="M4 81V12H37L47 22H84V81Z" fill="#ff4189"/>
            <path d="M10 88L18 35H97L89 88Z" fill="#{:06x}"/>
            <path d="M11 81L18 35H84V81Z" fill="#{:06x}"/>"##,shade(0x225fff,0x669dff),shade(0x251c97,0x5c56d7)),
        10=>format!(r##"<path fill="#606060" d="M4 86V14H40L48 22H96V86Z"/><rect fill="#f7f7f7" x="9" y="28" width="82" height="22"/><path fill="#{:06x}" d="M2 39H98L96 86H4Z"/>"##,shade(0x919191,0xacacac)),
        _=>format!(r##"<path fill="#{:06x}" d="M5 82V20Q5 12 13 12H34L45 22H87Q95 22 95 30V82Z"/>
            <rect fill="#{:06x}" x="3" y="33" width="94" height="55" rx="8"/>"##,shade(0x245568,0x36717F),shade(0x448292,0x72A9B2)),
    }
}
/// The drawing of a theme that has its own folder.
pub(super) fn shape(look: &Look, small: bool) -> Option<String> {
    match look.theme.chrome.folder {
        Some(own) => Some(own(look.dark, small)),
        // The first ten have theirs above.
        None if !look.theme.modern && (1..=10).contains(&look.id) => {
            Some(drawing(look.id, look.dark, small))
        }
        None => None,
    }
}
/// What takes the place of macOS's folder, for themes that draw their own.
pub fn folder(look: &Look, side: f32) -> Option<Arc<Image>> {
    /// By theme, for dark or not, small or not, and how many pixels across.
    type Drawn = HashMap<(usize, bool, bool, u32), Option<Arc<Image>>>;
    thread_local! {
        static ART: RefCell<Drawn> = RefCell::default();
    }
    let (dark, pixels) = (look.dark, raster(side * SCALE.get()));
    ART.with_borrow_mut(|art| {
        art.entry((look.id, dark, side <= SMALL, pixels))
            .or_insert_with(|| shape(look, side <= SMALL).map(|s| image(&s, pixels)))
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
fn image(shape: &str, pixels: u32) -> Arc<Image> {
    // gpui makes twice as many of it.
    let width = pixels as f32 / 2.;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{width}" viewBox="0 0 100 100">{shape}</svg>"#
    );
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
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
