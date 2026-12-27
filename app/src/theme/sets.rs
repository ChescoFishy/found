//! Themes that came after the first thirteen, one file for each family of them.
//! What is saved is the place in this order: new sets and new themes go last.
use super::*;

mod bold;
mod code;
mod quiet;

pub(super) fn all() -> impl Iterator<Item = &'static Theme> {
    code::THEMES.iter().chain(quiet::THEMES).chain(bold::THEMES)
}
