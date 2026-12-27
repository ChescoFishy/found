//! The shapes a theme chooses for tabs, for the groups of the toolbar and for
//! headings. The toolbar, the search field and the samples in Settings all ask
//! here, so that they agree.
use super::*;

impl Look {
    /// How high a group of the toolbar is.
    pub fn tool_height(&self) -> f32 {
        if self.theme.compact || self.tools != ToolStyle::Tray {
            28.
        } else {
            36.
        }
    }
    /// How wide the button of a symbol is.
    pub fn tool_width(&self) -> f32 {
        if self.tools == ToolStyle::Tray {
            40.
        } else {
            34.
        }
    }
    /// Every view in a capsule of its own, as Finder has them.
    pub fn capsules(&self) -> bool {
        self.theme.chrome.glass_tools && self.tools == ToolStyle::Tray
    }
    fn tool_corner(&self) -> Pixels {
        if self.tools == ToolStyle::Tray {
            px(9999.)
        } else {
            px(self.theme.chrome.corner)
        }
    }
    /// What lies under the open tab, for tabs that grow out of it.
    pub fn tab_ground(&self) -> Rgba {
        if self.bar_shown && self.path_bar().top {
            self.bar
        } else {
            self.list
        }
    }
}
/// The outline of one button in a group.
pub fn tool_shape<T: Styled>(button: T) -> T {
    button.rounded(look().tool_corner())
}
/// What the buttons of one group stand on.
pub fn tool_plate<T: Styled>(plate: T) -> T {
    let t = look();
    let plate = tool_shape(plate);
    match t.tools {
        ToolStyle::Tray if t.theme.modern => raised(plate.bg(t.tool_fill())),
        ToolStyle::Tray => plate.bg(t.tool_fill()),
        ToolStyle::Bare => plate,
        ToolStyle::Outline => plate.border_1().border_color(t.line),
    }
}
/// The search field in the toolbar. It has an edge or a ground in every style,
/// as a place to type in has to be seen.
pub fn tool_field<T: Styled>(field: T) -> T {
    let t = look();
    let field = field.border_1().border_color(rgba(0));
    match t.tools {
        ToolStyle::Bare => tool_shape(field).bg(t.button),
        _ => tool_plate(field),
    }
}
/// The mark behind the one of several buttons that is on.
pub fn tool_mark() -> Div {
    let t = look();
    let mark = div().absolute().bg(t.pressed);
    match t.tools {
        ToolStyle::Tray => mark.inset(px(3.)).rounded_full(),
        ToolStyle::Bare => tool_shape(mark.inset_0()),
        ToolStyle::Outline => mark
            .inset(px(2.))
            .rounded(px((t.theme.chrome.corner - 3.).max(0.))),
    }
}

/// Every letter of these is as wide as the next, a thin space included.
fn is_mono(family: &str) -> bool {
    ["Menlo", "Monaco", "Courier", "Mono"]
        .iter()
        .any(|name| family.contains(name))
}
/// The words over a section of the sidebar or a column, as the theme sets them.
pub fn heading(title: String, family: &str) -> String {
    if look().theme.chrome.heads == HeadStyle::Plain {
        return title;
    }
    caps(&title, !is_mono(family))
}
/// gpui knows no letter spacing; hair spaces come to about the same.
fn caps(title: &str, spaced: bool) -> String {
    let title = title.to_uppercase();
    if !spaced {
        return title;
    }
    let mut out = String::with_capacity(title.len() * 4);
    for letter in title.chars() {
        if !out.is_empty() {
            out.push('\u{200A}')
        }
        out.push(letter)
    }
    out
}
/// Capitals look larger than small letters of the same size.
pub fn heading_size(size: f32) -> f32 {
    match look().theme.chrome.heads {
        HeadStyle::Plain => size,
        HeadStyle::Caps => (size - 1.).max(9.),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TABS: [TabStyle; 3] = [TabStyle::Capsule, TabStyle::Flat, TabStyle::Underline];
    const TOOLS: [ToolStyle; 3] = [ToolStyle::Tray, ToolStyle::Bare, ToolStyle::Outline];

    #[::core::prelude::v1::test]
    fn capitals_are_spaced_out_unless_letters_are_all_as_wide() {
        assert_eq!(caps("Size", true), "S\u{200A}I\u{200A}Z\u{200A}E");
        assert_eq!(caps("Tamaño", false), "TAMAÑO");
        assert!(is_mono(MONO) && is_mono("JetBrains Mono") && !is_mono(SYSTEM));
    }
    /// Any theme can be given any shape, and without a plate its words stand
    /// on the window itself.
    #[::core::prelude::v1::test]
    fn tabs_and_tools_can_be_read_in_every_shape() {
        for (id, theme) in all().enumerate() {
            for (n, gradient) in (0..18).zip([None, Some(STEPS)].into_iter().cycle()) {
                let touches = Touches {
                    tabs: Some(TABS[n / 2 % 3]),
                    tools: Some(TOOLS[n / 6]),
                    gradient,
                    ..Default::default()
                };
                if touches.tabs == Some(TabStyle::Capsule) && touches.tools == Some(ToolStyle::Tray)
                {
                    continue;
                }
                for (dark, strong) in [(false, false), (true, false), (false, true), (true, true)] {
                    let t = resolve(id, dark, strong, touches);
                    let window = over(t.window, if dark { rgb(0xFFFFFF) } else { rgb(0) });
                    let base = if theme.modern {
                        over(t.toolbar_base(), window)
                    } else {
                        window
                    };
                    for ground in [base, over(t.head_top, base)] {
                        for (ink, on, needed) in [
                            (t.ink, ground, 4.5),
                            (t.soft, ground, 4.5),
                            (t.soft, over(t.hover, ground), 4.5),
                            (t.soft, over(t.button, ground), 4.5),
                            (t.ink, over(t.pressed, ground), 4.5),
                            (t.ink, over(t.tab_ground(), window), 4.5),
                            // The gradient ends above the tabs.
                            (t.accent, base, 3.),
                        ] {
                            let ratio = contrast(over(ink, on), on);
                            assert!(
                                ratio >= needed,
                                "{} {touches:?} {dark} {ink:?} on {on:?}: {ratio}",
                                theme.name
                            );
                        }
                    }
                }
            }
        }
    }
}
