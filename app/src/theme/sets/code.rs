//! For people who live in an editor and a terminal.
use super::*;

/// Keep the path on one line and give the space for a lone tab back to the files.
const EDITOR: Theme = Theme {
    chrome: Chrome {
        group: Group::Minimal,
        gradient: 0,
        single_tab: false,
        gray_disks: true,
        ..FOUND.chrome
    },
    compact: true,
    glass: false,
    modern: false,
    bar: Bar {
        slash: true,
        ..FOUND.bar
    },
    grid: Grid {
        padding: 28.,
        narrowest: 104.,
        gap: 6.,
        margin: 12.,
        ..FOUND.grid
    },
    curve: [0.18, 0.8, 0.3, 1.],
    ..FOUND
};

pub(super) static THEMES: &[Theme] = &[PROMPT, RELAY, SOLDER];

const PROMPT: Theme = Theme {
    name: "Prompt",
    idea: "A block cursor on every folder, with the path up top.",
    colors: [
        Colors {
            window: 0xF1F7F5_FF,
            sidebar: 0xE2EFEB_FF,
            list: 0xF8FCFA_FF,
            bar: 0xE2EFEB_FF,
            ink: 0x182F2C_FF,
            ink_soft: 0x445E5A_FF,
            ink_faint: 0x647B77_FF,
            line: 0xC9DBD6_FF,
            accent: 0x006655_FF,
            selection: 0x075E50_FF,
            selection_ink: 0xFCFFFD_FF,
            selection_ink_soft: 0xDAFAF1_FF,
            selection_mark: 0x006655_FF,
            selection_idle: 0xD8E8E4_FF,
            hover: 0x025749_12,
            sidebar_ink: 0x213E39_FF,
            sidebar_ink_soft: 0x4B645F_FF,
            sidebar_icon: 0x156D60_FF,
            sidebar_selection: 0xC5E1D9_FF,
            sidebar_selection_ink: 0x013F36_FF,
            stripe: 0,
            card: 0,
        },
        Colors {
            window: 0x182727_FF,
            sidebar: 0x101D1E_FF,
            list: 0x192929_FF,
            bar: 0x101D1E_FF,
            ink: 0xD7E8E3_FF,
            ink_soft: 0xA2BCB5_FF,
            ink_faint: 0x819C96_FF,
            line: 0x314544_FF,
            accent: 0x89DDC0_FF,
            selection: 0x91DABD_FF,
            selection_ink: 0x092C24_FF,
            selection_ink_soft: 0x204C3F_FF,
            selection_mark: 0x89DDC0_FF,
            selection_idle: 0x344A47_FF,
            hover: 0x98E6D4_13,
            sidebar_ink: 0xCBE0D9_FF,
            sidebar_ink_soft: 0x93AFA7_FF,
            sidebar_icon: 0x85CBB8_FF,
            sidebar_selection: 0x28423E_FF,
            sidebar_selection_ink: 0xB0F3D9_FF,
            stripe: 0,
            card: 0,
        },
    ],
    family: "Monaco",
    details: "Monaco",
    name_size: 12.,
    detail_size: 11.5,
    folder_weight: FontWeight::NORMAL,
    chrome: Chrome {
        tabs: TabStyle::Flat,
        tools: ToolStyle::Bare,
        heads: HeadStyle::Caps,
        corner: 0.,
        folder: Some(prompt),
        sidebar_width: 182.,
        ..EDITOR.chrome
    },
    side: Side {
        icons: Icons::Outline,
        icon: 13.,
        row: 23.,
        size: 12.,
        mark: Mark::Fill {
            inset: 0.,
            corner: 0.,
        },
        ..EDITOR.side
    },
    list: List {
        row: 22.,
        icon: 16.,
        mark: Mark::Fill {
            inset: 0.,
            corner: 0.,
        },
        lines: false,
        gap: 0.,
    },
    grid: Grid {
        mark: GridMark::Cell,
        size: 12.,
        corner: 0.,
        label_corner: 0.,
        ..EDITOR.grid
    },
    bar: Bar {
        top: true,
        height: 27.,
        step_corner: 0.,
        ..EDITOR.bar
    },
    quick: 65,
    standard: 110,
    travel: 0.,
    ..EDITOR
};

/// The cursor and the rim show the page through a selected folder. A faint
/// outer stroke keeps the renderer from blending the rim against black.
fn prompt(dark: bool, small: bool) -> String {
    let (back, front, page) = if dark {
        (0x4D9787, 0x9CE3CB, 0x192929)
    } else {
        (0x104940, 0x147969, 0xF8FCFA)
    };
    let (width, outer) = if small { (7, 11) } else { (2, 5) };
    let body = "M6 87V13H38L50 25H94V87Z";
    format!(
        r##"<path d="{body}" stroke="#{page:06x}" stroke-width="{outer}" fill="none" opacity=".02"/>
    <path d="{body}" fill="#{back:06x}"/>
    <path fill="#{front:06x}" d="M6 35H94V87H6Z"/>
    <path d="{body}" fill="none" stroke="#{page:06x}" stroke-width="{width}"/>
    <path fill="#{page:06x}" d="M23 48H37V72H23Z"/>"##
    )
}

