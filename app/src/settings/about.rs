//! The page about Found itself: its version and updates, the introduction, where
//! it lives, and the licenses of what it is made with.
use super::*;
use dialog::{heading, sheet};
use locale::trf;
use view::{button, col, main_button, row, symbol};

pub const PAGE: &str = "About";
/// The sheet, as `panel` calls it.
pub const LICENSES: &str = "Licenses";
const FOUND_LICENSE: &str = "Found License";
const LICENSE_TEXT: &str = include_str!("../../../LICENSE");
const WEBSITE: &str = "https://found-explorer.vercel.app";
const SOURCE: &str = "https://github.com/ChescoFishy/found";
const ISSUES: &str = "https://github.com/ChescoFishy/found/issues";
const ICON: f32 = 88.;
const LINE: f32 = 15.;
const ROW: f32 = 28.;
/// Letters to a line of a license, which fills the sheet.
const WIDE: usize = 80;

/// Something Found is built with, and which of the texts it comes with.
#[derive(serde::Deserialize)]
struct Library {
    name: String,
    version: String,
    license: String,
    texts: Vec<usize>,
}
/// Made by `scripts/licenses.py`.
#[derive(serde::Deserialize)]
struct Licenses {
    texts: Vec<String>,
    libraries: Vec<Library>,
}
impl Licenses {
    fn read() -> Option<Self> {
        let packed = include_bytes!("../../resources/licenses.json.gz");
        serde_json::from_reader(flate2::bufread::GzDecoder::new(&packed[..])).ok()
    }
    /// All a library says, in lines that fit.
    fn lines(&self, library: &Library) -> Vec<SharedString> {
        let texts = library.texts.iter().filter_map(|n| self.texts.get(*n));
        let mut lines = vec![];
        for text in texts {
            if !lines.is_empty() {
                lines.extend(["".into(), "—".repeat(WIDE / 2).into(), "".into()])
            }
            lines.extend(text.lines().flat_map(folded))
        }
        lines
    }
}
/// A line in pieces of at most `WIDE` letters, between words where there are any.
fn folded(line: &str) -> Vec<SharedString> {
    let line = line.replace('\t', "    ");
    let mut left = line.as_str();
    let mut all = vec![];
    while let Some((end, _)) = left.char_indices().nth(WIDE) {
        let start = left.len() - left.trim_start().len();
        let at = left[..end].rfind(' ').filter(|at| *at > start).unwrap_or(end);
        all.push(left[..at].trim_end().to_owned().into());
        left = left[at..].trim_start()
    }
    all.push(left.to_owned().into());
    all
}
#[derive(Default)]
pub struct About {
    icon: Option<Arc<RenderImage>>,
    licenses: Option<Arc<Licenses>>,
    /// The license that is open: `None` is Found's own GPL-3.0 text.
    open: Option<(Option<usize>, Arc<Vec<SharedString>>)>,
    list: UniformListScrollHandle,
    text: UniformListScrollHandle,
}

