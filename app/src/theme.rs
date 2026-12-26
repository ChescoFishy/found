//! How Found looks. A theme states its traits; `Look` is one of them worked out
//! for light or for dark, ready for a row to read while it is drawn. Files
//! carry the color, everything around them stays quiet.
use super::*;
use std::{
    cell::{Cell, RefCell},
    sync::LazyLock,
};

mod folders;
mod motion;
mod picker;
mod table;
pub use folders::folder;
pub use motion::*;

const SYSTEM: &str = ".SystemUIFont";
const ROUNDED: &str = ".AppleSystemUIFontRounded";
const MONO: &str = "Menlo";
// gpui finds fonts by family, and the narrow and wide cuts of the system's own
// have none. These come with macOS and are the closest in color and width.
const CONDENSED: &str = "Avenir Next Condensed";
const EXPANDED: &str = "Verdana";

/// How a chosen row is marked. Insets keep the filled part from the sides.
#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Fill { inset: f32, corner: f32 },
    Edge { width: f32 },
    Outline { inset: f32, corner: f32, width: f32 },
    Underline { inset: f32, width: f32 },
}
#[derive(Clone, Copy, PartialEq)]
pub enum GridMark {
    /// A soft plate behind the picture and a filled label under it.
    Plate,
    /// The whole cell, name included.
    Cell,
    /// A ring around the picture, and a filled label.
    Ring(f32),
}
#[derive(Clone, Copy, PartialEq)]
pub enum Icons {
    Outline,
    Filled,
    /// A small rounded tile with the symbol cut out of it.
    Tile(f32),
}
pub struct Side {
    pub icons: Icons,
    pub icon: f32,
    pub row: f32,
    pub size: f32,
    pub weight: FontWeight,
    pub header: f32,
    pub header_weight: FontWeight,
    pub mark: Mark,
}
pub struct List {
    pub row: f32,
    pub gap: f32,
    pub icon: f32,
    pub lines: bool,
    pub mark: Mark,
}
pub struct Grid {
    pub mark: GridMark,
    pub size: f32,
    /// Added to the width of the picture to get the width of a cell.
    pub padding: f32,
    pub narrowest: f32,
    pub gap: f32,
    pub margin: f32,
    pub corner: f32,
    pub label_corner: f32,
}
/// The strip with the path, the count and the icon size.
pub struct Bar {
    pub top: bool,
    pub height: f32,
    /// Space around it, which makes it an island.
    pub margin: f32,
    pub corner: f32,
    pub line: bool,
    pub outlined: bool,
    pub size: f32,
    /// Every step on a small plate of its own.
    pub plates: bool,
    pub slash: bool,
    pub step_corner: f32,
}
struct Colors {
    window: u32,
    window_middle: u32,
    window_end: u32,
    sidebar: u32,
    list: u32,
    bar: u32,
    stripe: u32,
    card: u32,
    ink: u32,
    ink_soft: u32,
    ink_faint: u32,
    line: u32,
    accent: u32,
    selection: u32,
    selection_ink: u32,
    selection_ink_soft: u32,
    selection_mark: u32,
    selection_idle: u32,
    hover: u32,
    sidebar_ink: u32,
    sidebar_ink_soft: u32,
    sidebar_icon: u32,
    sidebar_selection: u32,
    sidebar_selection_ink: u32,
}
pub struct Theme {
    pub name: &'static str,
    /// The thought behind it, in one short sentence.
    pub idea: &'static str,
    /// For light and for dark.
    colors: [Colors; 2],
    pub family: &'static str,
    pub details: &'static str,
    pub name_size: f32,
    pub name_weight: FontWeight,
    pub folder_weight: FontWeight,
    pub detail_size: f32,
    /// A lower toolbar, more room for files.
    pub compact: bool,
    /// Lets the desktop shine through whatever is less than opaque.
    pub glass: bool,
    /// Space around the files, which makes them a sheet on the window.
    pub margin: f32,
    pub corner: f32,
    pub outlined: bool,
    pub side: Side,
    pub list: List,
    pub grid: Grid,
    pub bar: Bar,
    /// Durations in milliseconds, and the curve things move along.
    pub quick: u64,
    pub standard: u64,
    curve: [f32; 4],
    /// How far a folder travels as it comes in.
    pub travel: f32,
}
/// Found's own look: the system's colors and type.
static FOUND: Theme = Theme {
    name: "Found",
    idea: "Quiet and native; the files bring the color.",
    colors: [
        Colors {
            window: 0xF6F6F6_FF,
            window_middle: 0xF6F6F6_FF,
            window_end: 0xF6F6F6_FF,
            sidebar: 0xF0F0F1_FF,
            list: 0xFFFFFF_FF,
            bar: 0xF6F6F6_FF,
            stripe: 0,
            card: 0,
            ink: 0x000000_D9,
            ink_soft: 0x000000_8C,
            ink_faint: 0x000000_42,
            line: 0x000000_1A,
            accent: 0x007AFF_FF,
            selection: 0x0064E1_FF,
            selection_ink: 0xFFFFFF_FF,
            selection_ink_soft: 0xFFFFFF_FF,
            selection_mark: 0x007AFF_FF,
            selection_idle: 0xDCDCDC_FF,
            hover: 0x000000_0E,
            sidebar_ink: 0x000000_D9,
            sidebar_ink_soft: 0x000000_80,
            sidebar_icon: 0x007AFF_FF,
            sidebar_selection: 0x000000_1A,
            sidebar_selection_ink: 0x000000_D9,
        },
        Colors {
            window: 0x282828_FF,
            window_middle: 0x282828_FF,
            window_end: 0x282828_FF,
            sidebar: 0x2B2B2D_FF,
            list: 0x1E1E1E_FF,
            bar: 0x282828_FF,
            stripe: 0,
            card: 0,
            ink: 0xFFFFFF_D9,
            ink_soft: 0xFFFFFF_8C,
            ink_faint: 0xFFFFFF_42,
            line: 0xFFFFFF_1A,
            accent: 0x0A84FF_FF,
            selection: 0x0059D1_FF,
            selection_ink: 0xFFFFFF_FF,
            selection_ink_soft: 0xFFFFFF_FF,
            selection_mark: 0x0A84FF_FF,
            selection_idle: 0x464646_FF,
            hover: 0xFFFFFF_0E,
            sidebar_ink: 0xFFFFFF_D9,
            sidebar_ink_soft: 0xFFFFFF_80,
            sidebar_icon: 0x0A84FF_FF,
            sidebar_selection: 0xFFFFFF_1F,
            sidebar_selection_ink: 0xFFFFFF_FF,
        },
    ],
    family: SYSTEM,
    details: SYSTEM,
    name_size: 13.,
    name_weight: FontWeight::NORMAL,
    folder_weight: FontWeight::NORMAL,
    detail_size: 12.,
    compact: false,
    glass: false,
    margin: 0.,
    corner: 0.,
    outlined: false,
    side: Side {
        icons: Icons::Outline,
        icon: 13.,
        row: 24.,
        size: 13.,
        weight: FontWeight::NORMAL,
        header: 11.,
        header_weight: FontWeight::SEMIBOLD,
        mark: Mark::Fill {
            inset: 10.,
            corner: 8.,
        },
    },
    list: List {
        row: 26.,
        gap: 0.,
        icon: 20.,
        lines: false,
        mark: Mark::Fill {
            inset: 10.,
            corner: 8.,
        },
    },
    grid: Grid {
        mark: GridMark::Plate,
        size: 12.,
        padding: 32.,
        narrowest: 116.,
        gap: 6.,
        margin: 14.,
        corner: 12.,
        label_corner: 5.,
    },
    bar: Bar {
        top: false,
        height: 30.,
        margin: 0.,
        corner: 0.,
        line: true,
        outlined: false,
        size: 11.,
        plates: false,
        slash: false,
        step_corner: 5.,
    },
    quick: 140,
    standard: 220,
    curve: [0.2, 0.85, 0.25, 1.],
    travel: 40.,
};
pub fn all() -> impl Iterator<Item = &'static Theme> {
    std::iter::once(&FOUND).chain(&table::THEMES)
}
pub fn index(name: &str) -> Option<usize> {
    all().position(|t| t.name.eq_ignore_ascii_case(name))
}

