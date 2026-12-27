//! Minimal, and with one strong idea each.
use super::*;

/// What these share: opaque, flat, and with buttons that stay out of the way.
const FLAT: Theme = Theme {
    chrome: Chrome {
        group: Group::Minimal,
        tools: ToolStyle::Bare,
        gradient: 0,
        ..FOUND.chrome
    },
    glass: false,
    modern: false,
    ..FOUND
};
const fn square(inset: f32) -> Mark {
    Mark::Fill { inset, corner: 0. }
}
const fn weight(w: f32) -> FontWeight {
    FontWeight(w)
}

pub(super) static THEMES: &[Theme] = &[
    Theme {
        name: "Inkwell",
        idea: "A sidebar dipped in ultramarine, beside plain white paper.",
        colors: [
            Colors {
                window: 0xFFFFFF_FF,
                sidebar: 0x1B2FD0_FF,
                list: 0xFFFFFF_FF,
                bar: 0xFFFFFF_FF,
                stripe: 0,
                card: 0,
                ink: 0x10132B_FF,
                ink_soft: 0x555A78_FF,
                ink_faint: 0x767A94_FF,
                line: 0xDFE1EE_FF,
                accent: 0x1B2FD0_FF,
                selection: 0x1B2FD0_FF,
                selection_ink: 0xFFFFFF_FF,
                selection_ink_soft: 0xDDE1FF_FF,
                selection_mark: 0x1B2FD0_FF,
                selection_idle: 0xDDE1FA_FF,
                hover: 0x1B2FD0_10,
                sidebar_ink: 0xFFFFFF_FF,
                sidebar_ink_soft: 0xC9CFFF_FF,
                sidebar_icon: 0xFFFFFF_FF,
                sidebar_selection: 0xFFFFFF_FF,
                sidebar_selection_ink: 0x1B2FD0_FF,
            },
            Colors {
                window: 0x0B0D1C_FF,
                sidebar: 0x2236D8_FF,
                list: 0x0B0D1C_FF,
                bar: 0x0B0D1C_FF,
                stripe: 0,
                card: 0,
                ink: 0xECEEFF_FF,
                ink_soft: 0xA2A7C9_FF,
                ink_faint: 0x747AA4_FF,
                line: 0x252A4A_FF,
                accent: 0x8E9CFF_FF,
                selection: 0x2236D8_FF,
                selection_ink: 0xFFFFFF_FF,
                selection_ink_soft: 0xDDE1FF_FF,
                selection_mark: 0xFFFFFF_FF,
                selection_idle: 0x222A5C_FF,
                hover: 0x8E9CFF_18,
                sidebar_ink: 0xFFFFFF_FF,
                sidebar_ink_soft: 0xCDD3FF_FF,
                sidebar_icon: 0xFFFFFF_FF,
                sidebar_selection: 0x0B0D1C_FF,
                sidebar_selection_ink: 0xFFFFFF_FF,
            },
        ],
        family: "Futura",
        details: SYSTEM,
        name_size: 14.,
        name_weight: weight(500.),
        folder_weight: weight(500.),
        detail_size: 11.5,
        chrome: Chrome {
            tabs: TabStyle::Underline,
            folder: Some(dipped),
            sidebar_width: 200.,
            ..FLAT.chrome
        },
        side: Side {
            icons: Icons::Filled,
            icon: 14.,
            row: 32.,
            size: 14.,
            weight: weight(500.),
            header: 11.,
            header_weight: weight(500.),
            mark: Mark::Fill {
                inset: 0.,
                corner: 3.,
            },
        },
        list: List {
            row: 32.,
            gap: 0.,
            icon: 20.,
            lines: false,
            mark: square(0.),
        },
        grid: Grid {
            mark: GridMark::Cell,
            size: 13.,
            corner: 3.,
            label_corner: 3.,
            ..FOUND.grid
        },
        bar: Bar {
            height: 30.,
            line: false,
            slash: true,
            step_corner: 3.,
            ..FOUND.bar
        },
        quick: 90,
        standard: 160,
        travel: 24.,
        ..FLAT
    },
    Theme {
        name: "Poster",
        idea: "A Swiss poster: a strict grid of hairlines, and one red.",
        colors: [
            Colors {
                window: 0xFFFFFF_FF,
                sidebar: 0xFFFFFF_FF,
                list: 0xFFFFFF_FF,
                bar: 0xFFFFFF_FF,
                stripe: 0,
                card: 0,
                ink: 0x111111_FF,
                ink_soft: 0x595959_FF,
                ink_faint: 0x808080_FF,
                line: 0x111111_30,
                accent: 0xCC001B_FF,
                selection: 0xD8001D_FF,
                selection_ink: 0xFFFFFF_FF,
                selection_ink_soft: 0xFFFFFF_FF,
                selection_mark: 0xD8001D_FF,
                selection_idle: 0xE9E9E9_FF,
                hover: 0x111111_0E,
                sidebar_ink: 0x111111_FF,
                sidebar_ink_soft: 0x595959_FF,
                sidebar_icon: 0x111111_FF,
                sidebar_selection: 0xFFFFFF_00,
                sidebar_selection_ink: 0xD8001D_FF,
            },
            Colors {
                window: 0x141414_FF,
                sidebar: 0x141414_FF,
                list: 0x141414_FF,
                bar: 0x141414_FF,
                stripe: 0,
                card: 0,
                ink: 0xF4F4F4_FF,
                ink_soft: 0xA8A8A8_FF,
                ink_faint: 0x828282_FF,
                line: 0xF4F4F4_33,
                accent: 0xFF7A82_FF,
                selection: 0xD8001D_FF,
                selection_ink: 0xFFFFFF_FF,
                selection_ink_soft: 0xFFFFFF_FF,
                selection_mark: 0xFF4A55_FF,
                selection_idle: 0x333333_FF,
                hover: 0xF4F4F4_14,
                sidebar_ink: 0xF4F4F4_FF,
                sidebar_ink_soft: 0xA8A8A8_FF,
                sidebar_icon: 0xF4F4F4_FF,
                sidebar_selection: 0x141414_00,
                sidebar_selection_ink: 0xFF5A64_FF,
            },
        ],
        family: "Helvetica Neue",
        details: "Helvetica Neue",
        name_size: 13.5,
        name_weight: weight(400.),
        folder_weight: weight(700.),
        detail_size: 11.5,
        chrome: Chrome {
            tabs: TabStyle::Underline,
            heads: HeadStyle::Caps,
            folder: Some(poster),
            sidebar_width: 184.,
            ..FLAT.chrome
        },
        side: Side {
            icons: Icons::Filled,
            icon: 12.,
            row: 30.,
            size: 13.5,
            weight: weight(700.),
            header: 10.,
            header_weight: weight(400.),
            mark: Mark::Underline {
                inset: 0.,
                width: 2.,
            },
        },
        list: List {
            row: 30.,
            gap: 0.,
            icon: 18.,
            lines: true,
            mark: square(0.),
        },
        grid: Grid {
            mark: GridMark::Cell,
            size: 12.5,
            padding: 44.,
            gap: 0.,
            margin: 12.,
            corner: 0.,
            label_corner: 0.,
            ..FOUND.grid
        },
        bar: Bar {
            top: true,
            height: 30.,
            slash: true,
            step_corner: 0.,
            ..FOUND.bar
        },
        quick: 80,
        standard: 140,
        travel: 16.,
        ..FLAT
    },
    Theme {
        name: "Departures",
        idea: "A timetable on yellow: small narrow type, so hundreds of files fit.",
        colors: [
            Colors {
                window: 0xFFE014_FF,
                sidebar: 0xFFE014_FF,
                list: 0xFFE014_FF,
                bar: 0xFFE014_FF,
                stripe: 0,
                card: 0,
                ink: 0x111111_FF,
                ink_soft: 0x4A4306_FF,
                ink_faint: 0x736906_FF,
                line: 0x111111_38,
                accent: 0x111111_FF,
                selection: 0x111111_FF,
                selection_ink: 0xFFE014_FF,
                selection_ink_soft: 0xFFEE80_FF,
                selection_mark: 0xFFE014_FF,
                selection_idle: 0xDDBF00_FF,
                hover: 0x111111_12,
                sidebar_ink: 0x111111_FF,
                sidebar_ink_soft: 0x4A4306_FF,
                sidebar_icon: 0x111111_FF,
                sidebar_selection: 0x111111_FF,
                sidebar_selection_ink: 0xFFE014_FF,
            },
            Colors {
                window: 0x121212_FF,
                sidebar: 0x121212_FF,
                list: 0x121212_FF,
                bar: 0x121212_FF,
                stripe: 0,
                card: 0,
                ink: 0xFFE14A_FF,
                ink_soft: 0xB9A650_FF,
                ink_faint: 0x8F834A_FF,
                line: 0xFFE14A_2E,
                accent: 0xFFE14A_FF,
                selection: 0xFFE14A_FF,
                selection_ink: 0x121212_FF,
                selection_ink_soft: 0x3D3510_FF,
                selection_mark: 0x121212_FF,
                selection_idle: 0x3B3512_FF,
                hover: 0xFFE14A_16,
                sidebar_ink: 0xFFE14A_FF,
                sidebar_ink_soft: 0xB9A650_FF,
                sidebar_icon: 0xFFE14A_FF,
                sidebar_selection: 0xFFE14A_FF,
                sidebar_selection_ink: 0x121212_FF,
            },
        ],
        family: "Arial Narrow",
        details: "Arial Narrow",
        name_size: 12.5,
        name_weight: weight(400.),
        folder_weight: weight(700.),
        detail_size: 12.,
        compact: true,
        chrome: Chrome {
            tabs: TabStyle::Flat,
            heads: HeadStyle::Caps,
            folder: Some(flap),
            sidebar_width: 156.,
            ..FLAT.chrome
        },
        side: Side {
            icons: Icons::Filled,
            icon: 11.5,
            row: 19.,
            size: 12.5,
            weight: weight(700.),
            header: 10.,
            header_weight: weight(700.),
            mark: square(0.),
        },
        list: List {
            row: 17.,
            gap: 0.,
            icon: 14.,
            lines: true,
            mark: square(0.),
        },
        grid: Grid {
            mark: GridMark::Cell,
            size: 12.,
            padding: 24.,
            narrowest: 84.,
            gap: 2.,
            margin: 6.,
            corner: 0.,
            label_corner: 0.,
        },
        bar: Bar {
            height: 22.,
            size: 11.5,
            step_corner: 0.,
            ..FOUND.bar
        },
        quick: 0,
        standard: 60,
        travel: 0.,
        ..FLAT
    },
    Theme {
        name: "Folio",
        idea: "Tall rows, wide margins and one weight of type, like a page in a book.",
        colors: [
            Colors {
                window: 0xF5EEF1_FF,
                sidebar: 0xF5EEF1_FF,
                list: 0xF5EEF1_FF,
                bar: 0xF5EEF1_FF,
                stripe: 0,
                card: 0,
                ink: 0x5A0F2C_FF,
                ink_soft: 0x7A465B_FF,
                ink_faint: 0x8F6A7A_FF,
                line: 0x5A0F2C_24,
                accent: 0x5A0F2C_FF,
                selection: 0x5A0F2C_FF,
                selection_ink: 0xF9EFF3_FF,
                selection_ink_soft: 0xE9C9D5_FF,
                selection_mark: 0x5A0F2C_FF,
                selection_idle: 0xE4CFD7_FF,
                hover: 0x5A0F2C_10,
                sidebar_ink: 0x5A0F2C_FF,
                sidebar_ink_soft: 0x7A465B_FF,
                sidebar_icon: 0x5A0F2C_FF,
                sidebar_selection: 0xE4CFD7_FF,
                sidebar_selection_ink: 0x5A0F2C_FF,
            },
            Colors {
                window: 0x2B0A17_FF,
                sidebar: 0x2B0A17_FF,
                list: 0x2B0A17_FF,
                bar: 0x2B0A17_FF,
                stripe: 0,
                card: 0,
                ink: 0xF6D9E2_FF,
                ink_soft: 0xC499A8_FF,
                ink_faint: 0xA07585_FF,
                line: 0xF6D9E2_24,
                accent: 0xF6B8CA_FF,
                selection: 0xF6D9E2_FF,
                selection_ink: 0x2B0A17_FF,
                selection_ink_soft: 0x6A3447_FF,
                selection_mark: 0xF6B8CA_FF,
                selection_idle: 0x542438_FF,
                hover: 0xF6D9E2_12,
                sidebar_ink: 0xF6D9E2_FF,
                sidebar_ink_soft: 0xC499A8_FF,
                sidebar_icon: 0xF6D9E2_FF,
                sidebar_selection: 0x542438_FF,
                sidebar_selection_ink: 0xFCEBF0_FF,
            },
        ],
        family: "Baskerville",
        details: "Baskerville",
        name_size: 18.,
        name_weight: weight(400.),
        folder_weight: weight(400.),
        detail_size: 14.,
        margin: 18.,
        chrome: Chrome {
            tabs: TabStyle::Underline,
            folder: Some(bound),
            sidebar_width: 204.,
            ..FLAT.chrome
        },
        side: Side {
            icons: Icons::Outline,
            icon: 14.,
            row: 36.,
            size: 16.,
            weight: weight(400.),
            header: 13.,
            header_weight: weight(400.),
            mark: Mark::Fill {
                inset: 0.,
                corner: 2.,
            },
        },
        list: List {
            row: 48.,
            gap: 0.,
            icon: 24.,
            lines: false,
            mark: Mark::Fill {
                inset: 0.,
                corner: 2.,
            },
        },
        grid: Grid {
            mark: GridMark::Cell,
            size: 15.,
            padding: 48.,
            narrowest: 132.,
            gap: 12.,
            margin: 8.,
            corner: 2.,
            label_corner: 2.,
        },
        bar: Bar {
            height: 36.,
            size: 13.,
            line: false,
            step_corner: 2.,
            ..FOUND.bar
        },
        quick: 160,
        standard: 260,
        travel: 12.,
        ..FLAT
    },
];

