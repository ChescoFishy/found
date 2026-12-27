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
        narrowest: 112.,
        gap: 6.,
        margin: 12.,
        ..FOUND.grid
    },
    curve: [0.18, 0.8, 0.3, 1.],
    ..FOUND
};

pub(super) static THEMES: &[Theme] = &[PROMPT, RELAY, SOLDER, BIT];

const PROMPT: Theme = Theme {
    name: "Prompt",
    idea: "A gray terminal, with a green cursor on every folder.",
    colors: [
        Colors {
            window: 0xF0F1F0_FF,
            sidebar: 0xE4E6E4_FF,
            list: 0xFAFBFA_FF,
            bar: 0xE4E6E4_FF,
            ink: 0x1C1F1D_FF,
            ink_soft: 0x515653_FF,
            ink_faint: 0x6E7470_FF,
            line: 0xD2D5D2_FF,
            accent: 0x00693F_FF,
            selection: 0x0A6B45_FF,
            selection_ink: 0xFFFFFF_FF,
            selection_ink_soft: 0xD9F7E7_FF,
            selection_mark: 0x00693F_FF,
            selection_idle: 0xDCE0DD_FF,
            hover: 0x1C1F1D_0E,
            sidebar_ink: 0x2C302D_FF,
            sidebar_ink_soft: 0x535955_FF,
            sidebar_icon: 0x5A605C_FF,
            sidebar_selection: 0xCFD4D0_FF,
            sidebar_selection_ink: 0x00492C_FF,
            stripe: 0,
            card: 0,
        },
        Colors {
            window: 0x1C1E1D_FF,
            sidebar: 0x131514_FF,
            list: 0x1C1E1D_FF,
            bar: 0x131514_FF,
            ink: 0xDFE3E0_FF,
            ink_soft: 0xABB1AD_FF,
            ink_faint: 0x858C88_FF,
            line: 0x363A37_FF,
            accent: 0x7DE2AA_FF,
            selection: 0x7DE2AA_FF,
            selection_ink: 0x0A2918_FF,
            selection_ink_soft: 0x1C4A31_FF,
            selection_mark: 0x7DE2AA_FF,
            selection_idle: 0x383C39_FF,
            hover: 0xFFFFFF_10,
            sidebar_ink: 0xD0D5D1_FF,
            sidebar_ink_soft: 0x9BA29D_FF,
            sidebar_icon: 0xA5ACA7_FF,
            sidebar_selection: 0x303431_FF,
            sidebar_selection_ink: 0x9BEFC0_FF,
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

/// A dark screen with a cursor on it. The cursor is as green as a chosen row,
/// where it looks like a hole in the folder.
fn prompt(dark: bool, small: bool) -> String {
    let (body, cursor) = if dark {
        (0x68706B, 0x7DE2AA)
    } else {
        (0x333A36, 0x4BD992)
    };
    // Whole points at the size of a row.
    let block = if small {
        "M18.75 43.75H43.75V75H18.75Z"
    } else {
        "M18 46H36V74H18Z"
    };
    let body =
        format!(r##"<path fill="#{body:06x}" d="M6.25 87.5V12.5H37.5L50 25H93.75V87.5Z"/>"##);
    // Light enough in the dark; by day it needs an edge on a chosen row.
    let body = if dark { body } else { edged(0xFAFBFA, &body) };
    format!(r##"{body}<path fill="#{cursor:06x}" d="{block}"/>"##)
}

const RELAY: Theme = Theme {
    name: "Relay",
    idea: "Slate blue, with a rose line under where you are.",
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
    idea: "Olive outlines around tools, folders and your choice.",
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

const BIT: Theme = Theme {
    name: "Bit",
    idea: "Violet folders drawn in pixels, and rows close together.",
    colors: [
        Colors {
            window: 0xEFEFF3_FF,
            sidebar: 0xE4E3EA_FF,
            list: 0xFAF9FC_FF,
            bar: 0xEBEAF1_FF,
            ink: 0x24212D_FF,
            ink_soft: 0x5C576D_FF,
            ink_faint: 0x737084_FF,
            line: 0xD4D2DE_FF,
            accent: 0x553D83_FF,
            selection: 0x9D85C7_FF,
            selection_ink: 0x181024_FF,
            selection_ink_soft: 0x23172F_FF,
            selection_mark: 0x5E4392_FF,
            selection_idle: 0xDFDEE7_FF,
            hover: 0x6243A2_13,
            sidebar_ink: 0x322D42_FF,
            sidebar_ink_soft: 0x5E586F_FF,
            sidebar_icon: 0x625184_FF,
            sidebar_selection: 0xD1C8E1_FF,
            sidebar_selection_ink: 0x392B59_FF,
            stripe: 0,
            card: 0,
        },
        Colors {
            window: 0x24242C_FF,
            sidebar: 0x1C1C23_FF,
            list: 0x23232B_FF,
            bar: 0x202027_FF,
            ink: 0xEAEAF3_FF,
            ink_soft: 0xC0BACF_FF,
            ink_faint: 0x9B95AD_FF,
            line: 0x42414C_FF,
            accent: 0xC9B0F3_FF,
            selection: 0x7E62A2_FF,
            selection_ink: 0xFFFFFF_FF,
            selection_ink_soft: 0xFCF8FF_FF,
            selection_mark: 0xC9B0F3_FF,
            selection_idle: 0x42424F_FF,
            hover: 0xCDB8F5_12,
            sidebar_ink: 0xDEDBE9_FF,
            sidebar_ink_soft: 0xABA7BE_FF,
            sidebar_icon: 0xBCA9DD_FF,
            sidebar_selection: 0x3E374D_FF,
            sidebar_selection_ink: 0xEEE6FF_FF,
            stripe: 0,
            card: 0,
        },
    ],
    family: MONO,
    details: MONO,
    name_size: 12.,
    detail_size: 11.5,
    folder_weight: FontWeight::BOLD,
    chrome: Chrome {
        tabs: TabStyle::Flat,
        tools: ToolStyle::Bare,
        heads: HeadStyle::Caps,
        corner: 0.,
        folder: Some(bit),
        sidebar_width: 176.,
        ..EDITOR.chrome
    },
    side: Side {
        icons: Icons::Filled,
        icon: 13.,
        row: 22.,
        size: 11.5,
        mark: Mark::Fill {
            inset: 0.,
            corner: 0.,
        },
        ..EDITOR.side
    },
    list: List {
        row: 20.,
        icon: 16.,
        mark: Mark::Fill {
            inset: 0.,
            corner: 0.,
        },
        lines: false,
        gap: 0.,
    },
    grid: Grid {
        padding: 22.,
        narrowest: 112.,
        gap: 4.,
        margin: 10.,
        mark: GridMark::Cell,
        size: 12.,
        corner: 0.,
        label_corner: 0.,
    },
    bar: Bar {
        top: false,
        height: 24.,
        step_corner: 0.,
        ..EDITOR.bar
    },
    quick: 55,
    standard: 95,
    travel: 0.,
    ..EDITOR
};

/// The steps are one point each in a 16-point row icon.
fn bit(dark: bool, _: bool) -> String {
    let (back, front) = if dark {
        (0xBEA7DE, 0xF1E6FF)
    } else {
        (0x261C3B, 0x49356A)
    };
    format!(
        r##"<g transform="scale(6.25)"><path fill="#{back:06x}" d="M1 13V3H2V2H6V3H7V4H14V5H15V13Z"/>
    <path fill="#{front:06x}" d="M1 6H15V13H14V14H2V13H1Z"/></g>"##
    )
}