pub struct Look {
    pub id: usize,
    pub dark: bool,
    pub theme: &'static Theme,
    pub window: Rgba,
    /// Where the window's color passes through and ends, if it changes on the way.
    pub fade: Option<[Rgba; 2]>,
    pub sidebar: Rgba,
    pub list: Rgba,
    pub bar: Rgba,
    pub stripe: Option<Rgba>,
    pub card: Option<Rgba>,
    pub ink: Rgba,
    /// Dates, sizes, extensions, status.
    pub soft: Rgba,
    /// Marks that carry no text.
    pub faint: Rgba,
    pub line: Rgba,
    pub accent: Rgba,
    pub selection: Rgba,
    pub chosen: Rgba,
    pub chosen_soft: Rgba,
    /// The line along or around a chosen row, for the shapes that have one.
    pub mark: Rgba,
    /// A selection where the keyboard is not. Text on it is `ink`.
    pub idle: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    /// Behind the text of anything that floats over the window; opaque.
    pub panel: Rgba,
    /// Toolbar buttons, and what a text field stands on.
    pub button: Rgba,
    pub field: Rgba,
    pub side_ink: Rgba,
    pub side_soft: Rgba,
    pub side_icon: Rgba,
    pub side_selection: Rgba,
    pub side_chosen: Rgba,
}
fn part(color: Rgba, alpha: f32) -> Rgba {
    Rgba { a: alpha, ..color }
}
/// One color seen through another.
pub fn over(top: Rgba, under: Rgba) -> Rgba {
    let mix = |a: f32, b: f32| a * top.a + b * (1. - top.a);
    Rgba {
        r: mix(top.r, under.r),
        g: mix(top.g, under.g),
        b: mix(top.b, under.b),
        a: 1.,
    }
}
fn resolve(id: usize, dark: bool, contrast: bool) -> Look {
    let theme = all().nth(id).unwrap_or(&FOUND);
    let c = &theme.colors[usize::from(dark)];
    let paint = |color: u32| (color != 0).then(|| rgba(color));
    let mut window = rgba(c.window);
    if theme.glass {
        // gpui blurs what is behind but leaves out the tint of macOS's own
        // material, without which text would depend on the picture back there.
        let tint = if dark {
            rgba(0x1E1E1E_B2)
        } else {
            rgba(0xF6F6F6_B2)
        };
        let a = 1. - (1. - window.a) * (1. - tint.a);
        let mix = |top: f32, under: f32| (top * window.a + under * tint.a * (1. - window.a)) / a;
        window = Rgba {
            r: mix(window.r, tint.r),
            g: mix(window.g, tint.g),
            b: mix(window.b, tint.b),
            a,
        }
    }
    let list = rgba(c.list);
    let mut hover = rgba(c.hover);
    let strong = |usual: u32, strong: u32| rgba(if contrast { strong } else { usual });
    let mut look = Look {
        id,
        dark,
        theme,
        window,
        fade: (c.window != c.window_end).then(|| [rgba(c.window_middle), rgba(c.window_end)]),
        sidebar: rgba(c.sidebar),
        list,
        bar: rgba(c.bar),
        stripe: paint(c.stripe),
        card: paint(c.card),
        ink: rgba(c.ink),
        soft: strong(c.ink_soft, c.ink),
        faint: strong(c.ink_faint, c.ink_soft),
        line: strong(c.line, c.ink_soft),
        accent: rgba(c.accent),
        selection: rgba(c.selection),
        chosen: rgba(c.selection_ink),
        chosen_soft: strong(c.selection_ink_soft, c.selection_ink),
        mark: rgba(c.selection_mark),
        idle: rgba(c.selection_idle),
        hover,
        // Pressing is hovering, twice.
        pressed: {
            hover.a = (hover.a * 2.).min(1.);
            hover
        },
        panel: over(part(list, list.a.max(0.85)), part(window, 1.)),
        button: if dark {
            rgba(0xFFFFFF_17)
        } else {
            rgba(0x000000_0D)
        },
        field: if dark {
            rgba(0x000000_40)
        } else {
            rgba(0xFFFFFF_E0)
        },
        side_ink: rgba(c.sidebar_ink),
        side_soft: rgba(c.sidebar_ink_soft),
        side_icon: rgba(c.sidebar_icon),
        side_selection: rgba(c.sidebar_selection),
        side_chosen: rgba(c.sidebar_selection_ink),
    };
    if list.a < 0.01 {
        look.panel = part(window, 1.)
    }
    if id == 0
        && let Some([accent, selection]) = platform::accent(dark)
    {
        (look.accent, look.mark, look.side_icon) = (accent, accent, accent);
        if dark {
            look.side_icon = vivid(accent)
        }
        look.selection = selection;
    }
    look
}
/// macOS strengthens the accent on the dark material of a sidebar.
fn vivid(c: Rgba) -> Rgba {
    let gray = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let more = |v: f32| (v + 0.8 * (v - gray) + 0.09).clamp(0., 1.);
    Rgba {
        r: more(c.r),
        g: more(c.g),
        b: more(c.b),
        a: c.a,
    }
}
impl Look {
    /// The name of a file or folder in a list.
    pub fn weight(&self, folder: bool) -> FontWeight {
        if folder {
            self.theme.folder_weight
        } else {
            self.theme.name_weight
        }
    }
    /// The color of someone's own choosing where it can be seen, and otherwise
    /// as little nearer to `ink` as it takes.
    pub fn legible(color: Rgba, on: Rgba, ink: Rgba) -> Rgba {
        (0..=10)
            .map(|step| over(part(ink, step as f32 / 10.), color))
            .find(|c| contrast(*c, on) >= 2.5)
            .unwrap_or(ink)
    }
    pub fn toolbar(&self) -> f32 {
        if self.theme.compact { 43. } else { 52. }
    }
}
fn contrast(a: Rgba, b: Rgba) -> f32 {
    let light = |c: Rgba| {
        let linear = |v: f32| {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    };
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

thread_local! {
    /// Worked out once each. They live as long as the app, there are few.
    static LOOKS: RefCell<HashMap<(usize, bool, bool), &'static Look>> = RefCell::default();
    static CURRENT: Cell<Option<&'static Look>> = const { Cell::new(None) };
}
pub fn get(id: usize, dark: bool) -> &'static Look {
    let contrast = platform::more_contrast();
    LOOKS.with_borrow_mut(|all| {
        *all.entry((id, dark, contrast))
            .or_insert_with(|| Box::leak(Box::new(resolve(id, dark, contrast))))
    })
}
/// The look of the window being drawn.
pub fn look() -> &'static Look {
    CURRENT.get().unwrap_or_else(|| get(0, false))
}
pub fn is_dark(w: &Window) -> bool {
    matches!(
        w.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}
/// Choose the look before drawing a window. Returns it.
pub fn apply(id: usize, w: &Window) -> &'static Look {
    let look = get(id, is_dark(w));
    CURRENT.set(Some(look));
    look
}

