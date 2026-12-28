//! What stands in for the files when there are none to show.
use super::*;

impl Browser {
    /// A single static placeholder, aligned with the first row. Most folders
    /// arrive before the delay, so navigating locally doesn't flash a skeleton.
    fn loading_placeholder(&self, i: usize, searching: bool) -> Div {
        let p = &self.panes[i];
        let t = look();
        let block = || div().rounded(theme::round(4.)).bg(t.line);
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
    /// Why there is nothing to see, and the one thing that helps.
    pub fn notice(&self, i: usize, path: &Path, why: Why, cx: &mut Cx) -> Div {
        let t = look();
        let searching = !self.panes[i].query.is_empty();
        if why.loading && why.error.is_none() {
            return self.loading_placeholder(i, searching);
        }
        if searching && why.error.is_none() {
            return self.nothing_found(i, cx);
        }
        let trash = path == home().join(".Trash");
        if t.theme.chrome.table && why.error.is_none() && why.unseen == 0 {
            return div().size_full().child(
                div()
                    .id("empty")
                    .role(Role::Status)
                    .aria_label(tr("This folder is empty")),
            );
        }
        let up = Some((tr("Enclosing Folder"), "Enclosing Folder"));
        let again = Some((tr("Try Again"), "Reload"));
        let (icon, title, detail, action) = match why.error {
            None if why.unseen > 0 => (
                "eye.slash",
                tr("Everything in here is hidden"),
                locale::count(why.unseen),
                Some((tr("Show Hidden Files"), "Show Hidden Files")),
            ),
            None if self.panes[i].only_changes() => (
                "checkmark.circle",
                self.gone_from(i, path)
                    .unwrap_or_else(|| tr("Nothing changed here")),
                String::new(),
                Some((tr("Show Everything"), projects::changed::ONLY)),
            ),
            None if trash => ("trash", tr("The Trash is empty"), String::new(), None),
            None if archive::covers(path) => {
                ("folder", tr("This folder is empty"), String::new(), None)
            }
            None => (
                "folder",
                tr("This folder is empty"),
                String::new(),
                Some(if self.clip.files > 0 {
                    (self.paste_title(), "Paste")
                } else {
                    (tr("New Folder"), "New Folder")
                }),
            ),
            Some(code) if let Some(why) = archive::Trouble::from_code(code) => match why {
                archive::Trouble::Away => (
                    "icloud",
                    tr("In iCloud"),
                    tr("Open it to download it and see what is in it."),
                    None,
                ),
                why => (
                    "archivebox",
                    tr("Found can’t open this archive"),
                    why.words(),
                    Some((tr("Open in Default App"), "Open in Default App")),
                ),
            },
            Some(libc::EPERM) => (
                "lock",
                tr("Found can’t open this folder yet"),
                tr("Turn on Found in Full Disk Access, then quit and reopen Found if asked."),
                Some((access::button_label(), "Privacy Settings")),
            ),
            Some(libc::EACCES) => (
                "lock",
                tr("You don’t have permission to open this folder"),
                tr("Its owner can change that with Get Info in Finder."),
                up,
            ),
            Some(libc::ENOENT) if let Some(disk) = disk(path) => (
                "externaldrive.badge.xmark",
                tr("This disk is not connected"),
                locale::trf("Connect “%@” to see what is on it.", &[&disk]),
                again,
            ),
            Some(libc::ENOENT) if let Some(gone) = self.cleaned_at(path) => (
                "icloud.and.arrow.down",
                locale::trf("“%@” was cleaned", &[&gone.title]),
                tr("Found removed this repository because nobody used it."),
                gone.is_cloneable()
                    .then(|| (tr("Clone Again"), "Clone Cleaned Repository")),
            ),
            Some(libc::ENOENT | libc::ENOTDIR) => (
                "questionmark.folder",
                tr("This folder is no longer here"),
                tr("It was moved, renamed or deleted."),
                up,
            ),
            Some(
                code @ (libc::EIO
                | libc::ENXIO
                | libc::ENODEV
                | libc::ESTALE
                | libc::ETIMEDOUT
                | libc::ENOTCONN),
            ) => (
                "externaldrive.badge.exclamationmark",
                tr("This disk does not answer"),
                platform::error(code),
                again,
            ),
            Some(code) => (
                "exclamationmark.triangle",
                tr("This folder can’t be opened"),
                platform::error(code),
                again,
            ),
        };
        // Commands are about the column with the keyboard, not the next one.
        let action = action.filter(|(_, cmd)| why.active || *cmd == "Privacy Settings");
        // In a column it is one of several things to look at.
        let small = why.narrow;
        let words = col()
            .id("notice")
            .role(Role::Status)
            .aria_label(title.clone())
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(if small { 12. } else { 14. }))
                    .when(!small, |d| d.font_weight(FontWeight::MEDIUM))
                    .text_color(if small { t.soft } else { t.ink })
                    .child(title),
            )
            .when(!detail.is_empty(), |d| {
                d.child(
                    div()
                        .max_w(px(320.))
                        .text_size(px(if small { 11. } else { 12. }))
                        .text_color(t.soft)
                        .child(detail),
                )
            });
        col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .px(px(if small { 14. } else { 24. }))
            .text_center()
            .font_family(t.theme.details)
            .child(symbol(icon, if small { 20. } else { 30. }, t.faint))
            .child(words)
            .when_some(action, |d, (label, cmd)| {
                d.child(button(label, cmd, cx).mt(px(4.)))
            })
    }
}
/// What is known about files that are not there to be seen.
#[derive(Default)]
pub struct Why {
    pub error: Option<i32>,
    pub loading: bool,
    /// Files there are, but hidden.
    pub unseen: usize,
    pub narrow: bool,
    /// Whether commands would be about this folder.
    pub active: bool,
}
/// The name of the disk a path is on, if it is one that can be taken away.
fn disk(path: &Path) -> Option<String> {
    let mut parts = path.strip_prefix("/Volumes").ok()?.components();
    Some(
        parts
            .next()?
            .as_os_str()
            .to_string_lossy()
            .replace(':', "/"),
    )
}
/// How many files a folder has that don't show. Finder leaves a note on its
/// own windows almost everywhere, which nobody would look for.
pub fn unseen(path: &Path, hidden: listing::Hidden) -> usize {
    if hidden == listing::Hidden::All {
        return 0;
    }
    let order = settings::Options::default().order();
    let stop = Default::default();
    let all = archive::list(path, listing::Hidden::All, order, &stop).unwrap_or_default();
    let notes = [".DS_Store", ".localized"];
    all.iter()
        .filter(|e| !notes.contains(&e.name.as_str()))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn disks_have_names_and_folders_don_t() {
        let disk = |path: &str| disk(Path::new(path));
        assert_eq!(disk("/Volumes/Backup/old").as_deref(), Some("Backup"));
        assert_eq!(disk("/Volumes/a:b").as_deref(), Some("a/b"));
        assert_eq!(disk("/Volumes"), None);
        assert_eq!(disk("/Users/Volumes/x"), None);
    }
    #[::core::prelude::v1::test]
    fn finder_s_notes_don_t_count_as_hidden_files() {
        let dir = std::env::temp_dir().join(format!("found-unseen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".DS_Store"), "").unwrap();
        assert_eq!(unseen(&dir, listing::Hidden::None), 0);
        std::fs::write(dir.join(".env"), "").unwrap();
        assert_eq!(unseen(&dir, listing::Hidden::None), 1);
        assert_eq!(unseen(&dir, listing::Hidden::All), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
