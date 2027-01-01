//! What there is to see of the cleanup: the rules, what would happen to every
//! repository and why, and those that are gone and can come back.
use super::*;
use context::Choices;
use flow::{Fit, News, PANEL, QUESTION};
use locale::trf;
use projects::ui::{note, toggle, tool};
use theme::look;
use view::*;

pub(super) const TIMES: [(u32, &str); 7] = [
    (7, "1 week"),
    (14, "2 weeks"),
    (30, "1 month"),
    (60, "2 months"),
    (90, "3 months"),
    (180, "6 months"),
    (365, "1 year"),
];
const MODES: [(Mode, &str); 2] = [
    (Mode::BackedUp, "Only what is on GitHub"),
    (Mode::Everything, "Everything"),
];
pub(super) fn time(days: u32) -> String {
    match TIMES.iter().find(|(d, _)| *d == days) {
        Some((_, name)) => tr(name),
        None if days.is_multiple_of(30) => trf("%d months", &[&(days / 30)]),
        None if days.is_multiple_of(7) => trf("%d weeks", &[&(days / 7)]),
        None => many(days as usize, "1 day", "%d days"),
    }
}
/// What a time is counted in, and how many days that is.
const UNITS: [(&str, u32); 3] = [("Days", 1), ("Weeks", 7), ("Months", 30)];
/// How many days someone typed, in one of those.
pub(super) fn days_in(text: &str, unit: usize) -> git::Result<u32> {
    let number = text.trim().parse::<u32>().ok();
    let days = number.and_then(|n| n.checked_mul(UNITS[unit].1));
    let days = days.filter(|d| (1..=3650).contains(d));
    days.ok_or_else(|| tr("Enter a whole number, for at most 10 years."))
}
fn mode(mode: Mode) -> String {
    tr(MODES.iter().find(|(m, _)| *m == mode).unwrap().1)
}
pub(super) fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { tr(one) } else { trf(more, &[&n]) }
}
fn first_line(text: &str) -> &str {
    // Git says what went wrong last, after what it was doing.
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let mut lines = lines.map(|l| {
        l.trim_start_matches("fatal: ")
            .trim_start_matches("error: ")
    });
    lines.next().unwrap_or("Git")
}
pub(super) fn days_since(at: u64) -> u64 {
    now().saturating_sub(at) / 86400
}
/// Why one stays, for the person it belongs to.
pub fn why(skip: &Skip) -> String {
    match skip {
        Skip::Never => tr("Never cleaned"),
        Skip::Recent(last, days) => {
            let past = days_since(*last);
            let left = u64::from(*days).saturating_sub(past).max(1);
            format!(
                "{}   ·   {}",
                trf(
                    "Used: %@",
                    &[&projects::ui::activity(Some(*last)).to_lowercase()]
                ),
                many(left as usize, "1 day left", "%d days left")
            )
        }
        Skip::Open => tr("Open in a tab"),
        Skip::Pinned => tr("In the menu bar"),
        Skip::Working => tr("Found is working on files"),
        Skip::Using(app) => trf("In use by %@", &[app]),
        Skip::Worktrees(n) => many(*n, "Has a linked worktree", "Has %d linked worktrees"),
        Skip::Nested(path) => trf("Another repository is inside: %@", &[&path.display()]),
        Skip::Lent(path) => trf("%@ takes its history from this one", &[&paths::short(path)]),
        Skip::Protected => tr("There are other things in this folder that are needed"),
        Skip::Odd => tr("Not an ordinary clone"),
        Skip::Locked => tr("Git is working on it"),
        Skip::Unfinished(what) => trf("%@ not finished", &[what]),
        Skip::Changed(n) => many(
            *n,
            "1 change without a commit",
            "%d changes without a commit",
        ),
        Skip::Untracked(n) => many(*n, "1 file Git does not know", "%d files Git does not know"),
        Skip::Hidden(path) => trf(
            "Git was told not to look at changes in %@",
            &[&path.display()],
        ),
        Skip::Stashes(n) => many(*n, "1 stash", "%d stashes"),
        Skip::NoCommits => tr("No commits yet"),
        Skip::NoRemote => tr("This is the only copy: it has no remote"),
        Skip::NotGitHub => tr("Its remote is not on GitHub"),
        Skip::Unreachable(e) => trf("GitHub could not be asked: %@", &[&first_line(e)]),
        Skip::Unsaved(name, 1) => trf("“%@” has a commit that is not on GitHub", &[name]),
        Skip::Unsaved(name, n) => trf("“%1$@” has %2$@ commits that are not on GitHub", &[name, n]),
        Skip::Filters => tr("Uses Git LFS or encrypted files, which can’t be checked"),
        Skip::Module(path, inner) => trf(
            "Submodule %1$@: %2$@",
            &[&path.display(), &why(inner).to_lowercase()],
        ),
        Skip::Main => tr("The folder the others come from"),
        Skip::Kept => tr("Locked"),
        Skip::HasModule(path) => trf("Has a submodule: %@", &[&path.display()]),
        Skip::Ignored(path) => trf("Git ignores a file that is only here: %@", &[&path.display()]),
        Skip::Loose(n) => many(*n, "1 commit that is in no branch", "%d commits that are in no branch"),
        Skip::OwnConfig => tr("Has Git settings of its own"),
        Skip::Moved => tr("It changed while Found was looking"),
        Skip::Doubt(e) => trf("It could not be checked: %@", &[&first_line(e)]),
    }
}
fn about(fit: &Fit) -> String {
    let mut parts = vec![many(
        days_since(fit.last) as usize,
        "Not used for 1 day",
        "Not used for %d days",
    )];
    if fit.risk.is_none() {
        parts.push(tr("Everything is on GitHub"))
    }
    match &*fit.keep {
        [] => {}
        [one] => parts.push(trf("Keeps %@", &[&one.display()])),
        [one, rest @ ..] => parts.push(trf(
            "Keeps %1$@ and %2$@ more",
            &[&one.display(), &rest.len()],
        )),
    }
    parts.join("   ·   ")
}
/// Words to click on.
pub(in crate::projects) fn act(
    id: String,
    label: String,
    main: bool,
    action: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    let t = look();
    let (ground, under, ink) = if main {
        (t.accent_fill, t.accent_hover, t.on_accent)
    } else {
        (t.button, t.pressed, t.ink)
    };
    row()
        .id(SharedString::from(id))
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_shrink_0()
        .h(px(22.))
        .px(px(10.))
        .rounded(theme::pill())
        .bg(ground)
        .hover(move |s| s.bg(under))
        .text_size(px(12.))
        .text_color(ink)
        .child(label)
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            action(app, w, cx)
        }))
}
/// A value with the others behind it.
pub(super) fn choice(
    id: &'static str,
    label: String,
    fill: impl Fn(&mut Browser, &mut Choices) + 'static,
    cx: &mut Cx,
) -> Stateful<Div> {
    let t = look();
    let under = t.pressed;
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_shrink_0()
        .h(px(24.))
        .pl(px(10.))
        .pr(px(8.))
        .gap(px(6.))
        .rounded(theme::pill())
        .bg(t.button)
        .hover(move |s| s.bg(under))
        .child(label)
        .child(symbol("chevron.down", 8., t.soft))
        .on_click(cx.listener(move |app, _, w, cx| {
            let mut m = Choices::default();
            fill(app, &mut m);
            m.open(w, cx)
        }))
}
pub(super) fn line(icon: &str, title: String, detail: String, risk: bool) -> Div {
    let t = look();
    row()
        .flex_shrink_0()
        .min_h(px(42.))
        .py(px(4.))
        .px(px(8.))
        .gap(px(9.))
        .rounded(theme::round(6.))
        .child(symbol_in(18., icon, 14., t.accent))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(title))
                .child(
                    note(detail)
                        .truncate()
                        .when(risk, |d| d.text_color(t.danger)),
                ),
        )
}
pub(super) fn size(bytes: u64) -> Div {
    note(platform::bytes(Some(bytes)).to_string()).flex_shrink_0()
}

