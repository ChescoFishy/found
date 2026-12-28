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
