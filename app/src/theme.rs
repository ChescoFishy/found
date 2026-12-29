//! How Found looks. A theme states its traits; `Look` is one of them worked out
//! for light or for dark, ready for a row to read while it is drawn. Files
//! carry the color, everything around them stays quiet.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

mod adjust;
#[cfg(test)]
mod checks;
mod custom;
pub use custom::{COLORS, Preset, SWATCHES};
mod folders;
mod motion;
mod options;
mod picker;
mod sample;
mod sets;
mod shapes;
mod share;
mod table;
pub use folders::folder;
pub use motion::*;
pub use options::{Dividers, Rows, STEPS, Touches, level_at, pill, raised, round};
pub use picker::Picker;
pub use shapes::*;

const SYSTEM: &str = ".SystemUIFont";
const ROUNDED: &str = ".AppleSystemUIFontRounded";
pub const MONO: &str = "Menlo";
// gpui finds fonts by family, and the narrow and wide cuts of the system's own
// have none. These come with macOS and are the closest in color and width.
const CONDENSED: &str = "Avenir Next Condensed";
const EXPANDED: &str = "Verdana";

/// How a chosen row is marked. Insets keep the filled part from the sides.
#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Fill { inset: f32, corner: f32 },
    Outline { inset: f32, corner: f32, width: f32 },
    Underline { inset: f32, width: f32 },
}
impl Mark {
    pub fn inset(self) -> f32 {
        match self {
            Self::Fill { inset, .. }
            | Self::Outline { inset, .. }
            | Self::Underline { inset, .. } => inset,
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum GridMark {
    /// A soft plate behind the picture and a filled label under it.
    Plate,
    /// A gray plate, even when the label has the accent color.
    NeutralPlate,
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
/// Which row of the picker a theme stands in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    /// As macOS draws its own windows.
    System,
    /// Flat and quiet, made for working all day.
    Minimal,
    /// With a world of its own.
    Crafted,
}
impl Group {
    pub const ALL: [Self; 3] = [Self::System, Self::Minimal, Self::Crafted];
    pub fn title(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Minimal => "Minimal",
            Self::Crafted => "Crafted",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum TabStyle {
    /// Round, in a round tray.
    Capsule,
    /// Flat plates side by side, as in an editor.
    Flat,
    /// Only names, the open one with a line under it.
    Underline,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum ToolStyle {
    /// Raised where the theme is `modern`, and otherwise on a soft tray.
    Tray,
    /// Bare symbols; only hovering shows where a button ends.
    Bare,
    /// A thin line around each group.
    Outline,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum HeadStyle {
    Plain,
    /// Small capitals, spaced out: sidebar sections and column titles.
    Caps,
}
/// Layout of the file window, independent of the palette. Every theme takes the
/// rest from `FOUND.chrome`, so a new trait needs a value only there.
pub struct Chrome {
    pub group: Group,
    pub tabs: TabStyle,
    pub tools: ToolStyle,
    pub heads: HeadStyle,
    /// How round tabs, tool groups and the search field are, in the styles that
    /// are not all round.
    pub corner: f32,
    /// Key of the theme's own compiled folder drawing (defined in `svg_art.rs`
    /// and compiled at build time). Without it macOS's folders stay.
    pub folder: Option<&'static str>,
    pub sidebar_width: f32,
    pub glass_tools: bool,
    pub large_places: bool,
    /// Disks and iCloud Drive keep out of the accent color.
    pub gray_disks: bool,
    pub single_tab: bool,
    /// Zero keeps the status in the same row as the path.
    pub status_height: f32,
    /// A table with a tinted header and stripes through the empty space.
    pub table: bool,
    pub gradient: u8,
}
pub struct Theme {
    pub chrome: Chrome,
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
    /// As macOS 27 draws its own windows: the system's accent, only the sidebar
    /// lets the desktop through, raised toolbar buttons.
    pub modern: bool,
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
/// Found and Lumen share this layout and motion. Lumen overrides only the palette and description.
const FOUND: Theme = Theme {
    name: "Found",
    chrome: Chrome {
        group: Group::System,
        tabs: TabStyle::Capsule,
        tools: ToolStyle::Tray,
        heads: HeadStyle::Plain,
        corner: 6.,
        folder: None,
        sidebar_width: settings::DEFAULT_SIDEBAR,
        glass_tools: false,
        large_places: false,
        gray_disks: false,
        single_tab: true,
        status_height: 0.,
        table: false,
        gradient: 4,
    },
    idea: "Quiet and native; the files bring the color.",
    colors: [
        Colors {
            window: 0xF6F6F6_99,
            sidebar: 0xF0F0F1_80,
            list: 0xFFFFFF_FF,
            bar: 0xF6F6F6_FF,
            stripe: 0x000000_09,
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
            window: 0x282828_99,
            sidebar: 0x2B2B2D_80,
            list: 0x1E1E1E_FF,
            bar: 0x282828_FF,
            stripe: 0xFFFFFF_0A,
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
    folder_weight: FontWeight::MEDIUM,
    detail_size: 12.,
    compact: false,
    glass: true,
    modern: true,
    margin: 0.,
    corner: 0.,
    outlined: false,
    side: Side {
        icons: Icons::Outline,
        icon: 14.,
        row: 28.,
        size: 13.,
        weight: FontWeight::NORMAL,
        header: 11.,
        header_weight: FontWeight::SEMIBOLD,
        mark: Mark::Fill {
            inset: 0.,
            corner: 8.,
        },
    },
    list: List {
        row: 28.,
        gap: 0.,
        icon: 20.,
        lines: false,
        mark: Mark::Fill {
            inset: 8.,
            corner: 8.,
        },
    },
    grid: Grid {
        mark: GridMark::Plate,
        size: 12.,
        padding: 36.,
        narrowest: 116.,
        gap: 8.,
        margin: 14.,
        corner: 12.,
        label_corner: 6.,
    },
    bar: Bar {
        top: false,
        height: 32.,
        margin: 0.,
        corner: 0.,
        line: true,
        outlined: false,
        size: 11.,
        plates: false,
        slash: false,
        step_corner: 6.,
    },
    quick: 140,
    standard: 220,
    curve: [0.2, 0.85, 0.25, 1.],
    travel: 32.,
};
pub fn all() -> impl Iterator<Item = &'static Theme> {
    std::iter::once(&FOUND)
        .chain(&table::THEMES)
        .chain(sets::all())
}
/// In the order they are offered. An index is saved, so new ones go last in `all`.
pub fn listed() -> impl Iterator<Item = (usize, &'static Theme)> {
    groups().flat_map(|(_, themes)| themes)
}
/// The themes of each group that has any.
pub fn groups() -> impl Iterator<Item = (Group, Vec<(usize, &'static Theme)>)> {
    Group::ALL
        .into_iter()
        .map(|group| {
            let of = |t: &(usize, &'static Theme)| t.1.chrome.group == group;
            (group, all().enumerate().filter(of).collect::<Vec<_>>())
        })
        .filter(|(_, themes)| !themes.is_empty())
}
pub fn index(name: &str) -> Option<usize> {
    all().position(|t| t.name.eq_ignore_ascii_case(name))
}

pub struct Look {
    pub id: usize,
    pub dark: bool,
    pub(super) contrast: bool,
    pub theme: &'static Theme,
    pub window: Rgba,
    pub sidebar: Rgba,
    pub list: Rgba,
    pub bar: Rgba,
    pub stripe: Option<Rgba>,
    pub row_line: Option<Rgba>,
    pub card: Option<Rgba>,
    pub ink: Rgba,
    /// Dates, sizes, extensions, status.
    pub soft: Rgba,
    /// Marks that carry no text.
    pub faint: Rgba,
    /// Around things that float, and inside of controls.
    pub line: Rgba,
    /// Between the parts of the window.
    pub divider: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    /// The accent as the ground of words, and those words. It is a shade darker
    /// where white is almost readable on the accent, as on the blue of macOS.
    pub accent_fill: Rgba,
    pub on_accent: Rgba,
    pub accent_hover: Rgba,
    /// Push and pull arrows in Changes, independent of the chosen accent.
    pub git_arrow: Rgba,
    /// Lines that Git says are new. Those that are gone have `danger`.
    pub added: Rgba,
    pub danger: Rgba,
    pub warning: Rgba,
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
    pub tool: Rgba,
    pub field: Rgba,
    pub side_ink: Rgba,
    pub side_soft: Rgba,
    pub side_icon: Rgba,
    pub side_selection: Rgba,
    pub side_chosen: Rgba,
    pub side_mark: Rgba,
    /// Where gradients begin or end; the other end is the plain color.
    side_top: Rgba,
    head_top: Rgba,
    bar_end: Rgba,
    chosen_fill: Background,
    /// The options in force, the theme's own where none was chosen.
    pub bar_shown: bool,
    pub pill_path: bool,
    pub rows: Rows,
    pub row_contrast: u8,
    pub dividers: Dividers,
    pub gradient: u8,
    pub tabs: TabStyle,
    pub tools: ToolStyle,
}
pub fn part(color: Rgba, alpha: f32) -> Rgba {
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
fn resolve(id: usize, dark: bool, contrast: bool, touches: Touches) -> Look {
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
        contrast,
        theme,
        window,
        sidebar: rgba(c.sidebar),
        list,
        bar: rgba(c.bar),
        stripe: paint(c.stripe),
        row_line: None,
        card: paint(c.card),
        ink: rgba(c.ink),
        soft: strong(c.ink_soft, c.ink),
        faint: strong(c.ink_faint, c.ink_soft),
        line: strong(c.line, c.ink_soft),
        divider: rgba(0),
        accent: rgba(c.accent),
        accent_text: rgba(c.accent),
        accent_fill: rgba(c.accent),
        on_accent: rgba(c.ink),
        accent_hover: rgba(c.accent),
        git_arrow: rgba(FOUND.colors[usize::from(dark)].accent),
        added: if dark { rgb(0x7FD99A) } else { rgb(0x1A7F37) },
        danger: if dark { rgb(0xFF8989) } else { rgb(0xBA202B) },
        warning: rgb(0xFFB800),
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
        tool: match (theme.modern, dark) {
            (true, false) => rgba(0xFFFFFF_FF),
            (true, true) if theme.chrome.glass_tools => rgb(0x474747),
            (true, true) if id == 0 => rgb(0x3C3C3C),
            (true, true) => rgb(0x363A42),
            (false, false) => rgba(0x000000_0D),
            (false, true) => rgba(0xFFFFFF_17),
        },
        field: if dark {
            rgba(0x000000_40)
        } else {
            rgba(0xFFFFFF_E0)
        },
        side_ink: rgba(c.sidebar_ink),
        side_soft: strong(c.sidebar_ink_soft, c.sidebar_ink),
        side_icon: rgba(c.sidebar_icon),
        side_selection: rgba(c.sidebar_selection),
        side_chosen: rgba(c.sidebar_selection_ink),
        side_mark: rgba(c.selection_mark),
        side_top: rgba(c.sidebar),
        head_top: rgba(0),
        bar_end: rgba(c.bar),
        chosen_fill: rgba(c.selection).into(),
        bar_shown: true,
        pill_path: false,
        rows: Rows::Plain,
        row_contrast: 0,
        dividers: Dividers::Soft,
        gradient: 0,
        tabs: touches.tabs.unwrap_or(theme.chrome.tabs),
        tools: touches.tools.unwrap_or(theme.chrome.tools),
    };
    if list.a < 0.01 {
        look.panel = part(window, 1.)
    }
    if theme.modern
        && (touches.accent.is_none() || touches.selection.is_none())
        && let Some([accent, selection]) = platform::accent(dark)
    {
        (look.accent, look.mark, look.side_icon, look.side_mark) = (accent, accent, accent, accent);
        if dark {
            look.side_icon = vivid(accent)
        }
        look.selection = selection;
    }
    look.touch(touches);
    // A theme can do without lines between its parts, but a dialog over the
    // page or a box around a key would not be seen.
    if look.line.a == 0. {
        look.line = part(look.ink, 0.16)
    }
    look.balance_contrast(touches.accent.is_some());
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
/// Preserve the original hue where possible. Resolve once per appearance,
/// after macOS has supplied its accent and selection colors.
pub fn readable(color: Rgba, surfaces: &[Rgba], minimum: f32) -> Rgba {
    let mut bgs = smallvec::SmallVec::<[f32; 16]>::with_capacity(surfaces.len());
    let mut ok = true;
    for &bg in surfaces {
        let bg_l = luminance(bg);
        bgs.push(bg_l);
        if ok && ratio(luminance(over(color, bg)), bg_l) < minimum {
            ok = false;
        }
    }
    if ok {
        return color;
    }
    let end = if ratio(0., bgs[0]) > ratio(1., bgs[0]) {
        rgb(0)
    } else {
        rgb(0xFFFFFF)
    };
    let start = over(color, surfaces[0]);
    (1..=100)
        .map(|step| over(part(end, step as f32 / 100.), start))
        .find(|&ink| {
            // `over` always returns an opaque color (`a == 1.0`), so `over(ink, bg) == ink`.
            let ink_l = luminance(ink);
            bgs.iter().all(|&bg_l| ratio(ink_l, bg_l) >= minimum)
        })
        .unwrap_or(end)
}

pub fn foreground(bg: Rgba) -> Rgba {
    let l = luminance(bg);
    if ratio(0., l) > ratio(1., l) {
        rgb(0)
    } else {
        rgb(0xFFFFFF)
    }
}

impl Look {
    fn balance_contrast(&mut self, custom_accent: bool) {
        // Check glass against the desktop color that reduces contrast most.
        let window = over(self.window, if self.dark { rgb(0xFFFFFF) } else { rgb(0) });
        let list = over(self.list, window);
        let bar = over(self.bar, window);
        let side = over(self.sidebar, window);
        let sides = [side, over(self.side_top, window)];
        let side_selected = sides.map(|bg| over(self.side_selection, bg));
        let head = over(
            self.head_top,
            if self.theme.modern {
                over(self.toolbar_base(), window)
            } else {
                window
            },
        );
        let selected = over(self.selection, list);
        let mut surfaces = smallvec::SmallVec::<[Rgba; 16]>::from_iter([
            list,
            window,
            bar,
            self.panel,
            head,
            over(self.bar_end, window),
            over(self.hover, list),
            over(self.idle, list),
            over(self.button, self.panel),
            over(self.hover, self.panel),
            self.stripe.map_or(list, |c| over(c, list)),
            self.card.map_or(list, |c| over(c, list)),
        ]);
        // Without a plate under them, tabs and tools stand on the window itself.
        let plain = self.tabs != TabStyle::Capsule || self.tools != ToolStyle::Tray;
        if plain {
            for ground in [window, head] {
                let strip = over(self.button, ground);
                surfaces.extend([over(self.hover, ground), strip, over(self.hover, strip)])
            }
        }
        self.ink = readable(self.ink, &surfaces, 4.5);
        if plain {
            self.ink = readable(self.ink, &[over(self.pressed, head)], 4.5)
        }
        self.side_chosen = readable(self.side_chosen, &side_selected, 4.5);
        self.soft = readable(self.soft, &surfaces, 4.5);
        self.faint = readable(self.faint, &surfaces, 3.);
        self.side_ink = readable(self.side_ink, &sides, 4.5);
        self.side_soft = readable(self.side_soft, &sides, 4.5);
        self.side_icon = readable(self.side_icon, &sides, 3.);
        self.chosen = readable(self.chosen, &[selected], 4.5);
        self.chosen_soft = readable(self.chosen_soft, &[selected], 4.5);
        self.accent = readable(self.accent, &[list, bar, self.panel, window], 3.);
        if custom_accent || self.theme.modern {
            self.mark = self.accent;
        }
        self.side_mark = readable(self.side_mark, &side_selected, 3.);
        let white = rgb(0xFFFFFF);
        let darker = |step: u8| over(part(rgb(0), f32::from(step) / 50.), self.accent);
        // Black on a strong color looks out of place, so it is only for those
        // that are light.
        (self.accent_fill, self.on_accent) = if contrast(white, self.accent) >= 3. {
            let fill = (0..50).map(darker).find(|&c| contrast(white, c) >= 4.5);
            (fill.unwrap_or(self.accent), white)
        } else {
            (self.accent, rgb(0))
        };
        // Move the fill away from its label so hovering never dims the text.
        let tint = if self.on_accent == rgb(0) {
            rgb(0xFFFFFF)
        } else {
            rgb(0)
        };
        self.accent_hover = over(part(tint, 0.12), self.accent_fill);
        self.accent_text = readable(
            self.accent,
            &[
                self.panel,
                over(self.pressed, self.panel),
                over(self.hover, self.panel),
                list,
                // What was looked for is marked with it in the list.
                over(self.hover, list),
                over(self.idle, list),
                bar,
                over(self.hover, bar),
            ],
            4.5,
        );
        let git_surfaces = [
            list,
            over(self.hover, list),
            over(self.idle, list),
            self.stripe.map_or(list, |c| over(c, list)),
            self.card.map_or(list, |c| over(c, list)),
            self.panel,
            over(self.hover, self.panel),
            bar,
        ];
        self.git_arrow = readable(self.git_arrow, &git_surfaces, 4.5);
        self.added = readable(self.added, &git_surfaces, 4.5);
        self.danger = readable(
            self.danger,
            &[
                self.panel,
                over(self.button, self.panel),
                over(self.pressed, self.panel),
                bar,
            ],
            4.5,
        );
        self.warning = readable(
            self.warning,
            &[self.panel, over(self.hover, self.panel)],
            3.,
        );
    }

    /// A white switch thumb disappears on very light accents, including Broadside's white.
    pub fn switch_thumb(&self) -> Rgba {
        let white = rgb(0xFFFFFF);
        if contrast(white, self.accent) >= 3. {
            white
        } else {
            self.on_accent
        }
    }

    /// The name of a file or folder in a list.
    pub fn weight(&self, folder: bool) -> FontWeight {
        if folder {
            self.theme.folder_weight
        } else {
            self.theme.name_weight
        }
    }
    /// The letters of a name that were looked for.
    pub fn found(&self, chosen: bool) -> HighlightStyle {
        // These come in one weight, and a color alone is easy to miss.
        let single = ["Monaco", "Geneva", "DIN Alternate"].contains(&self.theme.family);
        let line = UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        };
        HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            underline: single.then_some(line),
            // On the selection the accent could not be told from it.
            color: (!chosen).then(|| self.accent_text.into()),
            ..Default::default()
        }
    }
    /// The color of someone's own choosing where it can be seen, and otherwise
    /// as little nearer to `ink` as it takes.
    pub fn legible(color: Rgba, on: Rgba, ink: Rgba) -> Rgba {
        let on_l = luminance(on);
        (0..=10)
            .map(|step| over(part(ink, step as f32 / 10.), color))
            .find(|c| ratio(luminance(*c), on_l) >= 3.)
            .unwrap_or(ink)
    }
    pub fn tool_ink(&self, enabled: bool) -> Rgba {
        match (self.theme.chrome.glass_tools && self.dark, enabled) {
            (true, true) => rgb(0xFFFFFF),
            (true, false) if !self.contrast => rgb(0x7A7A7A),
            (_, true) => self.ink,
            (_, false) => self.faint,
        }
    }
    pub fn toolbar_base(&self) -> Rgba {
        if self.theme.chrome.glass_tools && self.dark {
            rgb(0x2A2A2A)
        } else {
            self.bar
        }
    }
    pub fn toolbar(&self) -> f32 {
        if self.theme.compact { 43. } else { 52. }
    }
}
fn luminance(c: Rgba) -> f32 {
    let linear = |v: f32| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}
fn ratio(x: f32, y: f32) -> f32 {
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
fn contrast(a: Rgba, b: Rgba) -> f32 {
    ratio(luminance(a), luminance(b))
}

/// The theme, whether it is dark, whether macOS asks for more contrast.
type Key = (usize, bool, bool, Touches);
thread_local! {
    static LOOKS: RefCell<HashMap<Key, Rc<Look>>> = RefCell::default();
    static CURRENT: RefCell<Option<Rc<Look>>> = const { RefCell::new(None) };
}
pub fn reset_cache() {
    LOOKS.with_borrow_mut(HashMap::clear);
}
pub(super) fn get_with_contrast(
    id: usize,
    dark: bool,
    contrast: bool,
    touches: Touches,
) -> Rc<Look> {
    LOOKS.with_borrow_mut(|all| {
        // Sliders and custom colors can produce arbitrarily many combinations.
        // Keep enough room for every theme across all slider steps without thrashing.
        if all.len() >= 256 {
            all.clear();
        }
        all.entry((id, dark, contrast, touches))
            .or_insert_with(|| Rc::new(resolve(id, dark, contrast, touches)))
            .clone()
    })
}
pub fn get(id: usize, dark: bool, touches: Touches) -> Rc<Look> {
    get_with_contrast(id, dark, platform::more_contrast(), touches)
}
/// The look of the window being drawn.
pub fn look() -> Rc<Look> {
    CURRENT
        .with_borrow(Clone::clone)
        .unwrap_or_else(|| get(0, false, Touches::default()))
}
/// Whether everything of Found is light or dark, whatever macOS is set to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}
impl Appearance {
    /// These are commands too.
    pub const ALL: [(Self, &str, &str); 3] = [
        (Self::System, "System", "circle.lefthalf.filled"),
        (Self::Light, "Light", "sun.max"),
        (Self::Dark, "Dark", "moon"),
    ];
    pub fn named(cmd: &str) -> Option<Self> {
        Self::ALL.iter().find(|a| a.1 == cmd).map(|a| a.0)
    }
    pub fn dark(self, system: bool) -> bool {
        match self {
            Self::System => system,
            Self::Light => false,
            Self::Dark => true,
        }
    }
    /// Menus, Quick Look and the buttons of a window are drawn by macOS, which
    /// has to be told. This is about the app, so it needs no window.
    pub fn tell(self, cx: &App) {
        thread_local!(static TOLD: Cell<Appearance> = const { Cell::new(Appearance::System) });
        if TOLD.replace(self) != self {
            cx.set_window_appearance(match self {
                Self::System => None,
                Self::Light => Some(WindowAppearance::Light),
                Self::Dark => Some(WindowAppearance::Dark),
            })
        }
    }
}
fn system_is_dark(w: &Window) -> bool {
    #[cfg(feature = "snapshots")]
    if snap::dark() {
        return true;
    }
    matches!(
        w.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}
/// Choose the look before drawing a window. Returns it.
pub fn apply(s: &Settings, trying: Option<usize>, w: &Window) -> Rc<Look> {
    let dark = s.appearance.dark(system_is_dark(w));
    let theme = trying.unwrap_or_else(|| s.theme_in(dark));
    let look = get(theme, dark, s.touches);
    CURRENT.replace(Some(look.clone()));
    folders::SCALE.set(w.scale_factor());
    look
}

/// The shape behind a chosen row. `joins` says whether the rows above and below
/// are chosen too: rows that touch become one shape.
pub fn plate(
    mark: Mark,
    gap: f32,
    fill: impl Into<Background>,
    line: Option<Rgba>,
    joins: [bool; 2],
) -> Div {
    let [above, below] = joins.map(|j| j && gap == 0.);
    let inset = mark.inset();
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
        .bg(fill.into())
        .when(!above, |d| d.rounded_t(px(corner)))
        .when(!below, |d| d.rounded_b(px(corner)));
    let Some(line) = line else { return part };
    match mark {
        Mark::Fill { .. } => part,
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
pub fn list_icon(zoom: f32) -> f32 {
    (look().theme.list.icon * zoom).round().max(12.)
}
pub fn name_size(zoom: f32) -> f32 {
    ((look().theme.name_size * zoom * 2.).round() / 2.).max(10.)
}
pub fn detail_size(zoom: f32) -> f32 {
    ((look().theme.detail_size * zoom * 2.).round() / 2.).max(9.)
}
/// The height of a row. No theme lets the icons or letters of two rows touch.
pub fn row_height_at(density: i8, zoom: f32) -> f32 {
    let t = look().theme;
    let step = match density {
        -1 => -4.,
        1 => 8.,
        _ => 0.,
    };
    let icon = (t.list.icon * zoom).round().max(12.);
    let name = ((t.name_size * zoom * 2.).round() / 2.).max(10.);
    ((t.list.row + step) * zoom)
        .round()
        .max(icon.max((name * 1.2).ceil()) + 2.)
        + t.list.gap
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A theme in every appearance: as it is, and with each option turned up.
    fn looks(id: usize) -> impl Iterator<Item = Look> {
        let full = Some(STEPS);
        let options = [
            Touches::default(),
            Touches {
                gradient: full,
                ..Default::default()
            },
            Touches {
                rows: Some(Rows::Alternating),
                contrast: full,
                gradient: full,
                ..Default::default()
            },
        ];
        options.into_iter().flat_map(move |touches| {
            [(false, false), (false, true), (true, false), (true, true)]
                .map(|(dark, strong)| resolve(id, dark, strong, touches))
        })
    }
    #[::core::prelude::v1::test]
    fn an_appearance_wins_over_the_system() {
        for system in [false, true] {
            assert_eq!(Appearance::System.dark(system), system);
            assert!(!Appearance::Light.dark(system) && Appearance::Dark.dark(system));
        }
        for (appearance, cmd, _) in Appearance::ALL {
            assert_eq!(Appearance::named(cmd), Some(appearance));
            assert_eq!(index(cmd), None, "a theme has the name of an appearance");
        }
    }
    #[::core::prelude::v1::test]
    fn every_theme_is_listed_once() {
        let mut ids: Vec<_> = listed().map(|(id, _)| id).collect();
        ids.sort();
        assert_eq!(ids, (0..all().count()).collect::<Vec<_>>());
    }
    #[::core::prelude::v1::test]
    fn saved_theme_numbers_are_stable() {
        let names = [
            "Found",
            "Greenbar",
            "Contact",
            "Drift",
            "Platform",
            "Celadon",
            "Cyanotype",
            "Herbarium",
            "Overprint",
            "Twilight",
            "Broadside",
            "Lumen",
            "Finder-like",
        ];
        for (id, name) in names.into_iter().enumerate() {
            assert_eq!(index(name), Some(id));
        }
        assert!(listed().any(|(id, theme)| id == 12 && theme.name == "Finder-like"));
        for dark in [false, true] {
            let t = resolve(12, dark, false, Touches::default());
            assert!(folder(&t, 16.).is_none());
            assert_eq!(t.rows, Rows::Alternating);
            assert_eq!(t.gradient, 0);
            assert_eq!(t.theme.list.row, 20.);
        }
    }
    #[::core::prelude::v1::test]
    fn text_can_be_read_in_every_theme() {
        for (id, theme) in all().enumerate() {
            assert_eq!(index(theme.name), Some(id));
            for t in looks(id) {
                let window = over(t.window, if t.dark { rgb(0xFFFFFF) } else { rgb(0) });
                let list = over(t.list, window);
                let bar = over(t.bar, window);
                let side = over(t.sidebar, window);
                let head = over(
                    t.head_top,
                    if theme.modern {
                        over(t.toolbar_base(), window)
                    } else {
                        window
                    },
                );
                for (ink, on) in [
                    (t.ink, list),
                    (t.ink, t.panel),
                    (t.ink, over(t.idle, list)),
                    (t.ink, over(t.hover, list)),
                    (t.ink, bar),
                    (t.ink, t.stripe.map_or(list, |c| over(c, list))),
                    (t.ink, t.card.map_or(list, |c| over(c, list))),
                    (t.chosen, over(t.selection, list)),
                    (t.side_ink, side),
                    (t.side_ink, over(t.side_top, window)),
                    (
                        t.side_chosen,
                        over(t.side_selection, over(t.side_top, window)),
                    ),
                    (t.ink, head),
                    (t.ink, over(t.tool, head)),
                    (t.ink, over(t.bar_end, window)),
                    (t.side_chosen, over(t.side_selection, side)),
                ] {
                    let ratio = contrast(over(ink, on), on);
                    assert!(ratio >= 4.5, "{} {ink:?} on {on:?}: {ratio}", theme.name);
                }
                for (ink, on, needed) in [
                    (t.soft, list, 4.5),
                    (t.soft, window, 4.5),
                    (t.soft, t.panel, 4.5),
                    (t.soft, over(t.button, t.panel), 4.5),
                    (t.faint, list, 3.),
                    (t.faint, t.panel, 3.),
                    (t.accent_text, t.panel, 4.5),
                    (t.accent_text, over(t.pressed, t.panel), 4.5),
                    (t.accent_text, list, 4.5),
                    (t.accent_text, bar, 4.5),
                    (t.danger, bar, 4.5),
                    (t.active_soft(), over(t.active_tint(), bar), 4.5),
                    (t.ink, over(t.active_tint(), bar), 4.5),
                    (t.danger, over(t.button, t.panel), 4.5),
                    (t.danger, over(t.pressed, t.panel), 4.5),
                    (t.warning, t.panel, 3.),
                    (t.warning, over(t.hover, t.panel), 3.),
                    (t.on_accent, t.accent_fill, 4.5),
                    // Only checkmarks and symbols stand on the accent itself.
                    (t.on_accent, t.accent, 3.),
                    (t.switch_thumb(), t.accent, 3.),
                    (t.on_accent, t.accent_hover, 4.5),
                    (t.soft, over(t.idle, list), 4.5),
                    (t.soft, over(t.hover, list), 4.5),
                    (t.soft, bar, 4.5),
                    (t.soft, t.stripe.map_or(list, |c| over(c, list)), 4.5),
                    (t.soft, t.card.map_or(list, |c| over(c, list)), 4.5),
                    (t.chosen_soft, over(t.selection, list), 4.5),
                    (t.side_soft, side, 4.5),
                    (t.side_soft, over(t.side_top, window), 4.5),
                    (t.side_icon, over(t.side_top, window), 3.),
                    (t.soft, over(t.bar_end, window), 4.5),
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
    fn system_colors_can_change_independently_of_appearance() {
        for dark in [false, true] {
            for color in [rgb(0xFFDD00), rgb(0x777777), rgb(0x001144)] {
                let mut t = resolve(0, dark, false, Touches::default());
                t.accent = color;
                t.selection = color;
                t.balance_contrast(false);
                assert!(contrast(t.chosen, color) >= 4.5);
                assert!(contrast(t.chosen_soft, color) >= 4.5);
                assert!(contrast(t.accent_text, t.panel) >= 4.5);
                assert!(contrast(t.on_accent, t.accent_hover) >= 4.5);
            }
        }
    }
    #[::core::prelude::v1::test]
    fn words_on_the_accent_are_white_unless_it_is_light() {
        let with = |color: u32| {
            let mut t = resolve(0, false, false, Touches::default());
            t.accent = rgb(color);
            t.balance_contrast(true);
            t
        };
        let blue = with(0x007AFF);
        assert_eq!(blue.on_accent, rgb(0xFFFFFF));
        // Darker, but not by more than it takes.
        assert!((4.5..4.8).contains(&contrast(blue.on_accent, blue.accent_fill)));
        let navy = with(0x001144);
        assert_eq!(
            (navy.accent_fill, navy.on_accent),
            (navy.accent, rgb(0xFFFFFF))
        );
        let mut yellow = resolve(0, true, false, Touches::default());
        yellow.accent = rgb(0xFFDD00);
        yellow.balance_contrast(true);
        assert_eq!(
            (yellow.accent_fill, yellow.on_accent),
            (yellow.accent, rgb(0))
        );
    }
    #[::core::prelude::v1::test]
    fn a_picked_color_gives_way_only_when_it_has_to() {
        let (white, black) = (rgb(0xFFFFFF), rgb(0x000000));
        assert_eq!(Look::legible(rgb(0x0000FF), white, black), rgb(0x0000FF));
        let yellow = Look::legible(rgb(0xFFFF00), white, black);
        assert!(contrast(yellow, white) >= 3. && yellow != black);
    }
}
