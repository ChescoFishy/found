//! Almost nothing but the files.
use super::*;

/// A second tab brings the tab strip with it. Until then the path is enough.
const QUIET: Theme = Theme {
    chrome: Chrome {
        group: Group::Minimal,
        tabs: TabStyle::Underline,
        tools: ToolStyle::Bare,
        single_tab: false,
        gradient: 0,
        ..FOUND.chrome
    },
    glass: false,
    modern: false,
    bar: Bar {
        line: false,
        ..FOUND.bar
    },
    ..FOUND
};

pub(super) static THEMES: &[Theme] = &[
    Theme {
        name: "Air",
        idea: "A single line marks the selected row.",
        colors: [
            Colors {
                window: 0xFFFFFF_FF,
                sidebar: 0xFFFFFF_FF,
                list: 0xFFFFFF_FF,
                bar: 0xFFFFFF_FF,
                stripe: 0,
                card: 0,
                ink: 0x191A1C_FF,
                ink_soft: 0x5C6063_FF,
                ink_faint: 0x7A7D80_FF,
                line: 0,
                accent: 0x292B2D_FF,
                selection: 0xDEE1E4_FF,
                selection_ink: 0x0D0D0F_FF,
                selection_ink_soft: 0x424446_FF,
                selection_mark: 0x292B2D_FF,
                selection_idle: 0xE9EBED_FF,
                hover: 0x17191B_0C,
                sidebar_ink: 0x353639_FF,
                sidebar_ink_soft: 0x616366_FF,
                sidebar_icon: 0x55585A_FF,
                sidebar_selection: 0xECEDEE_FF,
                sidebar_selection_ink: 0x191A1C_FF,
            },
            Colors {
                window: 0x141516_FF,
                sidebar: 0x141516_FF,
                list: 0x141516_FF,
                bar: 0x141516_FF,
                stripe: 0,
                card: 0,
                ink: 0xF1F2F3_FF,
                ink_soft: 0xB1B5B9_FF,
                ink_faint: 0x909397_FF,
                line: 0,
                accent: 0xE3E6E9_FF,
                selection: 0x3D4146_FF,
                selection_ink: 0xFFFFFF_FF,
                selection_ink_soft: 0xDADCDE_FF,
                selection_mark: 0xE3E6E9_FF,
                selection_idle: 0x2B2D30_FF,
                hover: 0xFFFFFF_10,
                sidebar_ink: 0xDADDE0_FF,
                sidebar_ink_soft: 0xA9AEB2_FF,
                sidebar_icon: 0xCDD0D4_FF,
                sidebar_selection: 0x2A2D2F_FF,
                sidebar_selection_ink: 0xF2F5F7_FF,
            },
        ],
        family: SYSTEM,
        details: SYSTEM,
        name_size: 14.,
        name_weight: FontWeight(400.),
        folder_weight: FontWeight(500.),
        detail_size: 12.,
        compact: false,
        chrome: Chrome {
            tabs: TabStyle::Underline,
            heads: HeadStyle::Plain,
            corner: 4.,
            folder: Some(air),
            sidebar_width: 206.,
            ..QUIET.chrome
        },
        side: Side {
            icons: Icons::Outline,
            icon: 14.,
            row: 32.,
            size: 13.,
            weight: FontWeight(400.),
            header: 11.,
            header_weight: FontWeight(600.),
            mark: Mark::Underline {
                inset: 0.,
                width: 1.,
            },
        },
        list: List {
            row: 32.,
            gap: 0.,
            icon: 20.,
            lines: false,
            mark: Mark::Underline {
                inset: 10.,
                width: 1.,
            },
        },
        grid: Grid {
            mark: GridMark::Cell,
            size: 13.,
            padding: 46.,
            narrowest: 122.,
            gap: 8.,
            margin: 14.,
            corner: 4.,
            label_corner: 4.,
        },
        bar: Bar {
            top: false,
            height: 32.,
            slash: true,
            size: 11.5,
            step_corner: 4.,
            ..QUIET.bar
        },
        quick: 85,
        standard: 155,
        travel: 6.,
        ..QUIET
    },
    Theme {
        name: "Index",
        idea: "Short rows with the path just above them.",
        colors: [
            Colors {
                window: 0xE1E6EB_FF,
                sidebar: 0xE1E6EB_FF,
                list: 0xFAFBFC_FF,
                bar: 0xECF0F3_FF,
                stripe: 0,
                card: 0,
                ink: 0x192432_FF,
                ink_soft: 0x47566A_FF,
                ink_faint: 0x647488_FF,
                line: 0x243651_12,
                accent: 0x264D74_FF,
                selection: 0x142F49_FF,
                selection_ink: 0xFFFFFF_FF,
                selection_ink_soft: 0xE4EBF3_FF,
                selection_mark: 0x264D74_FF,
                selection_idle: 0xDDE4EB_FF,
                hover: 0x263B51_0C,
                sidebar_ink: 0x2C3D50_FF,
                sidebar_ink_soft: 0x485B6E_FF,
                sidebar_icon: 0x405871_FF,
                sidebar_selection: 0xC3D0DE_FF,
                sidebar_selection_ink: 0x162C42_FF,
            },
            Colors {
                window: 0x10151B_FF,
                sidebar: 0x10151B_FF,
                list: 0x171D24_FF,
                bar: 0x202A35_FF,
                stripe: 0,
                card: 0,
                ink: 0xE8F0F6_FF,
                ink_soft: 0xB2C1D1_FF,
                ink_faint: 0x889FB4_FF,
                line: 0xB6C9E4_1C,
                accent: 0xB4D7FB_FF,
                selection: 0x185282_FF,
                selection_ink: 0xF8FBFF_FF,
                selection_ink_soft: 0xD3E8FE_FF,
                selection_mark: 0xB4D7FB_FF,
                selection_idle: 0x293642_FF,
                hover: 0xC8E4FF_10,
                sidebar_ink: 0xC3D2E2_FF,
                sidebar_ink_soft: 0xA0B4C9_FF,
                sidebar_icon: 0x8CACC9_FF,
                sidebar_selection: 0x2C4052_FF,
                sidebar_selection_ink: 0xF1F7FF_FF,
            },
        ],
        family: "Geneva",
        details: "Geneva",
        name_size: 12.5,
        name_weight: FontWeight(400.),
        folder_weight: FontWeight(400.),
        detail_size: 11.5,
        compact: true,
        chrome: Chrome {
            tabs: TabStyle::Flat,
            heads: HeadStyle::Plain,
            corner: 1.,
            folder: Some(index_card),
            sidebar_width: 176.,
            ..QUIET.chrome
        },
        side: Side {
            icons: Icons::Filled,
            icon: 12.,
            row: 23.,
            size: 12.,
            weight: FontWeight(400.),
            header: 11.,
            header_weight: FontWeight(500.),
            mark: Mark::Fill {
                inset: 0.,
                corner: 0.,
            },
        },
        list: List {
            row: 22.,
            gap: 0.,
            icon: 16.,
            lines: false,
            mark: Mark::Fill {
                inset: 0.,
                corner: 0.,
            },
        },
        grid: Grid {
            mark: GridMark::Cell,
            size: 11.5,
            padding: 20.,
            narrowest: 92.,
            gap: 3.,
            margin: 5.,
            corner: 1.,
            label_corner: 1.,
        },
        bar: Bar {
            top: true,
            height: 28.,
            slash: true,
            size: 11.,
            step_corner: 1.,
            ..QUIET.bar
        },
        quick: 60,
        standard: 110,
        travel: 0.,
        ..QUIET
    },
    Theme {
        name: "Reed",
        idea: "Room between rows and soft green folds.",
        colors: [
            Colors {
                window: 0xF4F9F6_FF,
                sidebar: 0xF4F9F6_FF,
                list: 0xF4F9F6_FF,
                bar: 0xF4F9F6_FF,
                stripe: 0,
                card: 0,
                ink: 0x142F27_FF,
                ink_soft: 0x455F55_FF,
                ink_faint: 0x60796F_FF,
                line: 0,
                accent: 0x106551_FF,
                selection: 0xBBE5D3_FF,
                selection_ink: 0x093A2E_FF,
                selection_ink_soft: 0x255240_FF,
                selection_mark: 0x106551_FF,
                selection_idle: 0xDBE6E1_FF,
                hover: 0x145840_0C,
                sidebar_ink: 0x2E4C40_FF,
                sidebar_ink_soft: 0x526C61_FF,
                sidebar_icon: 0x34735F_FF,
                sidebar_selection: 0xD0EDDE_FF,
                sidebar_selection_ink: 0x094937_FF,
            },
            Colors {
                window: 0x14211F_FF,
                sidebar: 0x14211F_FF,
                list: 0x14211F_FF,
                bar: 0x14211F_FF,
                stripe: 0,
                card: 0,
                ink: 0xE0F3EA_FF,
                ink_soft: 0xACC7BA_FF,
                ink_faint: 0x89A69C_FF,
                line: 0,
                accent: 0x8BDEC0_FF,
                selection: 0x205B4D_FF,
                selection_ink: 0xF1FFFA_FF,
                selection_ink_soft: 0xCBEFE0_FF,
                selection_mark: 0x8BDEC0_FF,
                selection_idle: 0x293B36_FF,
                hover: 0x8BDEBB_10,
                sidebar_ink: 0xD2E8DF_FF,
                sidebar_ink_soft: 0xA5C2B6_FF,
                sidebar_icon: 0x85CEB2_FF,
                sidebar_selection: 0x25483D_FF,
                sidebar_selection_ink: 0xB4F6D9_FF,
            },
        ],
        family: "Avenir Next",
        details: SYSTEM,
        name_size: 15.,
        name_weight: FontWeight(400.),
        folder_weight: FontWeight(600.),
        detail_size: 12.,
        compact: false,
        chrome: Chrome {
            tabs: TabStyle::Underline,
            heads: HeadStyle::Plain,
            corner: 8.,
            folder: Some(reed),
            sidebar_width: 210.,
            ..QUIET.chrome
        },
        side: Side {
            icons: Icons::Filled,
            icon: 15.,
            row: 36.,
            size: 14.,
            weight: FontWeight(500.),
            header: 12.,
            header_weight: FontWeight(600.),
            mark: Mark::Fill {
                inset: 0.,
                corner: 11.,
            },
        },
        list: List {
            row: 34.,
            gap: 2.,
            icon: 24.,
            lines: false,
            mark: Mark::Fill {
                inset: 9.,
                corner: 10.,
            },
        },
        grid: Grid {
            mark: GridMark::Cell,
            size: 13.5,
            padding: 52.,
            narrowest: 126.,
            gap: 9.,
            margin: 15.,
            corner: 14.,
            label_corner: 8.,
        },
        bar: Bar {
            top: false,
            height: 36.,
            slash: false,
            size: 12.,
            step_corner: 6.,
            ..QUIET.bar
        },
        quick: 120,
        standard: 200,
        travel: 14.,
        ..QUIET
    },
    Theme {
        name: "Flint",
        idea: "Bold folder names, fine lettering for files.",
        colors: [
            Colors {
                window: 0xF0EFEB_FF,
                sidebar: 0xE3E2DC_FF,
                list: 0xF0EFEB_FF,
                bar: 0xF0EFEB_FF,
                stripe: 0,
                card: 0,
                ink: 0x292924_FF,
                ink_soft: 0x565550_FF,
                ink_faint: 0x70706A_FF,
                line: 0,
                accent: 0x514960_FF,
                selection: 0xD5CEDF_FF,
                selection_ink: 0x342C40_FF,
                selection_ink_soft: 0x484254_FF,
                selection_mark: 0x514960_FF,
                selection_idle: 0xDFDCD5_FF,
                hover: 0x46413D_0C,
                sidebar_ink: 0x3B363C_FF,
                sidebar_ink_soft: 0x56515B_FF,
                sidebar_icon: 0x656069_FF,
                sidebar_selection: 0x514960_FF,
                sidebar_selection_ink: 0xFFFFFF_FF,
            },
            Colors {
                window: 0x242326_FF,
                sidebar: 0x1B1A1D_FF,
                list: 0x242326_FF,
                bar: 0x242326_FF,
                stripe: 0,
                card: 0,
                ink: 0xF2EEE8_FF,
                ink_soft: 0xC5BFC4_FF,
                ink_faint: 0x9D999C_FF,
                line: 0,
                accent: 0xD0C1DE_FF,
                selection: 0x574E60_FF,
                selection_ink: 0xF9F7F9_FF,
                selection_ink_soft: 0xE3D8E7_FF,
                selection_mark: 0xD0C1DE_FF,
                selection_idle: 0x3D3A3F_FF,
                hover: 0xD6CFD1_10,
                sidebar_ink: 0xE4DEDD_FF,
                sidebar_ink_soft: 0xC8C0C3_FF,
                sidebar_icon: 0xC3B2D2_FF,
                sidebar_selection: 0xC9C0D2_FF,
                sidebar_selection_ink: 0x322B36_FF,
            },
        ],
        family: "Optima",
        details: SYSTEM,
        name_size: 16.,
        name_weight: FontWeight(400.),
        folder_weight: FontWeight(700.),
        detail_size: 12.,
        compact: false,
        chrome: Chrome {
            tabs: TabStyle::Underline,
            heads: HeadStyle::Plain,
            corner: 0.,
            folder: Some(flint),
            sidebar_width: 192.,
            ..QUIET.chrome
        },
        side: Side {
            icons: Icons::Outline,
            icon: 14.,
            row: 30.,
            size: 14.5,
            weight: FontWeight(400.),
            header: 12.,
            header_weight: FontWeight(700.),
            mark: Mark::Fill {
                inset: 0.,
                corner: 0.,
            },
        },
        list: List {
            row: 30.,
            gap: 0.,
            icon: 19.,
            lines: false,
            mark: Mark::Fill {
                inset: 0.,
                corner: 0.,
            },
        },
        grid: Grid {
            mark: GridMark::Cell,
            size: 14.,
            padding: 38.,
            narrowest: 113.,
            gap: 9.,
            margin: 12.,
            corner: 0.,
            label_corner: 0.,
        },
        bar: Bar {
            top: true,
            height: 30.,
            slash: true,
            size: 11.5,
            step_corner: 2.,
            ..QUIET.bar
        },
        quick: 100,
        standard: 175,
        travel: 8.,
        ..QUIET
    },
];

