//! What stands in for the files when there are none to show.
use super::*;

impl Browser {
    /// Why there is nothing to see, and what can be done about it.
    pub fn notice(&self, i: usize, error: Option<i32>, loading: bool, cx: &mut Cx) -> Div {
        let t = look();
        let searching = !self.panes[i].query.is_empty();
        let (icon, title, detail, privacy) = match error {
            // Reading takes no time worth a word, except for a search.
            None if loading => (
                "",
                tr(if searching { "Searching…" } else { "" }),
                String::new(),
                false,
            ),
            None if searching => (
                "magnifyingglass",
                locale::trf("No results for “%@”", &[&self.panes[i].query]),
                String::new(),
                false,
            ),
            None => ("folder", tr("This folder is empty"), String::new(), false),
            Some(libc::EPERM) => (
                "lock",
                tr("Found can’t open this folder yet"),
                tr("Give Found Full Disk Access in Privacy & Security, then try again."),
                true,
            ),
            Some(libc::EACCES) => (
                "lock",
                tr("You don’t have permission to open this folder"),
                tr("Its owner can change that with Get Info in Finder."),
                false,
            ),
            Some(code) => (
                "exclamationmark.triangle",
                tr("This folder can’t be opened"),
                platform::error(code),
                false,
            ),
        };
        col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .px(px(24.))
            .text_center()
            .when(!icon.is_empty(), |d| d.child(symbol(icon, 38., t.faint)))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.soft)
                    .child(title),
            )
            .when(!detail.is_empty(), |d| {
                d.child(
                    div()
                        .max_w(px(320.))
                        .text_size(px(12.))
                        .text_color(t.soft)
                        .child(detail),
                )
            })
            .when(privacy, |d| {
                d.child(button(tr("Open Privacy Settings…"), "Privacy Settings", cx).mt(px(6.)))
            })
    }
}