impl Browser {
    fn about_icon(&mut self, cx: &App) -> Option<Arc<RenderImage>> {
        if self.about.icon.is_none() {
            let svg = cx.svg_renderer();
            let side = DevicePixels((ICON * 2.) as i32);
            let drawing = svg.parse_svg(include_bytes!("../../../assets/icon.svg")).ok()?;
            let icon = svg.render_parsed(&drawing, SvgSize::Size(size(side, side)));
            self.about.icon = icon.ok()
        }
        self.about.icon.clone()
    }
    pub(super) fn about_page(&mut self, cx: &mut Cx) -> Div {
        let t = theme::look();
        let icon = self.about_icon(cx);
        let s = &self.settings;
        let version = trf("Version %@", &[&update::VERSION]);
        let title = if platform::is_developer_build() {
            "Found (Developer)"
        } else {
            "Found"
        };
        let top = col()
            .items_center()
            .pb(px(18.))
            .children(icon.map(|icon| platform::paint(icon).size(px(ICON))))
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(div().text_color(t.soft).child(tr("File manager for macOS")))
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(12.))
                    .text_color(t.soft)
                    .child(version.clone()),
            )
            .children(platform::build_commit().map(|commit| {
                div()
                    .mt(px(2.))
                    .font_family(theme::MONO)
                    .text_size(px(11.))
                    .text_color(t.faint)
                    .child(commit)
            }));
        let (state, act, cmd) = match update::standing(cx) {
            update::Standing::New(words) => (words, "See Update", "See Update"),
            update::Standing::Newest => (
                tr("Found is up to date"),
                "Check for Updates…",
                "Check for Updates…",
            ),
            update::Standing::Unknown => {
                (version.clone(), "Check for Updates…", "Check for Updates…")
            }
        };
        let link = |title: &str, cmd: &'static str, cx: &mut Cx| {
            row().child(button(tr(title), cmd, cx).h(px(21.)))
        };
        let form = Form::default().section(tr("Updates"));
        let form = if update::is_disabled() {
            form.row(
                tr("Developer build"),
                div().text_size(px(12.)).text_color(t.soft).child(version),
            )
            .note(tr("Developer builds do not install updates automatically."))
        } else {
            form.status(state, String::new(), tr(act), cmd, cx)
                .toggle(
                    "updates",
                    tr("Look for updates every day"),
                    !s.no_updates,
                    cx,
                    |app, _, cx| app.set(cx, |s| s.no_updates = !s.no_updates),
                )
                .note(tr(
                    "Found looks on GitHub. It sends nothing about you or your files.",
                ))
        };
        let form = form
            .section(tr("Introduction"))
            .row(
                tr("Welcome to Found"),
                link("Replay Introduction…", "Welcome to Found", cx),
            )
            .toggle(
                "developer",
                tr("Introduction for developers"),
                s.developer,
                cx,
                |app, _, cx| app.set(cx, |s| s.developer = !s.developer),
            )
            .section(tr("More"))
            .row(tr("Website"), link("Open", "Open Website", cx))
            .row(tr("Source code"), link("Open on GitHub", "Open Source Code", cx))
            .row(tr("License"), link("GPL-3.0-only", FOUND_LICENSE, cx))
            .row(
                tr("Something wrong or missing?"),
                link("Report a Problem", "Report a Problem", cx),
            )
            .row(
                tr("What Found is built with"),
                link("View Licenses…", LICENSES, cx),
            );
        col().child(top).child(form)
    }
    /// The commands of the page. False if this is not one of them.
    pub(super) fn about_command(&mut self, cmd: &str, w: &mut Window, cx: &mut Cx) -> bool {
        match cmd {
            "Open Website" => platform::visit(WEBSITE),
            "Open Source Code" => platform::visit(SOURCE),
            "Report a Problem" => platform::visit(ISSUES),
            LICENSES => {
                if self.about.licenses.is_none() {
                    self.about.licenses = Licenses::read().map(Arc::new)
                }
                self.about.open = None;
                self.panel = LICENSES;
                w.focus(&self.focus, cx)
            }
            FOUND_LICENSE => {
                if self.about.licenses.is_none() {
                    self.about.licenses = Licenses::read().map(Arc::new)
                }
                let lines = LICENSE_TEXT.lines().flat_map(folded).collect();
                self.about.open = Some((None, Arc::new(lines)));
                self.about.text = Default::default();
                self.panel = LICENSES;
                w.focus(&self.focus, cx)
            }
            "All Licenses" => self.about.open = None,
            _ => return false,
        }
        cx.notify();
        true
    }
    fn open_license(&mut self, n: usize, cx: &mut Cx) {
        let Some(all) = &self.about.licenses else {
            return;
        };
        let lines = all.libraries.get(n).map(|library| all.lines(library));
        self.about.open = lines.map(|lines| (Some(n), Arc::new(lines)));
        self.about.text = Default::default();
        cx.notify()
    }
    pub fn licenses_sheet(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = theme::look();
        let high = (f32::from(w.viewport_size().height) - 190.).clamp(120., 400.);
        let place = div()
            .h(px(high))
            .flex_shrink_0()
            .rounded(theme::round(8.))
            .overflow_hidden()
            .bg(t.hover);
        let close = main_button(tr("Close"), "Dismiss", cx);
        let Some(all) = self.about.licenses.clone() else {
            return sheet(560.).child(row().justify_end().child(close));
        };
        let sheet = sheet(560.);
        if let Some((which, lines)) = &self.about.open {
            let (name, detail) = match which {
                Some(n) => {
                    let Some(library) = all.libraries.get(*n) else {
                        return sheet.child(row().justify_end().child(close));
                    };
                    (
                        library.name.clone(),
                        format!("{} {}", library.version, library.license),
                    )
                }
                None => (
                    "Found".to_owned(),
                    format!("{} GPL-3.0-only", update::VERSION),
                ),
            };
            let lines = lines.clone();
            let list = uniform_list("license", lines.len(), move |range, _, _| {
                range
                    .filter_map(|n| lines.get(n))
                    .map(|line| {
                        div()
                            .h(px(LINE))
                            .px(px(12.))
                            .whitespace_nowrap()
                            .child(line.clone())
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(&self.about.text)
            .py(px(10.))
            .size_full();
            let list = self.scrolled("license-bar", list, &self.about.text, cx);
            return sheet
                .child(
                    col()
                        .gap(px(3.))
                        .child(heading(name))
                        .child(div().text_size(px(12.)).text_color(t.soft).child(detail)),
                )
                .child(
                    place
                        .font_family(theme::MONO)
                        .text_size(px(10.))
                        .child(list),
                )
                .child(
                    row()
                        .child(button(tr("All Licenses"), "All Licenses", cx))
                        .child(div().flex_1())
                        .child(close),
                );
        }
        let count = all.libraries.len();
        let rows = all.clone();
        let list = uniform_list(
            "licenses",
            count,
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                let t = theme::look();
                let hover = t.hover;
                let row_of = |n: usize, cx: &mut Cx| {
                    let library = rows.libraries.get(n)?;
                    let line = row()
                        .id(n)
                        .role(Role::Button)
                        .aria_label(library.name.clone())
                        .w_full()
                        .h(px(ROW))
                        .px(px(12.))
                        .gap(px(6.))
                        .hover(move |s| s.bg(hover))
                        .on_click(cx.listener(move |app, _, _, cx| app.open_license(n, cx)))
                        .child(div().flex_shrink_0().child(library.name.clone()))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(11.))
                                .text_color(t.soft)
                                .child(library.version.clone()),
                        )
                        .child(
                            div()
                                .max_w(px(230.))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(t.soft)
                                .child(library.license.clone()),
                        )
                        .child(symbol("chevron.right", 9., t.faint));
                    Some(line)
                };
                range.filter_map(|n| row_of(n, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.about.list)
        .py(px(4.))
        .size_full();
        let list = self.scrolled("licenses-bar", list, &self.about.list, cx);
        sheet
            .child(
                col()
                    .gap(px(3.))
                    .child(heading(tr("Licenses")))
                    .child(div().text_size(px(12.)).text_color(t.soft).child(trf(
                        "Found is built with the work of others: %d libraries, all of them open source.",
                        &[&count],
                    ))),
            )
            .child(place.child(list))
            .child(row().justify_end().child(close))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// After an update of the libraries, run `scripts/licenses.py`.
    #[::core::prelude::v1::test]
    fn the_licenses_are_those_of_what_is_built_in() {
        let all = Licenses::read().unwrap();
        let lock = include_str!("../../Cargo.lock");
        for library in &all.libraries {
            let Library { name, version, .. } = library;
            let entry = format!("name = \"{name}\"\nversion = \"{version}\"\n");
            assert!(version.is_empty() || lock.contains(&entry), "{name} {version}");
            let lines = all.lines(library);
            assert!(lines.iter().any(|line| !line.is_empty()), "{name}");
            assert!(lines.iter().all(|line| line.chars().count() <= WIDE), "{name}");
        }
        // And nothing that is asked for by name is missing.
        let wanted = include_str!("../../Cargo.toml");
        let wanted = wanted.split("[dependencies]").nth(1).unwrap();
        let wanted = wanted.split("\n[").next().unwrap();
        for line in wanted.lines().filter(|l| l.starts_with(char::is_alphabetic)) {
            let name = line.split(" = ").next().unwrap();
            let known = all.libraries.iter().any(|library| library.name == name);
            assert!(known || name == "found-core", "{name}");
        }
    }
    #[::core::prelude::v1::test]
    fn long_lines_end_between_words() {
        let line = format!("{} {}", "a".repeat(60), "b".repeat(60));
        assert_eq!(folded(&line), ["a".repeat(60), "b".repeat(60)]);
        assert_eq!(folded(&"é".repeat(WIDE + 5)), ["é".repeat(WIDE), "é".repeat(5)]);
        assert_eq!(folded(""), [""]);
    }
    #[::core::prelude::v1::test]
    fn found_license_folds_to_sheet_width() {
        let lines: Vec<_> = LICENSE_TEXT.lines().flat_map(folded).collect();
        assert!(lines.iter().any(|l| l.contains("GNU GENERAL PUBLIC LICENSE")));
        assert!(lines.iter().all(|l| l.chars().count() <= WIDE));
    }
}
