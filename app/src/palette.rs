//! The command palette: folders you go to, what is in this one, and every
//! command that would do something now, in one list ordered by what you type.
use super::*;
use found_core::fuzzy;
use std::borrow::Cow;
use theme::look;
use unicode_segmentation::UnicodeSegmentation;
use view::*;

const MOST: usize = 60;
const ROW: f32 = 44.;
const INPUT_HEIGHT: f32 = 54.;
const FOOTER_HEIGHT: f32 = 32.;
const TOP_PAD: f32 = 6.;

/// Leave room for whole results above the shortcut hint.
fn palette_height(window_height: f32) -> f32 {
    let frame = INPUT_HEIGHT + TOP_PAD + FOOTER_HEIGHT + 2.;
    let rows = ((window_height - 96. - frame) / ROW).floor().clamp(1., 8.);
    frame + rows * ROW
}

#[derive(Clone)]
enum Target {
    Folder(PathBuf),
    File(PathBuf),
    Command(&'static str),
}
#[derive(Clone)]
struct Candidate {
    title: String,
    /// Where it is, or the menu it is in.
    detail: String,
    symbol: &'static str,
    target: Target,
    score: i32,
}
struct Match {
    candidate: Candidate,
    positions: Vec<u32>,
}
#[derive(Default)]
pub struct Palette {
    /// What the matches are for, or will be once `ranking` is done.
    query: Option<String>,
    matches: Vec<Match>,
    revision: u64,
    /// The state of the pane the matches were made from.
    ticket: u64,
    cursor: usize,
    scroll: UniformListScrollHandle,
    ranking: Option<Task<()>>,
    /// Return can come before the matches do. It holds for this query only,
    /// so it never runs what stood first for the one before.
    activate: Option<bool>,
}
/// As the list of files shows it.
fn title(e: &Entry) -> Cow<'_, str> {
    let shown = match e.name.strip_suffix(".app") {
        Some(name) if e.is_package => name,
        _ => &e.name,
    };
    if shown.contains(':') {
        shown.replace(':', "/").into()
    } else {
        shown.into()
    }
}
/// The names of files are only borrowed: of thousands, sixty become matches.
fn rank(text: &str, known: &[Candidate], rows: &[Entry], local: &str, root: &Path) -> Vec<Match> {
    let folders: HashSet<_> = known
        .iter()
        .filter_map(|c| match &c.target {
            Target::Folder(p) => Some(p),
            _ => None,
        })
        .collect();
    let mut left = [MOST, MOST];
    let entries: Vec<_> = rows
        .iter()
        .filter(|e| !e.is_folder() || !folders.contains(&e.path))
        // With nothing typed no more than these can come into the list.
        .filter(|e| {
            let left = &mut left[usize::from(e.is_folder())];
            let fits = !text.is_empty() || *left > 0;
            *left = left.saturating_sub(1);
            fits
        })
        .collect();
    let names: Vec<_> = entries.iter().map(|e| title(e)).collect();
    let titles: Vec<_> = known
        .iter()
        .map(|c| c.title.as_str())
        .chain(names.iter().map(|n| n.as_ref()))
        .collect();
    let own = |e: &&Entry| if e.is_folder() { 90 } else { 70 };
    let scores: Vec<_> = known
        .iter()
        .map(|c| c.score)
        .chain(entries.iter().map(own))
        .collect();
    let found = fuzzy::rank(text, &titles, &scores, MOST).into_iter();
    found
        .map(|m| Match {
            candidate: known.get(m.index).cloned().unwrap_or_else(|| {
                let i = m.index - known.len();
                let e = entries[i];
                let parent = e.path.parent().unwrap_or(root);
                Candidate {
                    title: names[i].to_string(),
                    detail: if parent == root {
                        local.to_owned()
                    } else {
                        paths::short(parent)
                    },
                    symbol: "folder",
                    target: if e.is_folder() {
                        Target::Folder(e.path.clone())
                    } else {
                        Target::File(e.path.clone())
                    },
                    score: scores[m.index],
                }
            }),
            positions: m.positions,
        })
        .collect()
}
/// The parts of a title to stand out, whole letters with all their accents.
pub fn marked(title: &str, positions: &[u32]) -> Vec<std::ops::Range<usize>> {
    title
        .grapheme_indices(true)
        .map(|(at, letter)| at..at + letter.len())
        .filter(|r| positions.iter().any(|p| r.contains(&(*p as usize))))
        .collect()
}
/// The places from the sidebar and the ones visited, each once.
fn places(
    ranked: Vec<(PathBuf, i32)>,
    favorite: impl Fn(&Path) -> bool,
    disks: &[platform::Disk],
) -> Vec<Candidate> {
    let mut all: Vec<Candidate> = vec![];
    for (path, score) in ranked {
        let pinned = favorite(&path);
        let disk = disks.iter().find(|d| d.path == path);
        let (extra, symbol) = match (pinned, score, disk) {
            (_, 0, Some(_)) => (140, "externaldrive"),
            (true, 0, _) => (180, "star"),
            (true, ..) => (240, "star"),
            (_, _, Some(_)) => (200, "clock"),
            _ => (100, "clock"),
        };
        let above = path.parent().unwrap_or(&path);
        all.push(Candidate {
            title: disk.map_or_else(|| paths::shown(&path), |d| d.name.clone()),
            detail: paths::short(if pinned { &path } else { above }),
            symbol,
            target: Target::Folder(path),
            score: score + extra,
        })
    }
    all
}

