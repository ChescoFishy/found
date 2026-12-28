//! The buttons in the path bar and in the rows, and the two sheets.
use super::*;
use dialog::{heading, sheet};
use theme::look;
use view::*;

/// How wide a pane is before its buttons have words, and before it has any.
const WORDS: f32 = 640.;
const LEAST: f32 = 260.;
const SMALL: f32 = 24.;
const GAP: f32 = 3.;
/// Around the word on a button, with its symbol.
const AROUND: f32 = 31.;
const SIZE: f32 = 11.5;
/// Every letter of Menlo is this wide.
const LETTER: f32 = SIZE * 0.602;
const LINE: f32 = 17.;

#[derive(Clone)]
enum Tool {
    SetUp,
    Press(Kind),
    Stop(Kind),
    /// Where the server is that runs.
    Address(Kind, String),
    /// The output, which has an error to show or not.
    Output(Kind, bool),
}
/// What the path bar of a pane has about its project.
pub struct Tools {
    root: PathBuf,
    all: Vec<(Tool, Option<String>)>,
    pub width: f32,
}
/// "localhost:5173" of an address.
fn short(address: &str) -> String {
    let bare = address.split_once("://").map_or(address, |(_, rest)| rest);
    bare.split('/').next().unwrap_or(bare).to_owned()
}
impl Browser {
    /// Nothing for folders that are no project, and little for one that nobody
    /// has said how to run.
    pub fn run_tools(&self, i: usize, size: f32, w: &Window, cx: &App) -> Option<Tools> {
        let p = &self.panes[i];
        if p.width < LEAST || p.searching() {
            return None;
        }
        let runs = cx.global::<Runs>();
        let wide = p.width >= WORDS;
        let here = p.path();
        let mut all = vec![];
        let root = match self.settings.root_of(here) {
            Some(root) => {
                for kind in Kind::ALL {
                    let word = wide.then(|| tr(kind.word()));
                    if runs.is_going(root, kind) {
                        all.push((Tool::Stop(kind), wide.then(|| tr("Stop"))));
                        let job = runs.job(root, kind);
                        if let Some(to) = job.and_then(|j| j.address.as_ref()) {
                            all.push((Tool::Address(kind, to.clone()), wide.then(|| short(to))))
                        }
                    } else if !self.settings.command(root, kind).is_empty() {
                        all.push((Tool::Press(kind), word))
                    }
                }
                if let Some(job) = runs.latest(root) {
                    let bad = matches!(job.state, State::Failed(_));
                    all.push((Tool::Output(job.kind, bad), None))
                }
                root
            }
            None if p.looks_like_project() => {
                all.push((Tool::SetUp, None));
                here
            }
            None => return None,
        };
        let t = look();
        let one = |word: &Option<String>| {
            word.as_ref().map_or(SMALL, |word| {
                AROUND + bar::text_width(word, size, FontWeight::NORMAL, &t, w)
            })
        };
        let width = all.iter().map(|(_, word)| one(word) + GAP).sum::<f32>() - GAP;
        Some(Tools {
            root: root.to_owned(),
            all,
            width,
        })
    }
    pub fn run_tools_view(&self, i: usize, tools: Tools, cx: &mut Cx) -> Div {
        let t = look();
        let root = tools.root;
        let folder = paths::shown(&root);
        let with_key = |words: String, cmd: &str| {
            let key = menu::shortcut(cmd, &self.settings.shortcuts);
            format!("{words} {key}").trim_end().to_owned()
        };
        let buttons = tools.all.into_iter().enumerate().map(|(n, (tool, word))| {
            let (icon, ink, title) = match &tool {
                Tool::SetUp => ("play", t.soft, format!("{}…", tr(SETUP))),
                Tool::Press(kind) => {
                    let words = match kind {
                        Kind::Run => trf("Run “%@”", &[&folder]),
                        Kind::Build => trf("Build “%@”", &[&folder]),
                    };
                    let words = with_key(words, kind.word());
                    let command = self.settings.command(&root, *kind);
                    (kind.symbol(), t.accent_text, format!("{words}\n{command}"))
                }
                Tool::Stop(kind) => {
                    let words = with_key(trf("Stop “%@”", &[&folder]), "Stop");
                    let command = self.settings.command(&root, *kind);
                    ("stop.fill", t.danger, format!("{words}\n{command}"))
                }
                Tool::Address(_, to) => ("safari", t.accent_text, trf("Open %@", &[to])),
                Tool::Output(_, true) => {
                    ("exclamationmark.triangle.fill", t.danger, tr("Show Output"))
                }
                Tool::Output(..) => ("text.alignleft", t.soft, tr("Show Output")),
            };
            let pressed = t.pressed;
            let root = root.clone();
            row()
                .id(("run", n))
                .role(Role::Button)
                .aria_label(title.lines().next().unwrap_or_default().to_owned())
                .flex_shrink_0()
                .justify_center()
                .h(px(20.))
                .gap(px(5.))
                .rounded(theme::pill())
                .when_else(
                    word.is_some(),
                    |d| d.px(px(8.)).bg(t.button).text_color(t.ink),
                    |d| d.w(px(SMALL)),
                )
                .hover(move |s| s.bg(pressed))
                .child(symbol(icon, 10., ink))
                .children(word.map(|word| div().whitespace_nowrap().child(word)))
                .tooltip(tip(title))
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.leave_field(w, cx);
                    app.activate(i, cx);
                    let root = root.clone();
                    match &tool {
                        Tool::SetUp => app.set_up(root, w, cx),
                        Tool::Press(kind) => app.press_run(root, *kind, w, cx),
                        Tool::Stop(kind) => app.stop_run(&root, *kind, cx),
                        Tool::Address(kind, _) => app.visit_run(&root, *kind, cx),
                        Tool::Output(kind, _) => app.show_output(root, Some(*kind), w, cx),
                    }
                }))
        });
        row()
            .flex_shrink_0()
            .gap(px(GAP))
            .children(buttons.collect::<Vec<_>>())
    }
    /// The button in the row of a folder that has a command.
    pub fn run_mark(&self, path: &Path, ink: Rgba, cx: &mut Cx) -> Option<Stateful<Div>> {
        let commands = self.settings.commands.get(path)?;
        let kind = if commands.run.is_empty() {
            Kind::Build
        } else {
            Kind::Run
        };
        let going = cx.global::<Runs>().is_going(path, kind);
        let folder = paths::shown(path);
        let title = match kind {
            _ if going => trf("Stop “%@”", &[&folder]),
            Kind::Run => trf("Run “%@”", &[&folder]),
            Kind::Build => trf("Build “%@”", &[&folder]),
        };
        let icon = if going { "stop.fill" } else { kind.symbol() };
        let hover = look().pressed;
        let path = path.to_owned();
        Some(
            row()
                .id("run-this")
                .role(Role::Button)
                .aria_label(title.clone())
                .flex_shrink_0()
                .justify_center()
                .size(px(18.))
                .rounded(theme::round(5.))
                .hover(move |s| s.bg(hover))
                .child(symbol(icon, 9., ink))
                .tooltip(tip(format!("{title}\n{}", commands.get(kind))))
                // The row itself is not meant, nor is a drag of it.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.leave_field(w, cx);
                    if going {
                        app.stop_run(&path, kind, cx)
                    } else {
                        app.press_run(path.clone(), kind, w, cx)
                    }
                })),
        )
    }
    /// The same commands for the menu of a folder.
    pub fn run_lines(&self, m: &mut context::Choices, cx: &App) {
        let root = self.project();
        for kind in [Kind::Run, Kind::Build] {
            if !self.settings.command(&root, kind).is_empty()
                && !cx.global::<Runs>().is_going(&root, kind)
            {
                m.command(self, kind.word());
            }
        }
        if self.has_runs(true) {
            m.command(self, "Stop");
        }
        if self.has_runs(false) {
            m.command(self, OUTPUT);
        }
        m.command(self, "Set Up Run and Build…");
    }
    pub fn commands_sheet(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let line = |kind: Kind, input: &Entity<input::TextInput>, cx: &mut Cx| {
            let on = input.focus_handle(cx).is_focused(w);
            let now = input.read(cx).content.clone();
            let field = div()
                .px(px(5.))
                .py(px(1.))
                .rounded(theme::round(6.))
                .bg(t.field)
                .border_1()
                .border_color(if on { t.accent } else { t.line })
                .font_family(theme::MONO)
                .text_size(px(12.))
                .child(input.clone());
            let offers = self.runner.offers.iter().filter(|o| o.0 == kind);
            let offers = offers.filter(|(_, c)| **c != *now).take(3);
            let offers: Vec<_> = offers
                .enumerate()
                .map(|(n, (_, command))| {
                    let (hover, input, text) = (t.pressed, input.clone(), command.clone());
                    row()
                        .id((kind.word(), n))
                        .role(Role::Button)
                        .aria_label(trf("Use “%@”", &[command]))
                        .h(px(20.))
                        .px(px(8.))
                        .rounded(theme::pill())
                        .bg(t.button)
                        .font_family(theme::MONO)
                        .text_size(px(10.5))
                        .hover(move |s| s.bg(hover))
                        .child(command.clone())
                        .on_click(cx.listener(move |_, _, w, cx| {
                            let text = text.clone();
                            input.update(cx, |input, cx| {
                                let end = text.len();
                                input.set(text, end, w, cx)
                            });
                            cx.notify()
                        }))
                })
                .collect();
            row()
                .items_start()
                .gap(px(8.))
                .child(
                    div()
                        .w(px(80.))
                        .h(px(20.))
                        .line_height(px(20.))
                        .text_right()
                        .child(format!("{}:", tr(kind.word()))),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .child(field)
                        .when(!offers.is_empty(), |d| {
                            d.child(row().flex_wrap().gap(px(5.)).children(offers))
                        }),
                )
        };
        let (first, second) = (self.input.clone(), self.other.clone());
        let known = self.settings.commands.contains_key(&self.runner.root);
        let empty = [&first, &second]
            .iter()
            .all(|f| f.read(cx).content.trim().is_empty());
        let words = tr("They run in your shell, in this folder. Found keeps them in its settings.");
        sheet(520.)
            .child(
                col()
                    .gap(px(4.))
                    .child(heading(trf(
                        "Run and Build “%@”",
                        &[&paths::shown(&self.runner.root)],
                    )))
                    .child(div().text_size(px(12.)).text_color(t.soft).child(words)),
            )
            .child(line(Kind::Run, &first, cx))
            .child(line(Kind::Build, &second, cx))
            .child(
                row()
                    .gap(px(8.))
                    .when(known, |d| {
                        d.child(dialog::risky(button(tr("Remove"), "Remove Commands", cx)))
                    })
                    .child(div().flex_1())
                    .child(button(tr("Cancel"), "Dismiss", cx))
                    .child(if empty && !known {
                        disabled_button(tr("Save"), "Save Commands")
                    } else {
                        main_button(tr("Save"), "Save Commands", cx)
                    }),
            )
    }
    pub fn output_sheet(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let root = self.runner.root.clone();
        let runs = cx.global::<Runs>();
        let kind = self.runner.kind.unwrap_or(Kind::Run);
        let both = Kind::ALL.iter().all(|k| runs.job(&root, *k).is_some());
        let Some(job) = runs.job(&root, kind) else {
            // It moved while someone was looking.
            return sheet(430.).child(row().justify_end().child(main_button(
                tr("Close"),
                "Dismiss",
                cx,
            )));
        };
        let (going, address) = (job.state == State::Going, job.address.clone());
        let bad = matches!(job.state, State::Failed(_));
        let (words, command) = (job.words(), job.command.clone());
        let output = job.output.clone();
        let count = output
            .log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .count();
        self.keep_to_end(count);
        let back = t.button;
        let lines = output.clone();
        let list = uniform_list("output", count, move |range, _, _| {
            let log = lines.log.lock().unwrap_or_else(|e| e.into_inner());
            range
                .map(|n| {
                    div()
                        .h(px(LINE))
                        .px(px(10.))
                        .whitespace_nowrap()
                        .child(log.line(n))
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.runner.scroll)
        .py(px(8.))
        .size_full();
        let list = self.scrolled("output-bar", list, &self.runner.scroll, cx);
        let kinds = both.then(|| {
            let kinds = [Kind::Run, Kind::Build].map(|k| {
                row()
                    .id(k.word())
                    .role(Role::Tab)
                    .aria_selected(k == kind)
                    .aria_label(tr(k.word()))
                    .h(px(22.))
                    .px(px(12.))
                    .rounded(theme::round(6.))
                    .when(k == kind, |d| d.bg(t.accent_fill).text_color(t.on_accent))
                    .child(tr(k.word()))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.show_output(app.runner.root.clone(), Some(k), w, cx)
                    }))
            });
            row()
                .id("kinds")
                .role(Role::TabList)
                .p(px(2.))
                .rounded(theme::round(8.))
                .bg(t.button)
                .children(kinds)
        });
        let high = f32::from(w.viewport_size().height);
        sheet(COLUMNS_WIDE)
            .gap(px(12.))
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(heading(paths::shown(&root)).truncate())
                            .child(
                                div()
                                    .truncate()
                                    .font_family(theme::MONO)
                                    .text_size(px(11.))
                                    .text_color(t.soft)
                                    .child(command),
                            ),
                    )
                    .children(kinds),
            )
            .child(
                div()
                    .h(px((high - 260.).clamp(120., 380.)))
                    .rounded(theme::round(8.))
                    .overflow_hidden()
                    .bg(back)
                    .font_family(theme::MONO)
                    .text_size(px(SIZE))
                    .when(count == 0, |d| {
                        let words = if going {
                            tr("Nothing said yet")
                        } else {
                            tr("It said nothing")
                        };
                        d.flex()
                            .items_center()
                            .justify_center()
                            .text_color(t.soft)
                            .child(words)
                    })
                    .when(count > 0, |d| d.child(list)),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(if bad { t.danger } else { t.soft })
                            .child(words),
                    )
                    .when_some(address, |d, to| {
                        d.child(button(trf("Open %@", &[&short(&to)]), "Open Address", cx))
                    })
                    .when(count > 0, |d| {
                        d.child(button(tr("Copy"), "Copy Output", cx))
                    })
                    .child(if going {
                        dialog::risky(button(tr("Stop"), "Stop This", cx))
                    } else {
                        button(tr("Run Again"), "Run Again", cx)
                    })
                    .child(main_button(tr("Close"), "Dismiss", cx)),
            )
    }
    /// New lines are followed until someone scrolls up to read.
    fn keep_to_end(&self, count: usize) {
        let old = self.runner.lines.replace(count);
        let state = self.runner.scroll.0.borrow();
        let handle = &state.base_handle;
        let left = f32::from(handle.max_offset().y + handle.offset().y);
        let at_end = old == 0 || left < LINE * 1.5;
        drop(state);
        if count > 0 && at_end && old != count {
            self.runner
                .scroll
                .scroll_to_item(count - 1, ScrollStrategy::Top)
        }
    }
}
/// The sheet around as many letters as the command was told there are.
const COLUMNS_WIDE: f32 = log::COLUMNS as f32 * LETTER + 2. * (20. + 10. + 1.) + 6.;

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn an_address_is_short_and_the_sheet_fits_the_smallest_window() {
        assert_eq!(short("http://localhost:5173/"), "localhost:5173");
        assert_eq!(short("http://127.0.0.1:80/a/b"), "127.0.0.1:80");
        const { assert!(COLUMNS_WIDE <= 640. * 0.98) };
    }
}