/// The shape behind a chosen row. `joins` says whether the rows above and below
/// are chosen too: rows that touch become one shape.
pub fn plate(mark: Mark, gap: f32, fill: Rgba, line: Option<Rgba>, joins: [bool; 2]) -> Div {
    let [above, below] = joins.map(|j| j && gap == 0.);
    let inset = match mark {
        Mark::Fill { inset, .. } | Mark::Outline { inset, .. } | Mark::Underline { inset, .. } => {
            inset
        }
        Mark::Edge { .. } => 0.,
    };
    let corner = match mark {
        Mark::Fill { corner, .. } | Mark::Outline { corner, .. } => corner,
        _ => 0.,
    };
    let part = div()
        .absolute()
        .left(px(inset))
        .right(px(inset))
        .top(px(gap / 2.))
        .bottom(px(gap / 2.))
        .bg(fill)
        .when(!above, |d| d.rounded_t(px(corner)))
        .when(!below, |d| d.rounded_b(px(corner)));
    let Some(line) = line else { return part };
    match mark {
        Mark::Fill { .. } => part,
        Mark::Edge { width } => part.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(width))
                .bg(line),
        ),
        Mark::Underline { width, .. } => part.child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(width))
                .bg(line),
        ),
        Mark::Outline { width, .. } => part
            .border_x(px(width))
            .when(!above, |d| d.border_t(px(width)))
            .when(!below, |d| d.border_b(px(width)))
            .border_color(line),
    }
}
/// The height of a row. No theme lets the icons or letters of two rows touch.
pub fn row_height(density: i8) -> f32 {
    let t = look().theme;
    let step = match density {
        -1 => -4.,
        1 => 8.,
        _ => 0.,
    };
    (t.list.row + step).max(t.list.icon.max((t.name_size * 1.2).ceil()) + 2.) + t.list.gap
}
/// The window behind everything, which one theme lets fade along the way.
pub fn background() -> Background {
    let t = look();
    match t.fade {
        Some([middle, _]) => linear_gradient(
            180.,
            linear_color_stop(t.window, 0.),
            linear_color_stop(middle, 1.),
        ),
        None => t.window.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn text_can_be_read_in_every_theme() {
        for (id, theme) in all().enumerate() {
            assert_eq!(index(theme.name), Some(id));
            for t in [false, true].map(|dark| resolve(id, dark, false)) {
                let window = part(t.window, 1.);
                let list = over(t.list, window);
                let bar = over(t.bar, window);
                let side = over(t.sidebar, window);
                for (ink, on) in [
                    (t.ink, list),
                    (t.ink, t.panel),
                    (t.ink, over(t.idle, list)),
                    (t.ink, over(t.hover, list)),
                    (t.ink, bar),
                    (t.ink, t.stripe.unwrap_or(list)),
                    (t.ink, t.card.unwrap_or(list)),
                    (t.chosen, over(t.selection, list)),
                    (t.side_ink, side),
                    (t.side_chosen, over(t.side_selection, side)),
                ] {
                    let ratio = contrast(over(ink, on), on);
                    assert!(ratio >= 4.5, "{} {ink:?} on {on:?}: {ratio}", theme.name);
                }
                // Found's own look takes these from the system's colors.
                if id == 0 {
                    continue;
                }
                for (ink, on, needed) in [
                    (t.soft, list, 4.5),
                    (t.soft, over(t.idle, list), 4.5),
                    (t.soft, over(t.hover, list), 4.5),
                    (t.soft, bar, 4.5),
                    (t.soft, t.stripe.unwrap_or(list), 4.5),
                    (t.soft, t.card.unwrap_or(list), 4.5),
                    (t.chosen_soft, over(t.selection, list), 4.5),
                    (t.side_soft, side, 4.5),
                    (t.accent, list, 3.),
                    (t.side_icon, side, 3.),
                ] {
                    let ratio = contrast(over(ink, on), on);
                    assert!(ratio >= needed, "{} {ink:?} on {on:?}: {ratio}", theme.name);
                }
            }
        }
    }
    #[::core::prelude::v1::test]
    fn a_picked_color_gives_way_only_when_it_has_to() {
        let (white, black) = (rgb(0xFFFFFF), rgb(0x000000));
        assert_eq!(Look::legible(rgb(0x0000FF), white, black), rgb(0x0000FF));
        let yellow = Look::legible(rgb(0xFFFF00), white, black);
        assert!(contrast(yellow, white) >= 2.5 && yellow != black);
    }
}
