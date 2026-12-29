//! What holds for every theme, those that come later too: it can be read, what
//! is chosen is seen, folders stay whole and no two look the same.
use super::*;

/// Those that came after the first thirteen.
fn new_ones() -> impl Iterator<Item = (usize, &'static Theme)> {
    all().enumerate().skip(1 + table::THEMES.len())
}
/// Every theme by day and at night, as macOS shows it and with more contrast.
fn shown(id: usize) -> impl Iterator<Item = Look> {
    [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .map(move |(dark, strong)| resolve(id, dark, strong, Touches::default()))
}
/// How far apart two colors look (Oklab). 0.02 can just be seen side by side.
fn apart(a: Rgba, b: Rgba) -> f32 {
    let lab = |c: Rgba| {
        let [r, g, b] = [c.r, c.g, c.b].map(|v| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        let l = (0.41222 * r + 0.53633 * g + 0.05145 * b).cbrt();
        let m = (0.21190 * r + 0.68070 * g + 0.10740 * b).cbrt();
        let s = (0.08830 * r + 0.28172 * g + 0.62998 * b).cbrt();
        [
            0.21045 * l + 0.79362 * m - 0.00407 * s,
            1.97800 * l - 2.42859 * m + 0.45060 * s,
            0.02590 * l + 0.78277 * m - 0.80868 * s,
        ]
    };
    let (a, b) = (lab(a), lab(b));
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}
/// Between red and yellow, and more than a tint of gray.
fn is_orange(c: Rgba) -> bool {
    let (most, least) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let range = most - least;
    if range < 0.12 || most != c.r {
        return false;
    }
    (15. ..45.).contains(&(60. * (c.g - c.b) / range))
}
/// The colors in a drawing, written as #rrggbb.
fn drawn_with(shape: &str) -> Vec<Rgba> {
    let hex = |part: &str| u32::from_str_radix(part.get(..6)?, 16).ok();
    shape.split('#').skip(1).filter_map(hex).map(rgb).collect()
}
fn check(theme: &Theme, t: &Look, what: &str, seen: f32, needed: f32) {
    assert!(
        seen >= needed,
        "{}, dark {}, more contrast {}: {what} is {seen}, not {needed}",
        theme.name,
        t.dark,
        t.contrast
    );
}

/// The text of the states that come and go; what always shows is checked next
/// to where it is balanced.
#[::core::prelude::v1::test]
fn text_can_be_read_in_every_state() {
    for (id, theme) in all().enumerate() {
        for t in shown(id) {
            let window = over(t.window, if t.dark { rgb(0xFFFFFF) } else { rgb(0) });
            let (list, side) = (over(t.list, window), over(t.sidebar, window));
            for (what, ink, on) in [
                ("a Git arrow", t.git_arrow, list),
                ("a Git arrow under the pointer", t.git_arrow, over(t.hover, list)),
                ("a match", t.accent_text, list),
                (
                    "a match under the pointer",
                    t.accent_text,
                    over(t.hover, list),
                ),
                (
                    "a match without the keyboard",
                    t.accent_text,
                    over(t.idle, list),
                ),
                ("a place under the pointer", t.side_ink, over(t.hover, side)),
                ("a button", t.ink, over(t.button, t.panel)),
                ("a pressed button", t.ink, over(t.pressed, t.panel)),
                ("a chosen name", t.chosen, over(t.selection, list)),
                ("a chosen date", t.chosen_soft, over(t.selection, list)),
                (
                    "a chosen place",
                    t.side_chosen,
                    over(t.side_selection, side),
                ),
            ] {
                check(theme, &t, what, contrast(over(ink, on), on), 4.5)
            }
        }
    }
}
/// What Git added is green on whatever it stands on, and never looks removed.
#[::core::prelude::v1::test]
fn added_lines_are_green_in_every_theme() {
    for (id, theme) in all().enumerate() {
        for t in shown(id) {
            let window = over(t.window, if t.dark { rgb(0xFFFFFF) } else { rgb(0) });
            let list = over(t.list, window);
            for (what, on) in [
                ("on the page", list),
                ("under the pointer", over(t.hover, list)),
                ("without the keyboard", over(t.idle, list)),
                ("on a stripe", t.stripe.map_or(list, |c| over(c, list))),
                ("on a card", t.card.map_or(list, |c| over(c, list))),
                ("in a sheet", t.panel),
            ] {
                let what = format!("added {what}");
                check(theme, &t, &what, contrast(t.added, on), 4.5);
            }
            let c = t.added;
            check(theme, &t, "how green added is", c.g - c.r.max(c.b), 0.1);
            check(theme, &t, "added next to removed", apart(c, t.danger), 0.1);
        }
    }
}
/// Chosen, chosen where the keyboard is not, under the pointer, or none of it.
#[::core::prelude::v1::test]
fn marks_can_be_told_apart() {
    for (id, theme) in all().enumerate() {
        for t in shown(id) {
            let list = over(t.list, part(t.window, 1.));
            let [chosen, idle, hover] = [t.selection, t.idle, t.hover].map(|c| over(c, list));
            // A line along or around the row says it too.
            let line = match theme.list.mark {
                Mark::Fill { .. } => 0.,
                _ => apart(t.mark, idle),
            };
            for (what, seen, needed) in [
                ("chosen on the page", apart(chosen, list), 0.06),
                (
                    "chosen without the keyboard",
                    apart(chosen, idle).max(line),
                    0.06,
                ),
                ("without the keyboard on the page", apart(idle, list), 0.03),
                ("the pointer on the page", apart(hover, list), 0.012),
                (
                    "a dialog's edge",
                    apart(over(t.line, t.panel), t.panel),
                    0.03,
                ),
            ] {
                check(theme, &t, what, seen, needed)
            }
            // A row with a line is seen by one or the other.
            if !matches!(theme.list.mark, Mark::Fill { .. }) {
                let seen = contrast(chosen, list).max(contrast(t.mark, list));
                check(theme, &t, "a chosen row or its line", seen, 3.)
            }
        }
    }
}
/// Nothing in the new ones is orange, and they are seen as they were painted:
/// no color is so weak that it has to be made darker or lighter.
#[::core::prelude::v1::test]
fn new_themes_are_as_they_were_painted() {
    for (id, theme) in new_ones() {
        for t in shown(id).filter(|t| !t.contrast) {
            let c = &theme.colors[usize::from(t.dark)];
            for (what, painted, seen) in [
                ("ink", c.ink, t.ink),
                ("ink_soft", c.ink_soft, t.soft),
                ("ink_faint", c.ink_faint, t.faint),
                ("accent", c.accent, t.accent),
                ("accent as text", c.accent, t.accent_text),
                ("selection_ink", c.selection_ink, t.chosen),
                ("selection_ink_soft", c.selection_ink_soft, t.chosen_soft),
                ("sidebar_ink", c.sidebar_ink, t.side_ink),
                ("sidebar_ink_soft", c.sidebar_ink_soft, t.side_soft),
                ("sidebar_icon", c.sidebar_icon, t.side_icon),
                (
                    "sidebar_selection_ink",
                    c.sidebar_selection_ink,
                    t.side_chosen,
                ),
            ] {
                assert_eq!(rgba(painted), seen, "{} {} {what}", theme.name, t.dark);
            }
            let folder = theme
                .chrome
                .folder
                .and_then(|k| crate::svg_art::folder_shape(k, t.dark, false));
            let colors = [
                c.window,
                c.sidebar,
                c.list,
                c.bar,
                c.accent,
                c.selection,
                c.selection_mark,
                c.selection_idle,
                c.sidebar_icon,
                c.sidebar_selection,
            ];
            for color in colors
                .map(rgba)
                .into_iter()
                .chain(drawn_with(&folder.unwrap_or_default()))
            {
                assert!(!is_orange(color), "{} {} {color:?}", theme.name, t.dark);
            }
        }
    }
    assert!(
        [0xFF9500, 0xC65F2E, 0x784329]
            .map(rgb)
            .into_iter()
            .all(is_orange)
    );
    assert!(
        ![0xFFE014, 0xD8001D, 0xE3E2DC]
            .map(rgb)
            .into_iter()
            .any(is_orange)
    );
}
/// The page around the square stays empty, so that nothing is cut off.
#[::core::prelude::v1::test]
fn folders_are_whole_and_inside_their_square() {
    const ROOM: usize = 20;
    const SIDE: usize = 100 + 2 * ROOM;
    let renderer = SvgRenderer::new(Arc::new(()));
    for (id, theme) in all().enumerate() {
        for t in shown(id).filter(|t| !t.contrast) {
            for small in [false, true] {
                let Some(key) = folders::key(&t) else {
                    continue;
                };
                let shape = crate::svg_art::folder_shape(key, t.dark, small).unwrap();
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="{SIDE}" height="{SIDE}" viewBox="-{ROOM} -{ROOM} {SIDE} {SIDE}">{shape}</svg>"#
                );
                let what = format!("{}, dark {}, small {small}", theme.name, t.dark);
                let read = renderer.parse_svg(svg.as_bytes());
                let read = read.unwrap_or_else(|e| panic!("{what}: {e}"));
                let picture = renderer.render_parsed(&read, 1.).unwrap();
                let across = usize::try_from(picture.size(0).width.0).unwrap();
                let scale = across / SIDE;
                let mut filled = 0;
                for (i, pixel) in picture.as_bytes(0).unwrap().chunks(4).enumerate() {
                    let (x, y) = (i % across / scale, i / across / scale);
                    let inside = |v| (ROOM..ROOM + 100).contains(&v);
                    if inside(x) && inside(y) {
                        filled += usize::from(pixel[3] > 200)
                    } else {
                        assert_eq!(pixel[3], 0, "{what} reaches {x},{y}");
                    }
                }
                let part = filled as f32 / (100 * scale * 100 * scale) as f32;
                assert!((0.08..0.9).contains(&part), "{what} covers {part}");
                // Also verify the build-time compiled vector matches resvg on the 100x100 square.
                let ref_svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="50" height="50" viewBox="0 0 100 100">{shape}</svg>"#
                );
                let ref_parsed = renderer.parse_svg(ref_svg.as_bytes()).unwrap();
                let ref_pic = renderer.render_parsed(&ref_parsed, 1.).unwrap();
                let px = ref_pic.size(0).width.0 as u32;
                let actual = platform::vector::folder(key, t.dark, small, px).unwrap();
                let eb = ref_pic.as_bytes(0).unwrap();
                let ab = actual.as_bytes(0).unwrap();
                assert_eq!(eb.len(), ab.len(), "{what}: size mismatch");
                let mut sum_err = 0.0_f64;
                for (ep, ap) in eb.as_chunks::<4>().0.iter().zip(ab.as_chunks::<4>().0) {
                    let ea = f64::from(ep[3]) / 255.;
                    let aa = f64::from(ap[3]) / 255.;
                    let diff = (f64::from(ep[0]) * ea - f64::from(ap[0]) * aa).abs()
                        + (f64::from(ep[1]) * ea - f64::from(ap[1]) * aa).abs()
                        + (f64::from(ep[2]) * ea - f64::from(ap[2]) * aa).abs()
                        + (f64::from(ep[3]) - f64::from(ap[3])).abs();
                    sum_err += diff / (4. * 255.);
                }
                let mean_err = sum_err / (eb.len() / 4) as f64;
                assert!(
                    mean_err < 0.012,
                    "{what}: compiled vector differs from resvg by {mean_err:.4}"
                );
            }
        }
    }
}
/// A folder as blue or as black as its own chosen row would be lost on it.
#[::core::prelude::v1::test]
fn folders_are_seen_on_every_row() {
    for (_, theme) in new_ones() {
        for (dark, c) in [false, true].into_iter().zip(&theme.colors) {
            for small in [false, true] {
                let key = theme.chrome.folder.unwrap();
                let shape = crate::svg_art::folder_shape(key, dark, small).unwrap();
                for under in [c.list, c.selection, c.selection_idle] {
                    let best = drawn_with(&shape)
                        .into_iter()
                        .map(|color| contrast(color, rgba(under)))
                        .fold(0., f32::max);
                    assert!(best >= 3., "{} {dark} on {under:08x}: {best}", theme.name);
                }
            }
        }
    }
}
/// At the size of a tile a theme is its sidebar, its page, its chosen row
/// and its accent.
#[::core::prelude::v1::test]
fn no_new_theme_looks_like_another() {
    for (id, theme) in new_ones() {
        for (other, against) in all().enumerate().take(id) {
            for dark in [false, true] {
                let [a, b] = [id, other].map(|id| {
                    let t = resolve(id, dark, false, Touches::default());
                    let page = part(t.window, 1.);
                    [t.sidebar, t.list, t.selection, t.accent].map(|c| over(c, page))
                });
                let far: f32 = a.into_iter().zip(b).map(|(a, b)| apart(a, b)).sum();
                let (a, b) = (theme.name, against.name);
                assert!(far >= 0.17, "{a} looks like {b}, dark {dark}: {far}");
            }
        }
    }
}
/// One plain sentence that fits under the name in Settings.
#[::core::prelude::v1::test]
fn names_and_ideas_are_short() {
    for theme in all() {
        let idea = theme.idea;
        assert!(idea.chars().count() <= 82, "{}: {idea}", theme.name);
        assert!(
            idea.ends_with('.') && !idea[..idea.len() - 1].contains('.'),
            "{idea}"
        );
        assert!(
            !theme.name.contains(' ') && theme.name.len() <= 11,
            "{}",
            theme.name
        );
    }
}