const RELAY: Theme = Theme {
    name: "Relay",
    idea: "A rose underline marks the active tab and row.",
    colors: [
        Colors {
            window: 0xF0F2F6_FF,
            sidebar: 0xE6EAF1_FF,
            list: 0xFAFAFC_FF,
            bar: 0xF0F2F6_FF,
            ink: 0x202638_FF,
            ink_soft: 0x515B70_FF,
            ink_faint: 0x697388_FF,
            line: 0xD0D6E0_FF,
            accent: 0xA12648_FF,
            selection: 0xF9D0DB_FF,
            selection_ink: 0x471424_FF,
            selection_ink_soft: 0x743348_FF,
            selection_mark: 0xAD274D_FF,
            selection_idle: 0xE2E6EE_FF,
            hover: 0x385173_11,
            sidebar_ink: 0x2C3448_FF,
            sidebar_ink_soft: 0x545F75_FF,
            sidebar_icon: 0x556B8A_FF,
            sidebar_selection: 0xD4DBE7_FF,
            sidebar_selection_ink: 0x222E43_FF,
            stripe: 0,
            card: 0,
        },
        Colors {
            window: 0x222632_FF,
            sidebar: 0x191D26_FF,
            list: 0x252A35_FF,
            bar: 0x20242E_FF,
            ink: 0xE5E8F0_FF,
            ink_soft: 0xB0BCD0_FF,
            ink_faint: 0x8E99B0_FF,
            line: 0x3B4252_FF,
            accent: 0xF89AAF_FF,
            selection: 0x633447_FF,
            selection_ink: 0xFFF4F8_FF,
            selection_ink_soft: 0xF5C6D1_FF,
            selection_mark: 0xF98DA6_FF,
            selection_idle: 0x383F4E_FF,
            hover: 0xB5CDEF_14,
            sidebar_ink: 0xD6DBE8_FF,
            sidebar_ink_soft: 0xA3AEC3_FF,
            sidebar_icon: 0x94ABC9_FF,
            sidebar_selection: 0x303A4C_FF,
            sidebar_selection_ink: 0xE5EEFD_FF,
            stripe: 0,
            card: 0,
        },
    ],
    family: "Lucida Grande",
    details: MONO,
    name_size: 13.,
    detail_size: 11.5,
    folder_weight: FontWeight::BOLD,
    chrome: Chrome {
        tabs: TabStyle::Underline,
        tools: ToolStyle::Bare,
        heads: HeadStyle::Plain,
        corner: 4.,
        folder: Some(relay),
        sidebar_width: 186.,
        ..EDITOR.chrome
    },
    side: Side {
        icons: Icons::Filled,
        icon: 13.,
        row: 26.,
        size: 12.,
        mark: Mark::Fill {
            inset: 0.,
            corner: 4.,
        },
        ..EDITOR.side
    },
    list: List {
        row: 25.,
        icon: 17.,
        mark: Mark::Underline {
            inset: 4.,
            width: 1.5,
        },
        lines: false,
        gap: 0.,
    },
    grid: Grid {
        mark: GridMark::Ring(1.5),
        size: 12.,
        corner: 4.,
        label_corner: 3.,
        ..EDITOR.grid
    },
    bar: Bar {
        top: false,
        height: 28.,
        step_corner: 4.,
        ..EDITOR.bar
    },
    quick: 75,
    standard: 135,
    travel: 8.,
    ..EDITOR
};

/// Echo the underline along the raised tab, even at list size.
fn relay(dark: bool, _: bool) -> String {
    let (back, front, tab) = if dark {
        (0x607FA4, 0xA3BEDD, 0xFF91AC)
    } else {
        (0x354661, 0x506D8E, 0xB6264E)
    };
    format!(
        r##"<path fill="#{tab:06x}" d="M5 33V18Q5 12 11 12H37L50 25V33Z"/>
    <path fill="#{back:06x}" d="M5 25H89Q95 25 95 31V78H5Z"/>
    <path fill="#{front:06x}" d="M5 36H95V81Q95 87 89 87H11Q5 87 5 81Z"/>"##
    )
}