/// At 20 points the one-point stroke sits on whole pixels, even at 1×.
fn air(dark: bool, small: bool) -> String {
    let ink = if dark { "DDE0E2" } else { "37393B" };
    let width = if small { 5 } else { 3 };
    format!(
        r##"<path fill="none" stroke="#{ink}" stroke-width="{width}" stroke-linejoin="round" d="M7.5 75V25Q7.5 17.5 15 17.5H37.5L47.5 27.5H85Q92.5 27.5 92.5 35V75Q92.5 82.5 85 82.5H15Q7.5 82.5 7.5 75Z"/>"##
    )
}

/// One straight cut leaves a tab and a lip, both visible at 16 points.
fn index_card(dark: bool, _: bool) -> String {
    let ink = if dark { "B4CDE4" } else { "6B829A" };
    format!(
        r##"<path fill="#{ink}" d="M6.25 87.5V12.5H37.5L50 25H93.75V31.25H18.75V37.5H93.75V87.5Z"/>"##
    )
}

/// The curved lip dips below the tab so the two greens still meet at 16 points.
fn reed(dark: bool, _: bool) -> String {
    let [back, front] = if dark {
        ["64AA90", "A5E1C3"]
    } else {
        ["56977E", "20694F"]
    };
    format!(
        r##"<path fill="#{back}" d="M5 67V27Q5 13 19 13H33C46 13 44 25 57 25H81Q95 25 95 39V67Z"/>
    <path fill="#{front}" d="M5 40H30C54 40 62 25 81 25Q95 25 95 39V73Q95 87 81 87H19Q5 87 5 73Z"/>"##
    )
}

