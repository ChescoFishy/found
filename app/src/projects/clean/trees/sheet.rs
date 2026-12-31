//! The part of the cleanup that is about worktrees: its rules, what would
//! happen to each one and why, and those that can be made again.
use super::super::ui::{TIMES, act, choice, days_since, line, many, size, time};
use super::*;
use context::Choices;
use flow::cases;
use locale::trf;
use projects::ui::{WORKTREES, note, toggle, tool};
use theme::look;
use view::*;

/// Why one stays, where that is not said as for a repository.
pub fn why(skip: &Skip) -> String {
    match skip {
        Skip::Never => tr("Never removed"),
        other => super::super::ui::why(other),
    }
}
fn about(fit: &Fit, root: &Path) -> String {
    let unused = many(
        days_since(fit.last) as usize,
        "Not used for 1 day",
        "Not used for %d days",
    );
    format!("{unused}   ·   {}", paths::short(root))
}
enum Item {
    Heading(String),
    Fit(usize, Case, Fit),
    Gone(usize, Removed),
    Stay(usize, Case, Option<Skip>),
}

impl Browser {
    /// The rules for the worktrees of one project, in its menu.
    pub(in crate::projects) fn tree_clean_choices(&self, m: &mut Choices, id: &Path) {
        let rules = &self.projects.index.prefs.cleaning.trees;
        let own = rules.own.get(id).copied().unwrap_or_default();
        m.sub(tr("Worktree Cleanup"), |m| {
            let add = |m: &mut Choices, label: String, on: bool, days: Option<u32>| {
                let id = id.to_owned();
                m.line(label, true, Some(on), None, move |app, _, cx| {
                    app.tree_rules(cx, |r| {
                        let own = r.own.entry(id).or_default();
                        own.never = false;
                        own.days = days
                    })
                });
            };
            let general = trf("As the others (%@)", &[&time(rules.days)]);
            add(m, general, !own.never && own.days.is_none(), None);
            for (days, name) in TIMES {
                add(m, tr(name), !own.never && own.days == Some(days), Some(days));
            }
            if let Some(days) = own.days.filter(|d| TIMES.iter().all(|(t, _)| t != d)) {
                add(m, time(days), !own.never, Some(days));
            }
            let other = id.to_owned();
            m.add(tr("Another Time…"), move |app, w, cx| {
                app.ask_tree_time(Some(other), w, cx)
            });
            let never = id.to_owned();
            m.line(tr("Never Remove"), true, Some(own.never), None, move |app, _, cx| {
                app.never_remove(never, cx)
            });
        });
    }
    fn ask_tree_time(&mut self, id: Option<PathBuf>, w: &mut Window, cx: &mut Cx) {
        let rules = &self.projects.index.prefs.cleaning.trees;
        let days = id.as_ref().and_then(|id| rules.of(id)).unwrap_or(rules.days);
        self.ask_time(
            "Worktree Time",
            tr("Remove a worktree after so long without using it."),
            days,
            id,
            w,
            cx,
        )
    }
    pub(in crate::projects) fn accept_tree_time(&mut self, days: u32, cx: &mut Cx) {
        let id = self.projects.id.clone();
        self.tree_rules(cx, |r| {
            if id.as_os_str().is_empty() {
                r.days = days
            } else {
                let own = r.own.entry(id).or_default();
                own.never = false;
                own.days = Some(days)
            }
        })
    }
    /// What the sheet is about, between its title and its list.
    pub(in crate::projects) fn trees_settings(&self, cx: &mut Cx) -> Div {
        let rules = &self.projects.index.prefs.cleaning.trees;
        let days = choice(
            "trees-days",
            time(rules.days),
            |app, m| {
                let now = app.projects.index.prefs.cleaning.trees.days;
                for (days, name) in TIMES {
                    m.line(tr(name), true, Some(days == now), None, move |app, _, cx| {
                        app.tree_rules(cx, |r| r.days = days)
                    });
                }
                if TIMES.iter().all(|(days, _)| *days != now) {
                    m.line(time(now), true, Some(true), None, |_, _, _| {});
                }
                m.rule();
                m.add(tr("Another Time…"), |app, w, cx| app.ask_tree_time(None, w, cx));
            },
            cx,
        );
        col()
            .flex_shrink_0()
            .gap(px(6.))
            .child(toggle(
                "Remove worktrees I don’t use",
                rules.on,
                |app, cx| app.tree_rules(cx, |r| r.on ^= true),
                cx,
            ))
            .child(
                row()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(note(tr("After")))
                    .child(days)
                    .child(note(tr("without use"))),
            )
            .child(note(tr(
                "Only the folder goes, and its branch always stays. Changes, files Git does not know or ignores, such as .env, and commits that are nowhere else keep a worktree where it is. What tools generate is no reason to stay.",
            )))
    }
    /// The list, and what can be done with it.
    pub(in crate::projects) fn trees_list(&self, cx: &mut Cx) -> (AnyElement, Div) {
        let index = &self.projects.index;
        let state = &index.clean.trees;
        let (mut fits, mut stay) = (vec![], vec![]);
        for case in cases(index) {
            match state.news.get(&case.root) {
                Some(News::Fits(fit)) => fits.push((case, fit.clone())),
                Some(News::Stays(why)) => stay.push((case, Some(why.clone()))),
                None => stay.push((case, None)),
            }
        }
        // First what is only a matter of time, the nearest one before.
        stay.sort_by_key(|(_, why)| match why {
            Some(Skip::Recent(last, days)) => (0, last + u64::from(*days) * 86400),
            Some(Skip::Never) => (2, 0),
            _ => (1, 0),
        });
        let (count, total) = (fits.len(), fits.iter().map(|(_, fit)| fit.size).sum::<u64>());
        let gone = &index.clean.saved.removed;
        let mut items = vec![];
        if !fits.is_empty() {
            items.push(Item::Heading(tr("Can be removed now")));
            let all = fits.into_iter().enumerate();
            items.extend(all.map(|(n, (case, fit))| Item::Fit(n, case, fit)))
        }
        if !stay.is_empty() {
            items.push(Item::Heading(tr("Stay for now")));
            let all = stay.into_iter().enumerate();
            items.extend(all.map(|(n, (case, why))| Item::Stay(n, case, why)))
        }
        if !gone.is_empty() {
            items.push(Item::Heading(tr("Removed")));
            items.extend(gone.iter().cloned().enumerate().map(|(n, r)| Item::Gone(n, r)))
        }
        let none = items.is_empty();
        let items = Arc::new(items);
        let list = uniform_list(
            "worktree-cleanup",
            items.len(),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let rows = range.filter_map(|n| items.get(n));
                rows.map(|item| app.tree_item(item, cx)).collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        let list = if none {
            col()
                .flex_1()
                .items_center()
                .justify_center()
                .child(note(tr("No project has linked worktrees")))
                .into_any_element()
        } else {
            list.into_any_element()
        };
        let says = match count {
            0 => tr("Nothing to remove right now"),
            _ => format!(
                "{}   ·   {}",
                many(count, "1 worktree", "%d worktrees"),
                platform::bytes(Some(total))
            ),
        };
        let label = tr("Remove…");
        let go = if count > 0 && !state.looking && !index.busy {
            main_button(label, QUESTION, cx)
        } else {
            disabled_button(label, QUESTION)
        };
        let foot = row()
            .flex_shrink_0()
            .gap(px(8.))
            .child(note(says))
            .child(div().flex_1())
            .child(go);
        (list, foot)
    }
    fn tree_item(&self, item: &Item, cx: &mut Cx) -> Div {
        let t = look();
        let high = px(43.);
        let menu = |n: String, id: &Path, cx: &mut Cx| {
            let id = id.to_owned();
            tool(
                n,
                "ellipsis.circle",
                tr("More"),
                move |app, w, cx| {
                    let mut m = Choices::default();
                    app.tree_clean_choices(&mut m, &id);
                    m.open_inside(w, cx)
                },
                cx,
            )
        };
        match item {
            Item::Heading(text) => div()
                .h(high)
                .w_full()
                .flex()
                .items_end()
                .pb(px(4.))
                .px(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.soft)
                .child(text.clone()),
            Item::Fit(n, case, fit) => {
                line(WORKTREES, case.title.clone(), about(fit, &case.root), false)
                    .h(high)
                    .w_full()
                    .child(size(fit.size))
                    .child(menu(format!("tree-fit-{n}"), &case.id, cx))
            }
            Item::Stay(n, case, reason) => {
                let detail = match reason {
                    Some(reason) => why(reason),
                    None if self.projects.index.clean.trees.looking => tr("Looking…"),
                    None => paths::short(&case.root),
                };
                line(WORKTREES, case.title.clone(), detail, false)
                    .h(high)
                    .w_full()
                    .child(menu(format!("tree-stay-{n}"), &case.id, cx))
            }
            Item::Gone(n, gone) => {
                let when = projects::ui::activity(Some(gone.at)).to_lowercase();
                let detail = trf("Removed: %@", &[&when]);
                let detail = format!("{detail}   ·   {}", paths::short(&gone.root));
                let back = gone.clone();
                let can = gone.branch.is_some() && !self.projects.index.busy;
                line("clock.arrow.circlepath", gone.title.clone(), detail, false)
                    .h(high)
                    .w_full()
                    .child(size(gone.size))
                    .when(can, |d| {
                        d.child(act(
                            format!("tree-back-{n}"),
                            tr("Make Again"),
                            false,
                            move |app, _, cx| app.restore_tree(back.clone(), cx),
                            cx,
                        ))
                    })
                    .when(*n == 0, |d| {
                        d.child(tool(
                            "tree-forget",
                            "xmark",
                            tr("Clear This List"),
                            |app, _, cx| app.forget_trees(cx),
                            cx,
                        ))
                    })
            }
        }
    }
    /// What goes, and that this is how it will be from now on.
    pub(in crate::projects) fn trees_question(&self, cx: &mut Cx) -> Div {
        let t = look();
        let s = &self.projects;
        let rules = &s.index.prefs.cleaning.trees;
        let mut list = col()
            .id(QUESTION)
            .max_h(px(300.))
            .overflow_y_scroll()
            .gap(px(1.))
            .rounded(theme::round(8.))
            .bg(t.hover)
            .p(px(4.));
        for (n, (case, fit)) in s.asked_trees.iter().enumerate() {
            let never = case.id.clone();
            list = list.child(
                line(WORKTREES, case.title.clone(), about(fit, &case.root), false)
                    .child(size(fit.size))
                    .child(tool(
                        format!("tree-never-{n}"),
                        "minus.circle",
                        tr("Never for This Project"),
                        move |app, _, cx| app.never_remove(never.clone(), cx),
                        cx,
                    )),
            )
        }
        let count = s.asked_trees.len();
        let total: u64 = s.asked_trees.iter().map(|(_, fit)| fit.size).sum();
        let mut words = vec![tr(
            "These folders are deleted right away. Their branches stay, and a worktree can be made again from each one.",
        )];
        if rules.on && !rules.agreed {
            words.push(trf(
                "From now on Found does this by itself after %@ without use, and tells you each time.",
                &[&time(rules.days)],
            ))
        }
        let label = tr("Remove Now");
        let go = if count == 0 || s.index.busy {
            disabled_button(label, "Remove Now")
        } else {
            main_button(label, "Remove Now", cx)
        };
        dialog::sheet(560.)
            .text_size(px(13.))
            .child(
                row()
                    .gap(px(9.))
                    .child(symbol(WORKTREES, 16., t.accent))
                    .child(dialog::heading(many(
                        count,
                        "Remove 1 worktree?",
                        "Remove %d worktrees?",
                    )))
                    .child(div().flex_1())
                    .when(total > 0, |d| d.child(size(total))),
            )
            .child(list)
            .children(words.into_iter().map(note))
            .child(
                row()
                    .justify_end()
                    .gap(px(8.))
                    .child(button(tr("Cancel"), "Dismiss", cx))
                    .child(go),
            )
    }
}
/// What the card in the corner says about worktrees.
pub fn card(card: Card) -> (String, String) {
    let bytes = |n| platform::bytes(Some(n));
    match card {
        Card::Asks(n, size) => (
            many(n, "1 worktree can be removed", "%d worktrees can be removed"),
            trf(
                "%@ that nobody uses. Nothing goes until you agree.",
                &[&bytes(size)],
            ),
        ),
        Card::Cleaned(n, size) => (
            many(n, "1 worktree was removed", "%d worktrees were removed"),
            trf("%@. Their branches are still there.", &[&bytes(size)]),
        ),
    }
}