impl Browser {
    pub fn close_palette(&mut self) {
        self.palette = Default::default()
    }
    pub fn rank_palette(&mut self, text: String, cx: &mut Cx) {
        if self.palette.query.as_ref() == Some(&text) {
            return;
        }
        let pane = self.pane();
        let ticket = pane.ticket;
        let rows = pane.rows.clone();
        let root = pane.path().to_owned();
        let layout = &self.settings.layout;
        let mut ranked = layout.ranked_places();
        let disks = self.custom.disks();
        for disk in disks {
            if !ranked.iter().any(|(p, _)| *p == disk.path) {
                ranked.push((disk.path.clone(), 0))
            }
        }
        ranked.retain(|(p, _)| *p != root && !self.custom.is_missing(p));
        let mut known = places(ranked, |p| layout.is_favorite(p), disks);
        let commands =
            menu::entries().filter(|e| e.cmd != "Command Palette…" && self.enabled(e.cmd));
        known.extend(commands.map(|e| Candidate {
            title: e.title(),
            detail: tr(e.menu),
            symbol: "command",
            target: Target::Command(e.cmd),
            score: 55,
        }));
        let local = tr("In this folder");
        self.palette.query = Some(text.clone());
        self.palette.activate = None;
        let work = cx
            .background_executor()
            .spawn(async move { rank(&text, &known, &rows, &local, &root) });
        // Replaces the ranking of an older query, which then never arrives.
        self.palette.ranking = Some(cx.spawn(async move |this, cx| {
            let matches = work.await;
            this.update(cx, |app, cx| {
                let f = &mut app.palette;
                f.revision += 1;
                f.matches = matches;
                f.ticket = ticket;
                f.cursor = 0;
                f.ranking = None;
                f.scroll.scroll_to_item(0, ScrollStrategy::Top);
                if let Some(tab) = f.activate.take() {
                    app.activate_soon(tab, cx)
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
    /// Commands need the window, which a task does not have.
    fn activate_soon(&self, tab: bool, cx: &mut Cx) {
        let window = cx
            .windows()
            .into_iter()
            .find(|w| w.window_id() == self.window_id);
        let this = cx.weak_entity();
        if let Some(window) = window {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| {
                    this.update(cx, |app, cx| app.activate_match(tab, w, cx))
                });
            })
        }
    }
    pub fn palette_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        let m = k.modifiers;
        let last = self.palette.matches.len().saturating_sub(1);
        match k.key.as_str() {
            "escape" => self.dismiss(w, cx),
            "enter" if !m.alt && !m.control && !m.shift => self.activate_match(m.platform, w, cx),
            "up" | "down" if !m.modified() => {
                let f = &mut self.palette;
                f.cursor = if k.key == "down" {
                    (f.cursor + 1).min(last)
                } else {
                    f.cursor.saturating_sub(1)
                };
                f.scroll.scroll_to_item(f.cursor, ScrollStrategy::Nearest);
                cx.notify();
            }
            _ => {}
        }
    }
    fn activate_match(&mut self, tab: bool, w: &mut Window, cx: &mut Cx) {
        if self.panel != "Command Palette" {
            return;
        }
        if self.palette.ranking.is_some() {
            self.palette.activate = Some(tab);
            return;
        }
        // The folder changed behind the palette, and with it perhaps what is
        // selected. The list has to say so before anything runs.
        if self.palette.ticket != self.pane().ticket {
            let text = self.palette.query.take().unwrap_or_default();
            return self.rank_palette(text, cx);
        }
        let Some(m) = self.palette.matches.get(self.palette.cursor) else {
            return;
        };
        let target = m.candidate.target.clone();
        self.dismiss(w, cx);
        match target {
            Target::Command(cmd) if self.enabled(cmd) => self.run(cmd, w, cx),
            Target::Command(_) => {}
            Target::Folder(path) if tab => self.new_tab(path, cx),
            Target::Folder(path) => self.go(path, cx),
            Target::File(path) => {
                let p = self.current();
                let here = path.parent() == Some(p.path());
                if !tab
                    && (here || !p.query.is_empty())
                    && let Some(j) = p.rows.iter().position(|r| r.path == path)
                {
                    p.select(j, Modifiers::default());
                    return self.follow(cx);
                }
                if tab && let Some(parent) = path.parent() {
                    self.new_tab(parent.to_owned(), cx)
                }
                self.show_file(path, false, cx)
            }
        }
    }
    pub fn palette(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let room = w.viewport_size();
        let count = self.palette.matches.len();
        let results = uniform_list(
            "palette-results",
            count,
            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                range.map(|i| app.match_row(i, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.palette.scroll)
        .size_full();
        let results = self.scrolled("palette-scroll", results, &self.palette.scroll, cx);
        let nothing = count == 0 && self.palette.ranking.is_none();
        let typed = self.input.read(cx).content.clone();
        col()
            .w(px(580f32.min(f32::from(room.width) - 24.)))
            .h(px(palette_height(f32::from(room.height))))
            .rounded(theme::round(22.))
            .bg(t.panel)
            .text_color(t.ink)
            .border_1()
            .border_color(t.line)
            .shadow_xl()
            .occlude()
            .overflow_hidden()
            .on_mouse_down_out(cx.listener(|app, _, w, cx| app.dismiss(w, cx)))
            .child(
                row()
                    .h(px(INPUT_HEIGHT))
                    .flex_shrink_0()
                    .pl(px(18.))
                    .pr(px(16.))
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(t.line)
                    .text_size(px(20.))
                    .font_family(t.theme.family)
                    .font_weight(FontWeight::LIGHT)
                    .child(symbol("magnifyingglass", 17., t.soft))
                    .child(div().flex_1().min_w_0().child(self.input.clone())),
            )
            .child(
                div()
                    .id("palette-list")
                    .role(Role::ListBox)
                    .aria_label(tr("Command Palette"))
                    .flex_1()
                    .min_h_0()
                    .pl(px(10.))
                    .pt(px(TOP_PAD))
                    .when_else(
                        nothing,
                        |d| {
                            d.flex()
                                .items_center()
                                .justify_center()
                                .text_color(t.soft)
                                .child(locale::trf("No results for “%@”", &[&typed]))
                        },
                        |d| d.child(results),
                    ),
            )
            .child(
                div()
                    .h(px(FOOTER_HEIGHT))
                    .flex_shrink_0()
                    .px(px(20.))
                    .pt(px(6.))
                    .text_size(px(11.))
                    .text_color(t.soft)
                    .truncate()
                    .when(
                        self.palette
                            .matches
                            .get(self.palette.cursor)
                            .is_some_and(|m| !matches!(m.candidate.target, Target::Command(_))),
                        |d| d.child(tr("⌘Return opens in a new tab")),
                    ),
            )
    }
    fn match_row(&mut self, i: usize, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let on = i == self.palette.cursor;
        let count = self.palette.matches.len();
        let revision = self.palette.revision;
        let hit = &self.palette.matches[i];
        let item = hit.candidate.clone();
        let style = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            // On the selection the accent could not be told from it.
            color: (!on).then(|| t.accent_text.into()),
            ..Default::default()
        };
        let marks = marked(&item.title, &hit.positions);
        let title = StyledText::new(item.title.clone())
            .with_highlights(marks.into_iter().map(|range| (range, style)));
        let (ink, soft) = if on {
            (t.chosen, t.chosen_soft)
        } else {
            (t.ink, t.soft)
        };
        let shortcut = match item.target {
            Target::Command(cmd) => menu::shortcut(cmd, &self.settings.shortcuts),
            _ => String::new(),
        };
        let icon = match &item.target {
            Target::File(path) => self.picture_at(path, 24., cx),
            _ => symbol_in(24., item.symbol, 15., soft),
        };
        div()
            .id(("match", revision * MOST as u64 + i as u64))
            .role(Role::ListBoxOption)
            .aria_label(item.title)
            .aria_selected(on)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(count)
            .when(on, |d| d.aria_active_descendant())
            .w_full()
            .h(px(ROW))
            .pb(px(2.))
            .pr(px(13.))
            .child(
                row()
                    .size_full()
                    .px(px(8.))
                    .gap(px(10.))
                    .rounded(theme::round(8.))
                    .text_color(ink)
                    .when(on, |d| d.bg(t.selection))
                    .when(!on, |d| d.hover(move |s| s.bg(t.hover)))
                    .child(icon)
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(div().truncate().text_size(px(13.)).child(title))
                            .when(!item.detail.is_empty(), |d| {
                                d.child(
                                    div()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis_start()
                                        .text_size(px(11.))
                                        .text_color(soft)
                                        .child(item.detail),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.))
                            .text_color(soft)
                            .child(shortcut),
                    ),
            )
            .on_click(cx.listener(move |app, e: &ClickEvent, w, cx| {
                // Never run a different command if the query changed mid-click.
                if app.palette.ranking.is_some() || app.palette.revision != revision {
                    return;
                }
                app.palette.cursor = i;
                app.activate_match(e.modifiers().platform, w, cx);
                cx.notify()
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn results_fit_between_input_and_shortcut_hint() {
        for height in [380., 480., 540., 660., 900.] {
            let panel = palette_height(height);
            let list = panel - INPUT_HEIGHT - TOP_PAD - FOOTER_HEIGHT - 2.;
            assert!(panel <= height - 96.);
            assert_eq!(list % ROW, 0.);
            assert!((ROW..=8. * ROW).contains(&list));
        }
    }
    fn candidate(title: &str, target: Target, score: i32) -> Candidate {
        Candidate {
            title: title.into(),
            detail: String::new(),
            symbol: "",
            target,
            score,
        }
    }
    #[::core::prelude::v1::test]
    fn favorites_come_first_and_accents_do_not_matter() {
        let known = [
            candidate("Árbol", Target::Command("Open"), 55),
            candidate("Projects", Target::Folder("/Projects".into()), 180),
        ];
        let first = |text| rank(text, &known, &[], "", Path::new("/"));
        assert_eq!(first("")[0].candidate.title, "Projects");
        let hits = first("ar");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].positions, [0, 2]);
    }
    #[::core::prelude::v1::test]
    fn marks_cover_whole_letters() {
        // An e with its accent as a character of its own.
        let title = "Cafe\u{301} x";
        assert_eq!(marked(title, &[3]).first(), Some(&(3..6)));
        assert!(marked(title, &[]).is_empty());
    }
    #[::core::prelude::v1::test]
    fn a_favorite_stays_ahead_once_it_was_visited() {
        let ranked = [("/new", 0), ("/used", 30), ("/disk", 0), ("/other", 30)];
        let ranked = ranked.map(|(p, s)| (PathBuf::from(p), s)).to_vec();
        let disks = [platform::Disk {
            path: "/disk".into(),
            name: "Backup".into(),
            symbol: "externaldrive",
            ejectable: true,
        }];
        let all = places(
            ranked,
            |p| p == Path::new("/new") || p == Path::new("/used"),
            &disks,
        );
        let scores: Vec<_> = all.iter().map(|c| (c.title.as_str(), c.score)).collect();
        assert_eq!(
            scores,
            [("new", 180), ("used", 270), ("Backup", 140), ("other", 130)]
        );
    }
}