impl Browser {
    /// The rules for one repository, in its menu.
    pub(in crate::projects) fn clean_choices(&self, m: &mut Choices, id: &Path) {
        let rules = &self.projects.index.prefs.cleaning;
        let own = rules.own.get(id).copied().unwrap_or_default();
        type Set = fn(&mut Own, Option<u32>, Option<Mode>);
        let add = |m: &mut Choices, label: String, on: bool, set: Set, days, mode| {
            let id = id.to_owned();
            m.line(label, true, Some(on), None, move |app, _, cx| {
                app.clean_rules(cx, |r| set(r.own.entry(id).or_default(), days, mode))
            });
        };
        m.sub(tr("Cleanup"), |m| {
            let plain = !own.never && own.days.is_none();
            let general = trf("As the others (%@)", &[&time(rules.days)]);
            let set: Set = |own, days, _| {
                own.never = false;
                own.days = days
            };
            add(m, general, plain, set, None, None);
            for (days, name) in TIMES {
                let on = !own.never && own.days == Some(days);
                add(m, tr(name), on, set, Some(days), None);
            }
            if let Some(days) = own.days.filter(|d| TIMES.iter().all(|(t, _)| t != d)) {
                add(m, time(days), !own.never, set, Some(days), None);
            }
            let other = id.to_owned();
            m.add(tr("Another Time…"), move |app, w, cx| {
                app.ask_clean_time(Some(other), w, cx)
            });
            let never = id.to_owned();
            m.line(
                tr("Never Clean"),
                true,
                Some(own.never),
                None,
                move |app, _, cx| app.never_clean(never, cx),
            );
            m.rule();
            let set: Set = |own, _, mode| own.mode = mode;
            let general = trf("As the others (%@)", &[&mode(rules.mode)]);
            add(m, general, own.mode.is_none(), set, None, None);
            for (mode, name) in MODES {
                add(m, tr(name), own.mode == Some(mode), set, None, Some(mode));
            }
            m.rule();
            let id = id.to_owned();
            m.add(tr("Clean Now…"), move |app, w, cx| {
                app.clean_one(id, w, cx)
            });
        });
    }
    fn ask_clean_time(&mut self, id: Option<PathBuf>, w: &mut Window, cx: &mut Cx) {
        let rules = &self.projects.index.prefs.cleaning;
        let days = match &id {
            Some(id) => rules.of(id).days.unwrap_or(rules.days),
            None => rules.days,
        };
        let about = tr("Clean a repository after so long without using it.");
        self.ask_time("Cleanup Time", about, days, id, w, cx)
    }
    /// A number, of days or of what they add up to.
    pub(super) fn ask_time(
        &mut self,
        action: &'static str,
        about: String,
        days: u32,
        id: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.dismiss(w, cx);
        self.projects.id = id.unwrap_or_default();
        let unit = UNITS.iter().rposition(|(_, unit)| days.is_multiple_of(*unit));
        self.projects.unit = unit.unwrap_or(0);
        let number = days / UNITS[self.projects.unit].1;
        self.form(action, about, ("How long", number.to_string()), ("", String::new()), w, cx)
    }
    pub(in crate::projects) fn time_units(&self, cx: &mut Cx) -> Div {
        let t = look();
        let units = UNITS.iter().enumerate().map(|(n, &(label, _))| {
            let on = self.projects.unit == n;
            row()
                .id(label)
                .role(Role::RadioButton)
                .aria_label(tr(label))
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .h(px(22.))
                .px(px(10.))
                .rounded(theme::round(5.))
                .when(on, |d| d.bg(t.pressed))
                .when(!on, |d| d.text_color(t.soft).hover(|s| s.bg(look().hover)))
                .child(tr(label))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.projects.unit = n;
                    cx.notify()
                }))
        });
        row().child(
            row()
                .p(px(2.))
                .gap(px(2.))
                .rounded(theme::round(7.))
                .bg(t.button)
                .children(units),
        )
    }
    pub(in crate::projects) fn accept_clean_time(
        &mut self,
        text: &str,
        cx: &mut Cx,
    ) -> git::Result<()> {
        let days = days_in(text, self.projects.unit)?;
        if self.projects.action == "Worktree Time" {
            self.accept_tree_time(days, cx);
            return Ok(());
        }
        let id = self.projects.id.clone();
        self.clean_rules(cx, |r| {
            if id.as_os_str().is_empty() {
                r.days = days
            } else {
                let own = r.own.entry(id).or_default();
                own.never = false;
                own.days = Some(days)
            }
        });
        Ok(())
    }
    fn cleaned_menu(&self, record: Arc<Record>, w: &Window, cx: &mut Cx) {
        let mut m = Choices::default();
        let free = !self.projects.index.busy;
        let r = record.clone();
        let from = free && r.is_cloneable();
        m.line(tr("Clone Again"), from, None, None, move |app, _, cx| {
            app.bring_back(r, false, cx)
        });
        let r = record.clone();
        let there = free && r.in_trash;
        m.line(
            tr("Put Back from the Trash"),
            there,
            None,
            None,
            move |app, _, cx| app.bring_back(r, true, cx),
        );
        m.rule();
        if !record.keep.is_empty() {
            let files = record.files();
            m.add(tr("Show Kept Files"), move |app, w, cx| {
                app.dismiss(w, cx);
                app.new_tab(files, cx)
            });
        }
        let path = record.root.display().to_string();
        m.add(tr("Copy Path"), move |app, _, cx| app.copy_text(path, cx));
        m.rule();
        m.line(
            tr("Remove from List"),
            free,
            None,
            None,
            move |app, _, cx| app.forget_cleaned(record, cx),
        );
        m.open(w, cx)
    }
    fn cleaned_row_with(&self, n: usize, record: &Arc<Record>, taken: bool, cx: &mut Cx) -> Div {
        let mut parts = vec![trf(
            "Cleaned: %@",
            &[&projects::ui::activity(Some(record.at)).to_lowercase()],
        )];
        parts.extend(record.branch.clone());
        if record.keep.is_empty() {
            parts.push(paths::short(&record.root))
        } else {
            parts.push(many(record.keep.len(), "1 file kept", "%d files kept"))
        }
        let (again, more) = (record.clone(), record.clone());
        let trash = !record.is_cloneable();
        let index = &self.projects.index;
        if taken {
            parts.push(tr("There is a repository in its place again"))
        }
        let can = !index.busy && !taken && (!trash || record.in_trash);
        let label = tr(if trash { "Put Back" } else { "Clone Again" });
        line(
            "icloud.and.arrow.down",
            record.title.clone(),
            parts.join("   ·   "),
            false,
        )
        .child(size(record.size))
        .when(can, |d| {
            d.child(act(
                format!("again-{n}"),
                label,
                false,
                move |app, _, cx| app.bring_back(again.clone(), trash, cx),
                cx,
            ))
        })
        .child(tool(
            format!("cleaned-{n}"),
            "ellipsis.circle",
            tr("More"),
            move |app, w, cx| app.cleaned_menu(more.clone(), w, cx),
            cx,
        ))
    }
    /// The same in the sidebar, where a click brings it back after asking how.
    pub(in crate::projects) fn cleaned_side_row(
        &self,
        n: usize,
        h: f32,
        r: &Arc<Record>,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let (record, menu) = (r.clone(), r.clone());
        self.project_cell(
            ("cleaned", n),
            "icloud.and.arrow.down",
            r.title.clone(),
            h,
            false,
        )
        .text_color(t.side_soft)
        .tooltip(tip(tr("Cleaned. Click to clone it again.")))
        .on_click(cx.listener(move |app, _, w, cx| app.cleaned_menu(record.clone(), w, cx)))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.cleaned_menu(menu.clone(), w, cx)
            }),
        )
    }

    pub fn clean_sheet(&self, w: &Window, cx: &mut Cx) -> Div {
        if self.panel == QUESTION {
            return self.clean_question(cx);
        }
        if self.panel == trees::QUESTION {
            return self.trees_question(cx);
        }
        let t = look();
        let index = &self.projects.index;
        let (rules, state) = (&index.prefs.cleaning, &index.clean);
        let (width, height) = (
            f32::from(w.viewport_size().width),
            f32::from(w.viewport_size().height),
        );
        let head = row()
            .gap(px(9.))
            .flex_shrink_0()
            .child(symbol("arrow.3.trianglepath", 16., t.accent))
            .child(dialog::heading(tr(PANEL)))
            .child(div().flex_1())
            .when(state.looking || state.trees.looking || index.busy, |d| {
                d.child(note(tr(if index.busy {
                    "Working…"
                } else {
                    "Looking…"
                })))
            })
            .child(tool(
                "clean-look",
                "arrow.clockwise",
                tr("Look Again"),
                |app, w, cx| app.run("Look Again", w, cx),
                cx,
            ))
            .child(tool(
                "clean-close",
                "xmark",
                tr("Close"),
                |app, w, cx| app.dismiss(w, cx),
                cx,
            ));
        let size_of = |sheet: Div| sheet.h(px((height - 52.).min(620.))).text_size(px(13.));
        let head = col().flex_shrink_0().gap(px(12.)).child(head).child(self.clean_parts(cx));
        if self.projects.sees_trees {
            let (list, footer) = self.trees_list(cx);
            return size_of(dialog::sheet((width - 44.).min(760.)))
                .child(head)
                .child(self.trees_settings(cx))
                .child(list)
                .child(footer);
        }
        let all = rules.mode == Mode::Everything;
        let says = if all {
            tr(
                "Also cleans repositories with changes or commits that are nowhere else. The one in the Trash will be the only copy.",
            )
        } else {
            tr(
                "GitHub is asked right before. Changes, stashes or commits that are only here keep a repository from being cleaned. Files like .env are kept, and return when you clone it again.",
            )
        };
        let days = choice(
            "clean-days",
            time(rules.days),
            |app, m| {
                let now = app.projects.index.prefs.cleaning.days;
                for (days, name) in TIMES {
                    m.line(
                        tr(name),
                        true,
                        Some(days == now),
                        None,
                        move |app, _, cx| app.clean_rules(cx, |r| r.days = days),
                    );
                }
                m.rule();
                m.add(tr("Another Time…"), |app, w, cx| {
                    app.ask_clean_time(None, w, cx)
                });
            },
            cx,
        );
        let what = choice(
            "clean-mode",
            mode(rules.mode),
            |app, m| {
                let now = app.projects.index.prefs.cleaning.mode;
                for (mode, name) in MODES {
                    m.line(
                        tr(name),
                        true,
                        Some(mode == now),
                        None,
                        move |app, _, cx| app.clean_rules(cx, |r| r.mode = mode),
                    );
                }
            },
            cx,
        );
        let settings = col()
            .flex_shrink_0()
            .gap(px(6.))
            .child(toggle(
                "Clean repositories I don’t use",
                rules.on,
                |app, cx| app.clean_rules(cx, |r| r.on ^= true),
                cx,
            ))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(note(tr("After")))
                    .child(days)
                    .child(note(tr("without use")))
                    .child(div().w(px(10.)))
                    .child(note(tr("What goes:")))
                    .child(what),
            )
            .child(note(says).when(all, |d| d.text_color(t.danger)))
            .when(!all, |d| {
                d.child(toggle(
                    "Delete right away instead of moving to the Trash",
                    rules.direct,
                    |app, cx| app.clean_rules(cx, |r| r.direct ^= true),
                    cx,
                ))
            });
        enum CleanItem {
            Heading(String),
            Fit(usize, Arc<Repo>),
            Gone(usize, Arc<Record>, bool),
            Stay(usize, Arc<Repo>),
        }
        let mut fits = vec![];
        let mut stay = vec![];
        let mut total = 0u64;
        for r in index.listed() {
            match state.news.get(&r.id) {
                Some(News::Fits(fit)) => {
                    total += fit.size;
                    fits.push(r.clone());
                }
                Some(News::Stays(why)) => stay.push((r.clone(), Some(why))),
                None => stay.push((r.clone(), None)),
            }
        }
        // First what is only a matter of time, the nearest one before.
        stay.sort_by_key(|(_, why)| match why {
            Some(Skip::Recent(last, days)) => (0, last + u64::from(*days) * 86400),
            Some(Skip::Never) => (2, 0),
            _ => (1, 0),
        });
        let taken_roots: HashSet<&Path> = if state.gone.is_empty() {
            HashSet::new()
        } else {
            index.repos.iter().map(|r| r.root()).collect()
        };
        let mut items = Vec::with_capacity(fits.len() + state.gone.len() + stay.len() + 3);
        if !fits.is_empty() {
            items.push(CleanItem::Heading(tr("Can be cleaned now")));
            for (n, r) in fits.iter().enumerate() {
                items.push(CleanItem::Fit(n, r.clone()));
            }
        }
        if !state.gone.is_empty() {
            items.push(CleanItem::Heading(tr("Cleaned")));
            for (n, record) in state.gone.iter().enumerate() {
                let taken = taken_roots.contains(record.root.as_path());
                items.push(CleanItem::Gone(n, record.clone(), taken));
            }
        }
        if !stay.is_empty() {
            items.push(CleanItem::Heading(tr("Stay for now")));
            for (n, (r, _)) in stay.into_iter().enumerate() {
                items.push(CleanItem::Stay(n, r));
            }
        }
        let items = Arc::new(items);
        let row_h = px(43.);
        let list_items = items.clone();
        let list = uniform_list(
            PANEL,
            items.len(),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let t = look();
                let index = &app.projects.index;
                let state = &index.clean;
                let menu = |n: String, id: PathBuf, cx: &mut Cx| {
                    tool(
                        n,
                        "ellipsis.circle",
                        tr("More"),
                        move |app, w, cx| app.clean_menu(&id, w, cx),
                        cx,
                    )
                };
                range
                    .filter_map(|i| list_items.get(i))
                    .map(|item| match item {
                        CleanItem::Heading(text) => div()
                            .h(row_h)
                            .w_full()
                            .flex()
                            .items_end()
                            .pb(px(4.))
                            .px(px(8.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.soft)
                            .child(text.clone()),
                        CleanItem::Fit(n, r) => {
                            let (detail, bytes, risk) = match state.news.get(&r.id) {
                                Some(News::Fits(fit)) => {
                                    let detail = match &fit.risk {
                                        Some(risk) => format!("{}   ·   {}", why(risk), about(fit)),
                                        None => about(fit),
                                    };
                                    (detail, fit.size, fit.risk.is_some())
                                }
                                _ => (paths::short(r.root()), 0, false),
                            };
                            line("folder", index.prefs.title(r), detail, risk)
                                .h(row_h)
                                .w_full()
                                .child(size(bytes))
                                .child(menu(format!("fit-{n}"), r.id.clone(), cx))
                        }
                        CleanItem::Gone(n, record, taken) => app
                            .cleaned_row_with(*n, record, *taken, cx)
                            .h(row_h)
                            .w_full(),
                        CleanItem::Stay(n, r) => {
                            let detail = match state.news.get(&r.id) {
                                Some(News::Stays(reason)) => why(reason),
                                None if state.looking => tr("Looking…"),
                                _ => paths::short(r.root()),
                            };
                            line("folder", index.prefs.title(r), detail, false)
                                .h(row_h)
                                .w_full()
                                .child(menu(format!("stay-{n}"), r.id.clone(), cx))
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        let can = !fits.is_empty() && !state.looking && !index.busy;
        let label = tr("Clean…");
        let says = if fits.is_empty() {
            tr("Nothing to clean right now")
        } else {
            format!(
                "{}   ·   {}",
                many(fits.len(), "1 repository", "%d repositories"),
                platform::bytes(Some(total))
            )
        };
        let footer = row()
            .flex_shrink_0()
            .gap(px(8.))
            .child(note(says))
            .child(div().flex_1())
            .child(button(tr("Projects"), "Projects", cx))
            .child(if can {
                main_button(label, QUESTION, cx)
            } else {
                disabled_button(label, QUESTION)
            });
        size_of(dialog::sheet((width - 44.).min(760.)))
            .child(head)
            .child(settings)
            .child(list)
            .child(footer)
    }
    /// Repositories or worktrees, and whether there is something to do.
    fn clean_parts(&self, cx: &mut Cx) -> Div {
        let t = look();
        let choices = [(false, "Repositories"), (true, "Worktrees")].map(|(trees, label)| {
            let on = self.projects.sees_trees == trees;
            row()
                .id(label)
                .role(Role::RadioButton)
                .aria_label(tr(label))
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .h(px(24.))
                .px(px(12.))
                .rounded(theme::round(6.))
                .when(on, |d| d.bg(t.pressed))
                .when(!on, |d| d.text_color(t.soft).hover(|s| s.bg(look().hover)))
                .child(tr(label))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.projects.sees_trees = trees;
                    cx.notify()
                }))
        });
        row().child(
            row()
                .p(px(2.))
                .gap(px(2.))
                .rounded(theme::round(8.))
                .bg(t.button)
                .children(choices),
        )
    }
    fn clean_menu(&self, id: &Path, w: &Window, cx: &mut Cx) {
        let mut m = Choices::default();
        self.clean_choices(&mut m, id);
        m.open_inside(w, cx)
    }

    /// What goes, how much it is and why, before anything does.
    fn clean_question(&self, cx: &mut Cx) -> Div {
        let t = look();
        let s = &self.projects;
        let index = &s.index;
        let mut list = col()
            .id(QUESTION)
            .max_h(px(300.))
            .overflow_y_scroll()
            .gap(px(1.))
            .rounded(theme::round(8.))
            .bg(t.hover)
            .p(px(4.));
        let (mut total, mut count, mut kept) = (0, 0, 0);
        let (mut risk, mut any_direct, mut all_direct, mut waits) = (false, false, true, false);
        for (n, (id, news)) in s.asked.iter().enumerate() {
            let Some(r) = index.repos.iter().find(|r| r.id == *id) else {
                continue;
            };
            let name = index.prefs.title(r);
            let entry = match news {
                None => {
                    waits = true;
                    line("folder", name, tr("Looking, also on GitHub…"), false)
                }
                Some(News::Stays(reason)) => line("folder", name, why(reason), true),
                Some(News::Fits(fit)) => {
                    total += fit.size;
                    kept += fit.kept;
                    count += 1;
                    risk |= fit.risk.is_some();
                    let is_direct = index.prefs.cleaning.of(id).direct;
                    any_direct |= is_direct;
                    all_direct &= is_direct;
                    let detail = match &fit.risk {
                        Some(risk) => why(risk),
                        None => about(fit),
                    };
                    line("folder", name, detail, fit.risk.is_some()).child(size(fit.size))
                }
            };
            let never = id.clone();
            list = list.child(entry.when(!s.by_hand, |d| {
                d.child(tool(
                    format!("never-{n}"),
                    "minus.circle",
                    tr("Never Clean"),
                    move |app, _, cx| app.never_clean(never.clone(), cx),
                    cx,
                ))
            }));
        }
        all_direct &= count > 0;
        let title = match (s.by_hand, &*s.asked) {
            (true, [(_, Some(News::Stays(_)))]) => tr("This repository can’t be cleaned"),
            (true, _) => tr("Clean this repository?"),
            _ => many(count, "Clean 1 repository?", "Clean %d repositories?"),
        };
        let mut words = vec![];
        if count > 0 {
            words.push(if all_direct {
                tr("This deletes right away and can’t be undone. From Projects it can all be cloned again, at the same place and on the same branch.")
            } else if any_direct {
                tr("Some repositories delete right away and can’t be undone; the rest move to the Trash. From Projects it can all be cloned again, at the same place and on the same branch.")
            } else {
                tr("This moves to the Trash, and the space is free once you empty it. From Projects it can all be cloned again, at the same place and on the same branch.")
            });
            if kept > 0 {
                words.push(trf(
                    "Files that are only here are kept (%@) and return when you clone again.",
                    &[&platform::bytes(Some(kept))],
                ))
            }
        }
        if !s.by_hand && index.prefs.cleaning.on && !index.prefs.cleaning.agreed {
            words.push(tr(
                "From now on Found does this by itself, and tells you each time.",
            ))
        }
        let warning = risk.then(|| {
            tr(if any_direct {
                "What is marked is not on GitHub. Deleting right away loses it for good."
            } else {
                "What is marked is not on GitHub. If you empty the Trash, it is lost for good."
            })
        });
        let label = if any_direct {
            tr("Delete Now")
        } else {
            tr("Move to Trash")
        };
        let go = if count == 0 || waits || index.busy {
            disabled_button(label, "Clean Now")
        } else if any_direct || risk {
            dialog::risky(button(label, "Clean Now", cx))
        } else {
            main_button(label, "Clean Now", cx)
        };
        dialog::sheet(560.)
            .text_size(px(13.))
            .child(
                row()
                    .gap(px(9.))
                    .child(symbol("arrow.3.trianglepath", 16., t.accent))
                    .child(dialog::heading(title))
                    .child(div().flex_1())
                    .when(total > 0, |d| d.child(size(total))),
            )
            .child(list)
            .children(words.into_iter().map(note))
            .children(warning.map(|w| note(w).text_color(t.danger)))
            .child(
                row()
                    .justify_end()
                    .gap(px(8.))
                    .child(button(tr("Cancel"), "Dismiss", cx))
                    .child(go),
            )
    }
    /// In the corner: that there is something to agree to, or what was cleaned.
    pub fn clean_card(&self, cx: &mut Cx) -> Option<AnyElement> {
        let t = look();
        let clean = &self.projects.index.clean;
        if matches!(self.panel, PANEL | QUESTION | trees::QUESTION) {
            return None;
        }
        // One after the other, if there is something to say about both.
        let trees = clean.card.is_none();
        let card = clean.card.or(clean.trees.card)?;
        let bytes = |n| platform::bytes(Some(n));
        let (title, detail) = match card {
            _ if trees => trees::card(card),
            Card::Asks(n, size) => (
                many(
                    n,
                    "1 repository can be cleaned",
                    "%d repositories can be cleaned",
                ),
                trf(
                    "%@ that nobody uses. Nothing goes until you agree.",
                    &[&bytes(size)],
                ),
            ),
            Card::Cleaned(n, size) => (
                many(
                    n,
                    "1 repository was cleaned",
                    "%d repositories were cleaned",
                ),
                trf(
                    "%@. You can clone them again from Projects.",
                    &[&bytes(size)],
                ),
            ),
        };
        let close = div()
            .id("hide-cleanup")
            .role(Role::Button)
            .aria_label(tr("Close"))
            .child(symbol("xmark.circle.fill", 16., t.soft))
            .on_click(cx.listener(move |app, _, w, cx| {
                app.run(if trees { "Hide Worktrees" } else { "Hide Cleanup" }, w, cx)
            }));
        let words = col()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .text_size(px(12.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
            .child(div().text_size(px(11.)).text_color(t.soft).child(detail));
        let card = row()
            .id("cleanup")
            .role(Role::Status)
            .aria_label(title)
            .w(px(320.))
            .pl(px(14.))
            .pr(px(12.))
            .py(px(10.))
            .gap(px(10.))
            .rounded(theme::round(18.))
            .bg(t.panel)
            .text_color(t.ink)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .occlude()
            .child(words)
            .child(button(tr("See"), if trees { "See Worktrees" } else { "See Cleanup" }, cx))
            .child(close);
        Some(theme::arrive(card, "cleanup", point(0., 7.), t.theme.standard).into_any_element())
    }
}
