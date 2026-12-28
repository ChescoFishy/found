//! The last step: the projects in the home folder, listed as they are found.
//! All of them are chosen, and what is not wanted in Projects is taken out here.
use super::*;
use locale::trf;
use projects::find::{Candidate, Search};

const LINE: f32 = 46.;

impl Browser {
    pub(super) fn look_for_projects(&mut self, cx: &mut Cx) {
        self.intro.cursor = 0;
        self.find_projects(|app| &mut app.intro.search, cx)
    }
    pub(super) fn project_key(&mut self, key: &str, cx: &mut Cx) {
        let i = &mut self.intro;
        let last = i.search.found.len() - 1;
        match key {
            "up" => i.cursor = i.cursor.saturating_sub(1),
            "down" => i.cursor = (i.cursor + 1).min(last),
            _ => {
                let id = i.search.found[i.cursor.min(last)].id.clone();
                i.search.toggle(&id)
            }
        }
        i.scroll.scroll_to_item(i.cursor);
        cx.notify()
    }
    pub(super) fn projects_step(&mut self, cx: &mut Cx) -> Div {
        let search = &self.intro.search;
        let explain = if !search.done {
            tr(
                "Found looks for Git repositories in your whole home folder. Nothing is changed and nothing leaves your Mac.",
            )
        } else if search.found.is_empty() {
            tr("There are none in your home folder yet. Clone or add one from Projects whenever you like.")
        } else {
            tr("Uncheck what you don’t want in Projects. It stays on your disk, and you can show it again later.")
        };
        // Found may look, but macOS still asks for some of the folders.
        let asks = self.intro.access == Some(false) && !search.done;
        let hint = asks.then(|| {
            col()
                .gap(px(10.))
                .child(setup::note(tr(
                    "Full Disk Access is off, so macOS will ask about Desktop, Documents and Downloads. Allow them to find what is inside.",
                )))
                .when(!self.intro.alone, |d| {
                    d.child(
                        row().child(
                            pill("give-access", tr("Turn On Full Disk Access"), false)
                                .bg(rgb(0x303744))
                                .on_click(cx.listener(|app, _, _, cx| app.intro_to(ACCESS, cx))),
                        ),
                    )
                })
        });
        div()
            .size_full()
            .child(
                column(tr("Find your projects"))
                    .child(words(explain))
                    .children(hint),
            )
            .child(stage().child(self.found_list(cx)))
    }
    fn found_list(&self, cx: &mut Cx) -> Div {
        let search = &self.intro.search;
        let count = search.found.len();
        let all = search.left_out.is_empty();
        let head = row()
            .h(px(40.))
            .flex_shrink_0()
            .px(px(14.))
            .border_b_1()
            .border_color(rgb(EDGE))
            .text_size(px(13.))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::MEDIUM)
                    .child(match count {
                        0 if !search.done => tr("Projects"),
                        1 => tr("1 project"),
                        _ => trf("%d projects", &[&count]),
                    }),
            )
            .when(count > 0, |d| {
                d.child(
                    pill(
                        "all",
                        tr(if all { "Uncheck All" } else { "Check All" }),
                        false,
                    )
                    .h(px(24.))
                    .px(px(9.))
                    .text_size(px(12.))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.intro.search.toggle_all();
                        cx.notify()
                    })),
                )
            });
        let rows = search
            .found
            .iter()
            .enumerate()
            .map(|(i, one)| self.found_row(i, one, cx));
        let body = if count > 0 {
            div()
                .id("found")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.intro.scroll)
                .p(px(6.))
                .children(rows)
                .into_any_element()
        } else {
            col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .text_size(px(13.))
                .text_color(chalk(0.6))
                .child(symbol(projects::PROJECTS, 30., chalk(0.35)))
                .when(!search.on, |d| {
                    d.child(tr(if search.done {
                        "No Git repositories found"
                    } else {
                        "Your projects will be listed here"
                    }))
                })
                .into_any_element()
        };
        col()
            .absolute()
            .top(px(14.))
            .left_0()
            .w_full()
            .h(px(STAGE.size.height - 14.))
            .rounded(px(10.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(EDGE))
            .bg(rgb(DEEP))
            .child(head)
            .child(body)
            .child(status(search))
    }
    fn found_row(&self, i: usize, one: &Candidate, cx: &mut Cx) -> Stateful<Div> {
        let on = !self.intro.search.left_out.contains(&one.id);
        let here = self.intro.cursor == i;
        let title = name(&one.root);
        let id = one.id.clone();
        let place = one.root.parent().map(paths::short).unwrap_or_default();
        let faded = if on { 1. } else { 0.5 };
        row()
            .id(("found", i))
            .role(Role::CheckBox)
            .aria_label(title.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .h(px(LINE))
            .flex_shrink_0()
            .px(px(10.))
            .gap(px(11.))
            .rounded(px(6.))
            .when(here, |d| d.bg(chalk(0.06)))
            .hover(|s| s.bg(chalk(0.09)))
            .child(
                div()
                    .size(px(16.))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .when_else(
                        on,
                        |d| {
                            d.bg(rgb(MINT)).border_color(rgb(MINT)).child(symbol(
                                "checkmark",
                                9.,
                                rgb(DEEP),
                            ))
                        },
                        |d| d.border_color(chalk(0.45)),
                    ),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .opacity(faded)
                    .child(
                        row()
                            .gap(px(9.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title),
                            )
                            .when(one.worktrees > 0, |d| {
                                d.child(
                                    row()
                                        .flex_shrink_0()
                                        .gap(px(4.))
                                        .text_size(px(12.))
                                        .text_color(rgb(TRUNK))
                                        .child(symbol(projects::WORKTREES, 12., rgb(TRUNK)))
                                        .child(one.worktrees.to_string()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_family(theme::MONO)
                            .text_size(px(11.))
                            .text_color(chalk(0.6))
                            .child(place),
                    ),
            )
            .children(one.branch.clone().map(|branch| {
                row()
                    .flex_shrink_0()
                    .max_w(px(150.))
                    .gap(px(5.))
                    .opacity(faded)
                    .font_family(theme::MONO)
                    .text_size(px(11.))
                    .text_color(chalk(0.72))
                    .child(symbol(projects::BRANCH, 11., chalk(0.6)))
                    .child(div().truncate().child(branch))
            }))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.intro.cursor = i;
                app.intro.search.toggle(&id);
                cx.notify()
            }))
    }
}
/// The foot of the list: where the search is, or what came of it.
fn status(search: &Search) -> Div {
    let (count, chosen) = (search.found.len(), search.chosen());
    let text = match &search.at {
        Some(dir) => paths::short(dir),
        None if !search.done => String::new(),
        None if chosen == count => tr("All of them go into Projects"),
        None => trf("%d of %d go into Projects", &[&chosen, &count]),
    };
    row()
        .h(px(32.))
        .flex_shrink_0()
        .px(px(14.))
        .border_t_1()
        .border_color(rgb(EDGE))
        .text_size(px(11.5))
        .text_color(chalk(0.66))
        .when(!search.done, |d| {
            d.font_family(theme::MONO).text_size(px(11.))
        })
        .when(count > 0 || !search.done, |d| {
            d.child(div().truncate().child(text))
        })
}