const SOLDER: Theme = Theme {
    name: "Solder",
    idea: "Olive outlines frame the tools, folders and selection.",
    colors: [
        Colors {
            window: 0xEEEEE5_FF,
            sidebar: 0xE3E5D9_FF,
            list: 0xF8F9F0_FF,
            bar: 0xE8EBDD_FF,
            ink: 0x292D22_FF,
            ink_soft: 0x545D48_FF,
            ink_faint: 0x6B755F_FF,
            line: 0xCDD2BD_FF,
            accent: 0x4E6107_FF,
            selection: 0xDAEB95_FF,
            selection_ink: 0x263110_FF,
            selection_ink_soft: 0x46551B_FF,
            selection_mark: 0x607611_FF,
            selection_idle: 0xE1E4D6_FF,
            hover: 0x4E6107_12,
            sidebar_ink: 0x313623_FF,
            sidebar_ink_soft: 0x536047_FF,
            sidebar_icon: 0x576623_FF,
            sidebar_selection: 0xCFD9AE_FF,
            sidebar_selection_ink: 0x28320D_FF,
            stripe: 0,
            card: 0,
        },
        Colors {
            window: 0x25271F_FF,
            sidebar: 0x1D201B_FF,
            list: 0x292C24_FF,
            bar: 0x20221E_FF,
            ink: 0xE6EAD9_FF,
            ink_soft: 0xB9C0AB_FF,
            ink_faint: 0x979E88_FF,
            line: 0x414638_FF,
            accent: 0xC5DD76_FF,
            selection: 0x434F2C_FF,
            selection_ink: 0xEAFBB7_FF,
            selection_ink_soft: 0xD3E89F_FF,
            selection_mark: 0xC5DD76_FF,
            selection_idle: 0x414637_FF,
            hover: 0xC8DE74_12,
            sidebar_ink: 0xDBDDCB_FF,
            sidebar_ink_soft: 0xAFBA9D_FF,
            sidebar_icon: 0xB4C97D_FF,
            sidebar_selection: 0x38452A_FF,
            sidebar_selection_ink: 0xE4F5B9_FF,
            stripe: 0,
            card: 0,
        },
    ],
    family: "PT Mono",
    details: "PT Mono",
    name_size: 13.,
    detail_size: 11.5,
    folder_weight: FontWeight::BOLD,
    chrome: Chrome {
        tabs: TabStyle::Flat,
        tools: ToolStyle::Outline,
        heads: HeadStyle::Plain,
        corner: 3.,
        folder: Some(solder),
        sidebar_width: 190.,
        ..EDITOR.chrome
    },
    side: Side {
        icons: Icons::Outline,
        icon: 13.,
        row: 25.,
        size: 12.,
        mark: Mark::Outline {
            width: 1.,
            inset: 0.,
            corner: 3.,
        },
        ..EDITOR.side
    },
    list: List {
        row: 24.,
        icon: 17.,
        mark: Mark::Outline {
            inset: 5.,
            corner: 3.,
            width: 1.,
        },
        lines: false,
        gap: 0.,
    },
    grid: Grid {
        mark: GridMark::Plate,
        size: 12.,
        corner: 3.,
        label_corner: 3.,
        ..EDITOR.grid
    },
    bar: Bar {
        margin: 5.,
        corner: 3.,
        line: false,
        outlined: true,
        top: false,
        height: 26.,
        step_corner: 3.,
        ..EDITOR.bar
    },
    quick: 85,
    standard: 130,
    travel: 5.,
    ..EDITOR
};

/// One clipped corner, like a circuit board.
fn solder(dark: bool, small: bool) -> String {
    let (ink, fill) = if dark {
        (0xCADA86, 0x3A4427)
    } else {
        (0x52631D, 0xE2EAB6)
    };
    let width = if small { 7 } else { 3 };
    format!(
        r##"<path stroke="#{ink:06x}" stroke-width="{width}" fill="#{fill:06x}" d="M8 72V14H38L50 26H92V86H22Z"/>
    <path fill="#{ink:06x}" d="M8 35V14H38L50 26H92V35Z"/>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Especially in small type, the metadata and the active row must work
    /// without the contrast pass having to move either color.
    #[::core::prelude::v1::test]
    fn editor_colors_need_no_adjustment() {
        for theme in THEMES {
            let id = index(theme.name).unwrap();
            for dark in [false, true] {
                let t = resolve(id, dark, false, Touches::default());
                let c = &theme.colors[usize::from(dark)];
                for (expected, actual) in [
                    (c.ink, t.ink),
                    (c.ink_soft, t.soft),
                    (c.ink_faint, t.faint),
                    (c.accent, t.accent),
                    (c.accent, t.accent_text),
                    (c.accent, t.accent_fill),
                    (c.selection_ink, t.chosen),
                    (c.selection_ink_soft, t.chosen_soft),
                    (c.sidebar_ink, t.side_ink),
                    (c.sidebar_ink_soft, t.side_soft),
                    (c.sidebar_icon, t.side_icon),
                    (c.sidebar_selection_ink, t.side_chosen),
                ] {
                    assert_eq!(
                        rgba(expected),
                        actual,
                        "{} {dark} {expected:08x}",
                        theme.name
                    );
                }
            }
        }
    }

    #[::core::prelude::v1::test]
    fn editor_folders_keep_a_visible_edge() {
        for theme in THEMES {
            for dark in [false, true] {
                let c = &theme.colors[usize::from(dark)];
                for small in [false, true] {
                    let svg = theme.chrome.folder.unwrap()(dark, small);
                    for ground in [c.list, c.selection, c.selection_idle] {
                        let seen = svg.split('#').skip(1).any(|part| {
                            let color = rgb(u32::from_str_radix(&part[..6], 16).unwrap());
                            contrast(color, rgba(ground)) >= 3.
                        });
                        assert!(seen, "{} {dark} {small} on {ground:08x}", theme.name);
                    }
                }
            }
        }
    }
}
