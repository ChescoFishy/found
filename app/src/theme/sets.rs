//! Themes that came after the first thirteen, one file for each family of them.
//! They are offered in this order, the quietest first. It is also what is saved,
//! so once they are released new sets and new themes go last.
use super::*;

mod bold;
mod code;
mod quiet;

pub(super) fn all() -> impl Iterator<Item = &'static Theme> {
    quiet::THEMES.iter().chain(code::THEMES).chain(bold::THEMES)
}

/// A folder with an edge in the color of the page, which is seen only once the
/// row or the cell behind it is filled with the color of the folder. gpui blends
/// the edge with what lies next to it, and next to nothing at all it would leave
/// a dark line, so a rim too thin to see goes around it.
fn edged(page: u32, shapes: &str) -> String {
    format!(
        r##"<g stroke="#{page:06x}" stroke-width="10" stroke-linejoin="round" opacity=".02">{shapes}</g><g stroke="#{page:06x}" stroke-width="6" stroke-linejoin="round">{shapes}</g>"##
    )
}
