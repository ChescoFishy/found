//! Single source of truth for Found's vector artwork (theme folders and intro
//! art). Compiled into compact CoreGraphics drawing commands at build time by
//! `build.rs` using full `usvg`, so no SVG parser or SVG strings ship in the
//! release binary. Also compiled under `#[cfg(test)]` for verification against
//! `resvg` and color-contrast checks.

#[allow(dead_code)]
pub const FOLDER_KEYS: &[&str] = &[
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
    "air",
    "reed",
    "flint",
    "prompt",
    "relay",
    "solder",
    "bit",
    "bound",
    "dipped",
    "poster",
    "flap",
];

/// Inner SVG markup for a 100x100 theme folder drawing.
pub fn folder_shape(key: &str, dark: bool, small: bool) -> Option<String> {
    let shade = |day, night| if dark { night } else { day };
    Some(match key {
        "greenbar" => {
            let front = shade(0x3F9464, 0x4E9E71);
            format!(
                r##"<path fill="#235237" d="M5 87V15Q5 12 8 12H38L45 20H95V87Z"/>
            <path fill="#e4f0e4" d="M10 23H90V45H10Z"/>
            <path stroke="#aacdb3" stroke-width="4" d="M10 26H90M10 34H90"/>
            <path stroke="#235237" stroke-dasharray="1.6 2.4" stroke-width="1.7" d="M13 25V40M87 25V40"/>
            <rect fill="#{front:06x}" x="5" y="39" width="90" height="48" rx="3"/>
            <path stroke="#fff" stroke-opacity=".10" stroke-width="10" d="M5 54H95M5 73H95"/>"##
            )
        }
        "contact" => format!(
            r##"<path fill="#525252" d="M5 83V18Q5 15 8 15H38L44 22H94V83Z"/>
            <g transform="rotate(5 68 40)"><rect x="46" y="11" width="43" height="40" fill="#151515"/>
            <path stroke="#aaa" stroke-width="3" stroke-dasharray="3 2.5" d="M48 15H87"/>
            <path fill="#ccc" d="M49 19H66V45H49ZM69 19H86V45H69Z"/>
            <path fill="#737373" d="M49 28H66V45H49ZM69 31H86V45H69Z"/>
            <circle cx="60" cy="24" r="2" fill="white"/><circle cx="75" cy="26" r="2" fill="white"/></g>
            <rect x="5" y="34" width="90" height="54" rx="4" fill="#{:06x}"/>"##,
            shade(0x989898, 0x6a6a6a)
        ),
        "drift" => format!(
            r##"<path fill="#a5d0de" d="M4 56V24Q4 12 16 12H37C47 12 46 23 56 23H84Q96 23 96 35V70H4Z"/>
            <path fill="#88bccc" d="M4 47Q50 40 67 35T96 38V73H4Z"/>
            <path fill="#{:06x}" d="M4 38C37 19 61 61 96 41V78Q96 90 84 90H16Q4 90 4 78Z"/>
            <path d="M4 38C37 19 61 61 96 41" fill="none" stroke="#e0ffff" stroke-width="1.5"/>"##,
            shade(0x519ab3, 0x659fb5)
        ),
        "platform" => format!(
            r##"<path fill="#ffc72c" d="M5 55V20Q5 14 11 14H39L45 22H89Q95 22 95 28V55Z"/>
            <rect x="5" y="30" width="90" height="57" rx="6" fill="#{:06x}"/>
            <path stroke="#ffc72c" stroke-width="6" d="M5 67H95M20 67V57M42 67V57M86 67V57"/>
            <circle cx="64" cy="67" r="8" stroke="#ffc72c" stroke-width="5" fill="white"/>"##,
            shade(0x14855e, 0x22986c)
        ),
        "celadon" => r##"<linearGradient id="glaze" x2="0" y2="1"><stop stop-color="#b1d0c0"/><stop offset="1" stop-color="#578574"/></linearGradient>
            <path fill="#517b69" d="M6 70V25Q6 14 17 14H33C43 14 42 23 52 23H83Q94 23 94 34V70Z"/>
            <rect x="3" y="32" width="94" height="58" rx="14" fill="#784329"/>
            <path d="M3 49Q3 35 17 35H83Q97 35 97 49V77C83 74 78 76 66 80S43 68 30 73S10 73 3 75Z" fill="url(#glaze)"/>"##
            .into(),
        // Squared paper is only noise at the size of a row.
        "cyanotype" if small => format!(
            r##"<path fill="#{paper:06x}" stroke="#{ink:06x}" stroke-width="5" d="M7 84V14H37L47 24H93V84ZM7 32H93"/>"##,
            ink = shade(0x005BCA, 0xA8DEFF),
            paper = shade(0xFBFDFF, 0x0A305D)
        ),
        "cyanotype" => format!(
            r##"<g stroke="#{ink:06x}" fill="#{paper:06x}" stroke-width="2.4"><path d="M6 84V14H37L47 23H94V84Z"/>
            <path fill="#{ink:06x}" fill-opacity=".23" d="M6 31V14H37L47 23H94V31Z"/>
            <path d="M6 31H94"/></g>
            <path fill="none" stroke="#{ink:06x}" opacity=".24" d="M14 31V84M23 31V84M32 31V84M41 31V84M50 31V84M59 31V84M68 31V84M77 31V84M86 31V84M6 40H94M6 49H94M6 58H94M6 67H94M6 76H94"/>
            <path stroke="#{ink:06x}" d="M0 94H100M6 88V100M94 88V100M3 97L9 91M91 97L97 91"/>"##,
            ink = shade(0x005BCA, 0xA8DEFF),
            paper = shade(0xFBFDFF, 0x0A305D)
        ),
        "herbarium" => format!(
            r##"<path fill="#bc914c" d="M6 82V14H38L44 22H94V82Z"/><path fill="#fff9dd" d="M9 27H91V63H9Z"/>
            <rect x="4" y="33" width="92" height="54" rx="4" fill="#{:06x}" stroke="#986e35"/>
            <path fill="none" stroke="#43552b" stroke-width="1.5" d="M18 79Q37 62 37 43"/>
            <path fill="#43552b" d="M27 70Q16 64 17 53Q28 56 27 70M29 66Q40 53 49 62Q41 68 29 66"/>
            <path fill="#963353" d="M37 52C17 55 21 39 32 43C27 28 44 29 42 41C55 34 58 53 44 50C51 62 34 64 37 52Z"/>
            <circle cx="38" cy="46" r="4" fill="#ffdc82"/>
            <rect x="55" y="54" width="32" height="22" fill="#fffaea"/>
            <path stroke="#957b54" d="M59 60H83M59 65H83M59 70H73"/>"##,
            shade(0xeed294, 0xd6b679)
        ),
        "overprint" => format!(
            r##"<path d="M4 81V12H37L47 22H84V81Z" fill="#ff4189"/>
            <path d="M10 88L18 35H97L89 88Z" fill="#{:06x}"/>
            <path d="M11 81L18 35H84V81Z" fill="#{:06x}"/>"##,
            shade(0x225fff, 0x669dff),
            shade(0x251c97, 0x5c56d7)
        ),
        "twilight" => format!(
            r##"<path fill="#{:06x}" d="M5 82V20Q5 12 13 12H34L45 22H87Q95 22 95 30V82Z"/>
            <rect fill="#{:06x}" x="3" y="33" width="94" height="55" rx="8"/>"##,
            shade(0x245568, 0x36717F),
            shade(0x448292, 0x72A9B2)
        ),
        "broadside" => format!(
            r##"<path fill="#606060" d="M4 86V14H40L48 22H96V86Z"/><rect fill="#f7f7f7" x="9" y="28" width="82" height="22"/><path fill="#{:06x}" d="M2 39H98L96 86H4Z"/>"##,
            shade(0x919191, 0xacacac)
        ),
        "air" => {
            let ink = if dark { "DDE0E2" } else { "37393B" };
            let width = if small { 5 } else { 3 };
            format!(
                r##"<path fill="none" stroke="#{ink}" stroke-width="{width}" stroke-linejoin="round" d="M7.5 75V25Q7.5 17.5 15 17.5H37.5L47.5 27.5H85Q92.5 27.5 92.5 35V75Q92.5 82.5 85 82.5H15Q7.5 82.5 7.5 75Z"/>"##
            )
        }
        "reed" => {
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
        "flint" => {
            let (ink, page) = if dark {
                (0xCFCDC3, 0x252524)
            } else {
                (0x5B5A53, 0xF0EFEB)
            };
            edged(
                page,
                &format!(r##"<path fill="#{ink:06x}" d="M6 86V14H38L49 25H78L94 41V86Z"/>"##),
            )
        }
        "prompt" => {
            let (body, cursor) = if dark {
                (0x68706B, 0x7DE2AA)
            } else {
                (0x333A36, 0x4BD992)
            };
            let block = if small {
                "M18.75 43.75H43.75V75H18.75Z"
            } else {
                "M18 46H36V74H18Z"
            };
            let body =
                format!(r##"<path fill="#{body:06x}" d="M6.25 87.5V12.5H37.5L50 25H93.75V87.5Z"/>"##);
            let body = if dark { body } else { edged(0xFAFBFA, &body) };
            format!(r##"{body}<path fill="#{cursor:06x}" d="{block}"/>"##)
        }
        "relay" => {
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
        "solder" => {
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
        "bit" => {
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
        "bound" => {
            if dark {
                edged(0x2B0A17, &plain(0xB0647F, 0xF6D9E2))
            } else {
                edged(0xF5EEF1, &plain(0xA24A6B, 0x5A0F2C))
            }
        }
        "dipped" => {
            if dark {
                plain(0x7382FF, 0xA3AEFF)
            } else {
                edged(0xFFFFFF, &plain(0x1B2FD0, 0x1B2FD0))
            }
        }
        "poster" => {
            let body = if dark { 0xF4F4F4 } else { 0x111111 };
            let square = if small {
                ""
            } else {
                r##"<path fill="#d8001d" d="M16 52H42V78H16Z"/>"##
            };
            format!(r##"<path fill="#{body:06x}" d="M6 86V14H44V26H94V86Z"/>{square}"##)
        }
        "flap" => {
            let [ink, page] = if dark {
                [0xFFE14A, 0x0E0E0D]
            } else {
                [0x111111, 0xFFF28C]
            };
            edged(
                page,
                &format!(r##"<path fill="#{ink:06x}" d="M5 87V13H46V25H95V87Z"/><path d="M5 56H95"/>"##),
            )
        }
        _ => return None,
    })
}

fn plain(back: u32, front: u32) -> String {
    format!(
        r##"<path fill="#{back:06x}" d="M5 86V15H40L49 26H95V86Z"/><path fill="#{front:06x}" d="M5 36H95V86H5Z"/>"##
    )
}

fn edged(page: u32, shapes: &str) -> String {
    format!(
        r##"<g stroke="#{page:06x}" stroke-width="10" stroke-linejoin="round" opacity=".02">{shapes}</g><g stroke="#{page:06x}" stroke-width="6" stroke-linejoin="round">{shapes}</g>"##
    )
}

/// Signs that macOS has no symbol for, drawn by Lucide (see LICENSE-LUCIDE) in
/// a square of 24. Only their shape counts, `platform::symbol` gives the color.
/// No symbol of macOS has a hyphen in its name.
#[allow(dead_code)]
pub fn signs() -> [(&'static str, String); 9] {
    [
        (
            "folder-git-2",
            r#"<path d="M18 19a5 5 0 0 1-5-5v8"/><path d="M9 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v5"/><circle cx="13" cy="12" r="2"/><circle cx="20" cy="19" r="2"/>"#,
        ),
        (
            "git-branch",
            r#"<path d="M15 6a9 9 0 0 0-9 9V3"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/>"#,
        ),
        (
            "git-fork",
            r#"<circle cx="12" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><circle cx="18" cy="6" r="3"/><path d="M18 9v2c0 .6-.4 1-1 1H7c-.6 0-1-.4-1-1V9"/><path d="M12 12v3"/>"#,
        ),
        (
            "git-merge",
            r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M6 21V9a9 9 0 0 0 9 9"/>"#,
        ),
        (
            "git-pull-request",
            r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><path d="M6 9v12"/>"#,
        ),
        (
            "git-pull-request-closed",
            r#"<circle cx="6" cy="6" r="3"/><path d="M6 9v12"/><path d="m21 3-6 6"/><path d="m21 9-6-6"/><path d="M18 11.5V15"/><circle cx="18" cy="18" r="3"/>"#,
        ),
        (
            "git-pull-request-draft",
            r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M18 6V5"/><path d="M18 11v-1"/><path d="M6 9v12"/>"#,
        ),
        (
            "folder-code",
            r#"<path d="M10 10.5 8 13l2 2.5"/><path d="m14 10.5 2 2.5-2 2.5"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2z"/>"#,
        ),
        (
            "file-pen",
            r#"<path d="M12.659 22H18a2 2 0 0 0 2-2V8a2.4 2.4 0 0 0-.706-1.706l-3.588-3.588A2.4 2.4 0 0 0 14 2H6a2 2 0 0 0-2 2v9.34"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M10.378 12.622a1 1 0 0 1 3 3.003L8.36 20.637a2 2 0 0 1-.854.506l-2.867.837a.5.5 0 0 1-.62-.62l.836-2.869a2 2 0 0 1 .506-.853z"/>"#,
        ),
    ]
    .map(|(name, lines)| {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{lines}</svg>"##
        );
        (name, svg)
    })
}

#[allow(dead_code)]
pub fn intro_svgs() -> [(&'static str, String); 5] {
    let page = |top: &str, end: &str, fold: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="330" height="430" viewBox="0 0 330 430">
                <linearGradient id="g" x2="0" y2="1"><stop stop-color="#{top}"/><stop offset="1" stop-color="#{end}"/></linearGradient>
                <path fill="url(#g)" d="M34 0H204L330 126V396A34 34 0 0 1 296 430H34A34 34 0 0 1 0 396V34A34 34 0 0 1 34 0Z"/>
                <path fill="#{fold}" d="M204 0L330 126H238A34 34 0 0 1 204 92Z"/></svg>"##
        )
    };
    [
        ("intro_page_0", page("e9eaf0", "b4b5c2", "ffffff")),
        ("intro_page_1", page("ff8f5c", "f0371f", "ffc4a6")),
        // The same two for developers.
        ("intro_page_2", page("c3ccd9", "c3ccd9", "eef2f7")),
        ("intro_page_3", page("50d4ba", "50d4ba", "bdf2e6")),
        (
            "intro_arrow",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="22" height="30" viewBox="0 0 22 30">
            <path fill="#111" stroke="#fff" stroke-width="1.8" stroke-linejoin="round" d="M2 2V22.5L6.8 18L10 26L13.6 24.5L10.4 16.8H17Z"/></svg>"##
                .into(),
        ),
    ]
}