/// A folder with an edge in the color of the page, which is seen only once the
/// row or the cell behind it is filled with the color of the folder. The wash
/// under it is too thin to see: gpui blends the edge with what lies next to it,
/// and next to nothing at all it would leave a dark line.
fn edged(page: u32, shapes: &str) -> String {
    format!(
        r##"<path fill="#{page:06x}" fill-opacity=".02" d="M0 0H100V100H0Z"/><g stroke="#{page:06x}" stroke-width="6" stroke-linejoin="round">{shapes}</g>"##
    )
}
/// The back with its tab, and a front in another color.
fn plain(back: u32, front: u32, page: u32) -> String {
    edged(
        page,
        &format!(
            r##"<path fill="#{back:06x}" d="M5 86V15H40L49 26H95V86Z"/><path fill="#{front:06x}" d="M5 36H95V86H5Z"/>"##
        ),
    )
}
fn dipped(dark: bool, _: bool) -> String {
    if dark {
        plain(0x5C6DFF, 0x8E9CFF, 0x0B0D1C)
    } else {
        plain(0x1B2FD0, 0x1B2FD0, 0xFFFFFF)
    }
}
/// The square is as red as a chosen row, which then shows through the folder.
fn poster(dark: bool, small: bool) -> String {
    let body = if dark { 0xF4F4F4 } else { 0x111111 };
    let square = if small {
        "M16 44H50V78H16Z"
    } else {
        "M16 52H42V78H16Z"
    };
    format!(
        r##"<path fill="#{body:06x}" d="M6 88V14H44V26H94V88Z"/><path fill="#d8001d" d="{square}"/>"##
    )
}
/// Split in the middle, as a flap on a departure board.
fn flap(dark: bool, _: bool) -> String {
    let [ink, page] = if dark {
        [0xFFE14A, 0x121212]
    } else {
        [0x111111, 0xFFE014]
    };
    edged(
        page,
        &format!(r##"<path fill="#{ink:06x}" d="M5 87V13H46V25H95V87Z"/><path d="M5 56H95"/>"##),
    )
}
fn bound(dark: bool, _: bool) -> String {
    if dark {
        plain(0xB0647F, 0xF6D9E2, 0x2B0A17)
    } else {
        plain(0xA24A6B, 0x5A0F2C, 0xF5EEF1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What was chosen for a theme is what is seen: nothing here is so faint
    /// that it has to be darkened or lightened to be read.
    #[::core::prelude::v1::test]
    fn colors_stay_as_they_were_chosen() {
        for theme in THEMES {
            let id = index(theme.name).unwrap();
            for dark in [false, true] {
                let look = resolve(id, dark, false, Touches::default());
                let c = &theme.colors[usize::from(dark)];
                for (what, chosen, seen) in [
                    ("ink", c.ink, look.ink),
                    ("ink_soft", c.ink_soft, look.soft),
                    ("ink_faint", c.ink_faint, look.faint),
                    ("accent", c.accent, look.accent),
                    ("accent as text", c.accent, look.accent_text),
                    ("selection_ink", c.selection_ink, look.chosen),
                    ("selection_ink_soft", c.selection_ink_soft, look.chosen_soft),
                    ("sidebar_ink", c.sidebar_ink, look.side_ink),
                    ("sidebar_ink_soft", c.sidebar_ink_soft, look.side_soft),
                    ("sidebar_icon", c.sidebar_icon, look.side_icon),
                    (
                        "sidebar_selection_ink",
                        c.sidebar_selection_ink,
                        look.side_chosen,
                    ),
                ] {
                    assert!(
                        rgba(chosen) == seen,
                        "{} {dark} {what}: {seen:?}",
                        theme.name
                    );
                }
            }
        }
    }
    /// A folder as red, blue or black as its chosen row would be lost on it.
    #[::core::prelude::v1::test]
    fn folders_are_seen_on_a_chosen_row() {
        for theme in THEMES {
            for dark in [false, true] {
                let c = &theme.colors[usize::from(dark)];
                let under = rgba(c.selection);
                let shape = theme.chrome.folder.unwrap()(dark, true);
                // The colors in the drawing, written as #rrggbb.
                let best = shape
                    .split('#')
                    .skip(1)
                    .map(|rest| rgb(u32::from_str_radix(&rest[..6], 16).unwrap()))
                    .map(|color| contrast(color, under))
                    .fold(0., f32::max);
                assert!(best >= 3., "{} {dark}: {best}", theme.name);
            }
        }
    }
}
