//! What stands in for the files when there are none to show.
use super::*;

impl Browser {
    /// A single static placeholder, aligned with the first row. Most folders
    /// arrive before the delay, so navigating locally doesn't flash a skeleton.
    fn loading_placeholder(&self, i: usize, searching: bool) -> Div {
        let p = &self.panes[i];
        let t = look();
        let block = || div().rounded(px(4.)).bg(t.line);
        let placeholder = if p.opts.mode == 0 {
            col()
                .mt(px(p.grid.margin + 8.))
                .ml(px(p.grid.margin))
                .w(px(p.grid.slot))
                .items_center()
                .gap(px(8.))
                .child(block().size(px(p.grid.side)))
                .child(block().h(px(9.)).w(px(p.grid.width * 0.6)))
        } else {
            row()
                .mt(px(4.))
                .h(px(theme::row_height_at(
                    self.settings.density,
                    self.settings.zoom,
                )))
                .pl(px(if p.opts.mode == 1 { 28. } else { 16. }))
                .gap(px(7.))
                .child(block().size(px(theme::list_icon(self.settings.zoom))))
                .child(block().h(px(9.)).w(px(112.)))
        };
        div().size_full().overflow_hidden().child(
            div()
                .id(("loading-status", i))
                .role(Role::Status)
                .aria_label(tr(if searching {
                    "Searching…"
                } else {
                    "Loading folder…"
                }))
                .child(placeholder.with_animation(
                    ("loading", p.ticket),
                    Animation::new(std::time::Duration::from_millis(160)),
                    |d, progress| d.when(progress < 1., |d| d.invisible()),
                )),
        )
    }
    /// Why there is nothing to see, and what can be done about it.
    pub fn notice(&self, i: usize, error: Option<i32>, loading: bool, cx: &mut Cx) -> Div {
        let t = look();
        let searching = !self.panes[i].query.is_empty();
        if loading && error.is_none() {
            return self.loading_placeholder(i, searching);
        }
        if t.theme.chrome.table && !searching && error.is_none() {
            return div().size_full().child(
                div()
                    .id("empty")
                    .role(Role::Status)
                    .aria_label(tr("This folder is empty")),
            );
        }
        let (icon, title, detail, action) = match error {
            None if searching => (
                "magnifyingglass",
                locale::trf("No results for “%@”", &[&self.panes[i].query]),
                String::new(),
                None,
            ),
            None => ("folder", tr("This folder is empty"), String::new(), None),
            Some(libc::EPERM) => (
                "lock",
                tr("Found can’t open this folder yet"),
                tr("Turn on Found in Full Disk Access, then quit and reopen Found if asked."),
                Some((tr("Open Full Disk Access…"), "Privacy Settings")),
            ),
            Some(libc::EACCES) => (
                "lock",
                tr("You don’t have permission to open this folder"),
                tr("Its owner can change that with Get Info in Finder."),
                None,
            ),
            Some(code) => (
                "exclamationmark.triangle",
                tr("This folder can’t be opened"),
                platform::error(code),
                None,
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
                    .text_color(t.ink)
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
            .when_some(action, |d, (label, cmd)| {
                d.child(button(label, cmd, cx).mt(px(6.)))
            })
    }
}