fn flint(dark: bool, _: bool) -> String {
    let ink = if dark { "CCC2D4" } else { "695F75" };
    format!(r##"<path fill="#{ink}" d="M6 86V14H36L46 24H94V47L80 33H18V39H77L94 56V86Z"/>"##)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Soft type and the accent keep their intended weights after balancing.
    #[::core::prelude::v1::test]
    fn quiet_colors_need_no_adjustment() {
        for theme in THEMES {
            let id = index(theme.name).unwrap();
            for dark in [false, true] {
                let t = resolve(id, dark, false, Touches::default());
                let c = &theme.colors[usize::from(dark)];
                for (ink, seen) in [
                    (c.ink, t.ink),
                    (c.ink_soft, t.soft),
                    (c.ink_faint, t.faint),
                    (c.accent, t.accent_text),
                    (c.accent, t.accent_fill),
                    (c.selection_ink, t.chosen),
                    (c.selection_ink_soft, t.chosen_soft),
                    (c.sidebar_ink, t.side_ink),
                    (c.sidebar_ink_soft, t.side_soft),
                    (c.sidebar_icon, t.side_icon),
                    (c.sidebar_selection_ink, t.side_chosen),
                ] {
                    assert_eq!(rgba(ink), seen, "{} dark={dark} {ink:08x}", theme.name);
                }
            }
        }
    }

    /// Check the face of each folder, including in the pane without focus.
    #[::core::prelude::v1::test]
    fn folders_stand_out_in_both_panes() {
        for theme in THEMES {
            for dark in [false, true] {
                let c = &theme.colors[usize::from(dark)];
                for small in [false, true] {
                    let shape = theme.chrome.folder.unwrap()(dark, small);
                    let face = shape.rsplit_once('#').unwrap().1;
                    let color = rgb(u32::from_str_radix(&face[..6], 16).unwrap());
                    for ground in [c.list, c.selection, c.selection_idle] {
                        let ratio = contrast(color, rgba(ground));
                        assert!(ratio >= 3., "{} on {ground:08x}: {ratio}", theme.name);
                    }
                }
            }
        }
    }
}
