//! The two tabs next to the map: what is there, and one of it in full. In a
//! narrow panel one takes the place of the other, in a wide one both fit.
use super::*;
use data::{Checks, Fits, Item, Review, Said, State as Stand};
use theme::{HighlightExt, look};
use ui::{note, tool};
use view::*;

/// From here on the list stays next to what is open.
const BOTH: f32 = 700.;
const LIST: f32 = 300.;
const ROW: f32 = 48.;

/// How a button looks: the one to press, or one of several.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Press {
    Main,
    Plain,
}
pub(super) fn press(
    id: impl Into<SharedString>,
    label: String,
    how: Press,
    action: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    cx: &mut Cx,
) -> theme::Highlight {
    let t = look();
    let button = button_body(label.into(), id.into()).on_click(cx.listener(move |app, _, w, cx| {
        cx.stop_propagation();
        action(app, w, cx)
    }));
    match how {
        Press::Main => {
            let accent = t.accent_fill;
            button
                .active(move |s| s.bg(accent))
                .text_color(t.on_accent)
                .highlight(accent, t.accent_hover, false)
        }
        Press::Plain => button.highlight(t.button, t.pressed, false),
    }
}
/// A word that is another in some languages where it says how something is:
/// "(state)" is of many, as in a filter, and "(one)" of a single one.
pub(super) fn stand(key: &str) -> String {
    let said = tr(key);
    said.strip_suffix(" (state)")
        .or_else(|| said.strip_suffix(" (one)"))
        .map(str::to_owned)
        .unwrap_or(said)
}
/// The sign of a pull request or an issue, its color, and what it says.
pub(super) fn sign(kind: Kind, state: Stand) -> (&'static str, Rgba, &'static str) {
    let t = look();
    let violet = || theme::readable(rgb(0x8957E5), &[t.window, t.panel, t.list], 3.);
    match (kind, state) {
        (Kind::Pull, Stand::Draft) => ("git-pull-request-draft", t.soft, "Draft (one)"),
        (Kind::Pull, Stand::Merged) => ("git-merge", violet(), "Merged (one)"),
        (Kind::Pull, Stand::Open) => ("git-pull-request", t.added, "Open (one)"),
        (Kind::Pull, _) => ("git-pull-request-closed", t.danger, "Closed (one)"),
        (Kind::Issue, Stand::Open | Stand::Draft) => {
            ("smallcircle.filled.circle", t.added, "Open (one)")
        }
        (Kind::Issue, Stand::NotPlanned) => ("slash.circle", t.soft, "Not planned"),
        (Kind::Issue, _) => ("checkmark.circle", violet(), "Closed (one)"),
    }
}
fn check_sign(state: Checks) -> Option<(&'static str, Rgba, &'static str)> {
    let t = look();
    match state {
        Checks::None => None,
        Checks::Passed => Some(("checkmark", t.added, "Checks passed")),
        Checks::Waiting => Some(("clock", t.warning, "Checks are running")),
        Checks::Failed => Some(("xmark", t.danger, "Checks failed")),
    }
}
fn review_sign(state: Review) -> Option<(&'static str, Rgba, &'static str)> {
    let t = look();
    match state {
        Review::None => None,
        Review::Approved => Some(("person.fill.checkmark", t.added, "Approved")),
        Review::Wanted => Some(("person.fill.questionmark", t.warning, "Review required")),
        Review::Changes => Some(("person.fill.xmark", t.danger, "Changes requested")),
    }
}
/// How long ago, and the day itself once nobody counts them any more.
pub(super) fn when(at: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    if at == 0 {
        String::new()
    } else if now.saturating_sub(at) < 30 * 86_400 {
        ui::activity(Some(at))
    } else {
        platform::date((at as i64).saturating_mul(1000), 4).to_string()
    }
}
fn chip(tag: &data::Tag) -> Div {
    let t = look();
    let base = rgb(tag.color);
    let back = theme::over(
        theme::part(base, if t.dark { 0.26 } else { 0.2 }),
        theme::over(t.list, t.window),
    );
    div()
        .flex_shrink_0()
        .max_w(px(150.))
        .truncate()
        .px(px(6.))
        .rounded_full()
        .bg(back)
        .text_size(px(10.5))
        .line_height(px(16.))
        .text_color(theme::readable(base, &[back], 4.5))
        .child(tag.name.clone())
}
/// Someone, without asking anyone for a picture.
fn badge(login: &str, side: f32) -> Div {
    let (back, ink) = map::avatars::tint_for(login, look().dark);
    row()
        .size(px(side))
        .flex_shrink_0()
        .justify_center()
        .rounded_full()
        .bg(back)
        .text_color(ink)
        .text_size(px(side * 0.46))
        .font_weight(FontWeight::SEMIBOLD)
        .child(map::avatars::initials(login, ""))
}
fn rule() -> Div {
    div()
        .h(px(1.))
        .w_full()
        .flex_shrink_0()
        .bg(look().line)
}

impl Browser {
    /// Next to Map, History and Contents, for a project that is on GitHub.
    pub(in crate::projects) fn github_switch(&self, i: usize, cx: &mut Cx) -> Option<Div> {
        let (repo, _) = self.mapped(i)?;
        Slug::of(repo.remote.as_deref()?)?;
        let now = self.projects.index.prefs.github;
        let choice = |label, tab, cx: &mut Cx| {
            self.map_choice(label, now == tab, cx, move |p| p.github = tab)
        };
        Some(
            row()
                .p(px(2.))
                .gap(px(2.))
                .rounded(theme::round(7.))
                .bg(look().button)
                .child(choice("Pull Requests", Tab::Pulls, cx))
                .child(choice("Issues", Tab::Issues, cx)),
        )
    }
    pub fn github_view(&mut self, i: usize, width: f32, cx: &mut Cx) -> Div {
        let Some((kind, own)) = self.github_tab(i) else {
            return col();
        };
        let root = self
            .mapped(i)
            .map_or_default(|(_, tree)| tree.root.clone());
        let all = &mut self.projects.github;
        if all.here[i].root != root {
            all.here[i] = Here {
                root,
                ..Default::default()
            };
        }
        let here = &mut all.here[i];
        // Where it was forked from is known from its own list.
        let original = all
            .lists
            .iter()
            .filter(|(key, _)| key.0 == own)
            .find_map(|(_, slot)| slot.value.as_ref()?.parent.clone());
        let slug = match &original {
            Some(original) if here.original => original.clone(),
            _ => own.clone(),
        };
        let key = (slug.clone(), kind, here.filter(kind));
        if here
            .open
            .as_ref()
            .is_some_and(|(of, what, _)| *of != slug || *what != kind)
        {
            here.open = None
        }
        let open = here.open.clone();
        if here.list.as_ref() != Some(&key) {
            here.list = Some(key.clone());
            here.rows = Default::default();
            all.settle()
        }
        if all.lists.entry(key.clone()).or_default().is_due() {
            self.load_list(key.clone(), false, cx)
        }
        if let Some(one) = &open {
            let slot = self.projects.github.ones.entry(one.clone()).or_default();
            if slot.is_due() {
                self.load_one(one.clone(), cx)
            }
        }
        let room = col().w_full().text_size(px(12.));
        if width >= BOTH {
            let side = self.github_list(i, &key, &own, original, LIST, open.as_ref(), cx);
            let main = match &open {
                Some(one) => self.github_one(i, one, width - LIST - 25., false, cx),
                None => col().items_center().justify_center().child(note(tr(match kind {
                    Kind::Pull => "Choose a pull request to read it.",
                    Kind::Issue => "Choose an issue to read it.",
                }))),
            };
            return room.child(
                row()
                    .items_start()
                    .size_full()
                    .gap(px(12.))
                    .child(side.w(px(LIST)).h_full().flex_shrink_0())
                    .child(div().w(px(1.)).h_full().flex_shrink_0().bg(look().line))
                    .child(main.flex_1().min_w_0().h_full()),
            );
        }
        room.child(
            match &open {
                Some(one) => self.github_one(i, one, width, true, cx),
                None => self.github_list(i, &key, &own, original, width, None, cx),
            }
            .size_full(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn github_list(
        &self,
        i: usize,
        key: &Of,
        own: &Slug,
        original: Option<Slug>,
        width: f32,
        open: Option<&One>,
        cx: &mut Cx,
    ) -> Div {
        let t = look();
        let (slug, kind, filter) = key.clone();
        let all = &self.projects.github;
        let empty = Slot::default();
        let slot = all.lists.get(key).unwrap_or(&empty);
        let filters = Filter::all(kind).iter().map(|&one| {
            let label = match one {
                Filter::Open => "Open (state)",
                Filter::Closed => "Closed (state)",
                Filter::Merged => "Merged (state)",
            };
            let on = one == filter;
            let said = stand(label);
            row()
                .id(label)
                .role(Role::RadioButton)
                .aria_label(said.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .h(px(20.))
                .px(px(7.))
                .rounded(theme::round(5.))
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(if on { t.ink } else { t.soft })
                .when(on, |d| d.bg(t.pressed))
                .when(!on, |d| d.hover(|s| s.bg(look().hover)))
                .child(said)
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    let here = &mut app.projects.github.here[i];
                    match kind {
                        Kind::Pull => here.pulls = one,
                        Kind::Issue => here.issues = one,
                    }
                    app.open_one(i, None, cx)
                }))
        });
        let filters = row().gap(px(1.)).children(filters.collect::<Vec<_>>());
        let again = key.clone();
        let new = slug.clone();
        let tools = row()
            .flex_shrink_0()
            .child(tool(
                "github-refresh",
                "arrow.clockwise",
                tr("Refresh"),
                move |app, _, cx| app.load_list(again.clone(), false, cx),
                cx,
            ))
            .child(tool(
                "github-new",
                "plus",
                tr(match kind {
                    Kind::Pull => "New Pull Request…",
                    Kind::Issue => "New Issue…",
                }),
                move |app, w, cx| {
                    app.active = i;
                    match kind {
                        Kind::Pull => app.ask_pull(w, cx),
                        Kind::Issue => app.ask_issue(new.clone(), w, cx),
                    }
                },
                cx,
            ));
        let head = row()
            .flex_shrink_0()
            .justify_between()
            .gap(px(4.))
            .child(filters)
            .child(tools);
        let place = original.map(|original| {
            let other = self.projects.github.here[i].original;
            let choice = |of: &Slug, on: bool, says: &'static str, cx: &mut Cx| {
                let original = says == "The original";
                row()
                    .id(says)
                    .role(Role::RadioButton)
                    .aria_label(format!("{}: {of}", tr(says)))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .min_w_0()
                    .gap(px(5.))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(if on { t.ink } else { t.soft })
                    .child(symbol(
                        if on { "largecircle.fill.circle" } else { "circle" },
                        10.,
                        if on { t.accent_text } else { t.soft },
                    ))
                    .child(div().min_w_0().truncate().child(of.to_string()))
                    .tooltip(tip(tr(says)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.projects.github.here[i].original = original;
                        app.open_one(i, None, cx)
                    }))
            };
            row()
                .flex_wrap()
                .flex_shrink_0()
                .gap_x(px(12.))
                .gap_y(px(3.))
                .child(choice(own, !other, "Your fork", cx))
                .child(choice(&original, other, "The original", cx))
        });
        let room = col().min_h_0().gap(px(7.)).child(head).children(place);
        let Some(list) = slot.value.clone() else {
            return room.child(match &slot.trouble {
                Some(e) => self.github_trouble(e, Some(slug.web()), cx),
                None => waiting(),
            });
        };
        let stale = slot
            .trouble
            .as_ref()
            .map(|e| note(e.title()).text_size(px(11.)).text_color(t.warning));
        let room = room.children(stale);
        if list.off || list.items.is_empty() {
            let (icon, said) = match (kind, filter) {
                _ if list.off => ("slash.circle", "Issues are turned off in this repository"),
                (Kind::Pull, Filter::Open) => ("git-pull-request", "No open pull requests"),
                (Kind::Pull, Filter::Closed) => {
                    ("git-pull-request-closed", "No closed pull requests")
                }
                (Kind::Pull, _) => ("git-merge", "No merged pull requests"),
                (Kind::Issue, Filter::Open) => ("checkmark.circle", "No open issues"),
                (Kind::Issue, _) => ("checkmark.circle", "No closed issues"),
            };
            return room.child(
                col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .child(symbol(icon, 24., t.faint))
                    .child(note(tr(said)).text_center()),
            );
        }
        let count = list.items.len();
        let more = list.next.is_some();
        let busy = slot.leash.is_some();
        let chosen = open.map(|one| one.2);
        let scroll = all.here[i].rows.clone();
        let next = key.clone();
        let rows = uniform_list(
            ("github-rows", i),
            count + usize::from(more),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|n| match list.items.get(n) {
                        Some(item) => {
                            let on = chosen == Some(item.number);
                            app.github_row(i, &next, item, on, width, cx)
                                .into_any_element()
                        }
                        None => {
                            let key = next.clone();
                            let said = trf("%d of %d", &[&count, &list.total]);
                            row()
                                .h(px(ROW))
                                .justify_center()
                                .gap(px(8.))
                                .child(note(said).text_size(px(11.)))
                                .child(if busy {
                                    note(tr("Loading…")).into_any_element()
                                } else {
                                    let more = move |app: &mut Browser, _: &mut Window, cx: &mut Cx| {
                                        app.load_list(key.clone(), true, cx)
                                    };
                                    press("github-more", tr("Load More"), Press::Plain, more, cx)
                                        .into_any_element()
                                })
                                .into_any_element()
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&scroll)
        .size_full();
        let rows = self.scrolled(("github-scroll", i), rows, &scroll, cx);
        room.child(div().flex_1().min_h_0().w_full().child(rows))
    }
    fn github_row(
        &self,
        i: usize,
        key: &Of,
        item: &Item,
        on: bool,
        width: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let kind = key.1;
        let (icon, color, state) = sign(kind, item.state);
        let age = when(item.created);
        let mut told = vec![
            format!("#{} {}", item.number, item.title),
            stand(state),
            item.author.clone(),
            age.clone(),
        ];
        let marks: Vec<_> = [check_sign(item.checks), review_sign(item.review)]
            .into_iter()
            .flatten()
            .collect();
        told.extend(marks.iter().map(|m| tr(m.2)));
        told.extend(item.tags.iter().map(|tag| tag.name.clone()));
        // A name needs room. Without it the color has to do, and the tip.
        let wide = width >= 420.;
        let tags = item.tags.iter().take(if wide { 4 } else { 5 }).map(|tag| {
            if wide {
                chip(tag)
            } else {
                div()
                    .size(px(8.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(rgb(tag.color))
                    .border(px(0.5))
                    .border_color(t.line)
            }
        });
        let one = (key.0.clone(), kind, item.number);
        let hover = t.hover;
        row()
            .id(("github-row", item.number as usize))
            .role(Role::Button)
            .aria_label(told.join(", "))
            .aria_selected(on)
            .h(px(ROW))
            .w_full()
            .px(px(6.))
            .gap(px(8.))
            .rounded(theme::round(6.))
            .cursor_pointer()
            .when(on, |d| d.bg(t.pressed))
            .when(!on, |d| d.hover(move |s| s.bg(hover)))
            .child(
                symbol(icon, 13., color)
                    .w(px(15.))
                    .self_start()
                    .mt(px(9.)),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.5))
                            .line_height(px(17.))
                            .child(item.title.clone()),
                    )
                    .child(
                        row()
                            .min_w_0()
                            .overflow_hidden()
                            .gap(px(5.))
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .text_color(t.soft)
                            .child(div().min_w_0().truncate().child(format!(
                                "#{} · {} · {}",
                                item.number,
                                item.author,
                                age
                            )))
                            .children(tags),
                    ),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(6.))
                    .children(marks.iter().map(|m| symbol(m.0, 10.5, m.1)))
                    .when(item.comments > 0, |d| {
                        d.child(
                            row()
                                .gap(px(2.))
                                .text_size(px(10.5))
                                .text_color(t.soft)
                                .child(symbol("bubble.left", 10., t.soft))
                                .child(ui::brief(item.comments)),
                        )
                    }),
            )
            .tooltip(tip(told.join("\n")))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.open_one(i, Some(one.clone()), cx)
            }))
    }

    /// Why there is nothing to see, and what to do about it.
    pub(super) fn github_trouble(&self, e: &Trouble, web: Option<String>, cx: &mut Cx) -> Div {
        let t = look();
        let command = (*e == Trouble::SignedOut).then(|| {
            div()
                .max_w_full()
                .px(px(8.))
                .py(px(5.))
                .rounded(theme::round(6.))
                .bg(t.button)
                .font_family(theme::MONO)
                .text_size(px(11.))
                .child(gh::SIGN_IN)
        });
        let mut ways = row().flex_wrap().justify_center().gap(px(6.));
        match e {
            Trouble::Missing => {
                let get = |_: &mut Browser, _: &mut Window, cx: &mut Cx| browse(gh::DOWNLOAD, cx);
                let label = tr("Get GitHub CLI");
                ways = ways.child(press("github-get", label, Press::Main, get, cx))
            }
            Trouble::SignedOut => {
                let label = tr("Copy and Open Terminal");
                let sign_in = |app: &mut Browser, _: &mut Window, cx: &mut Cx| {
                    app.copy_told(vec![gh::SIGN_IN.into()], cx);
                    app.project_terminal(home())
                };
                ways = ways.child(press("github-sign-in", label, Press::Main, sign_in, cx))
            }
            _ => {}
        }
        let again = |app: &mut Browser, _: &mut Window, cx: &mut Cx| {
            app.retry_github(cx);
        };
        ways = ways.child(press("github-again", tr("Try Again"), Press::Plain, again, cx));
        if let Some(web) = web.filter(|_| !matches!(e, Trouble::Offline | Trouble::Missing)) {
            let label = tr("Open in Browser");
            let open = move |_: &mut Browser, _: &mut Window, cx: &mut Cx| browse(&web, cx);
            ways = ways.child(press("github-web", label, Press::Plain, open, cx))
        }
        col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(9.))
            .px(px(8.))
            .text_center()
            .child(symbol(e.icon(), 26., t.faint))
            .child(
                div()
                    .max_w(px(380.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(e.title()),
            )
            .child(note(e.detail()).max_w(px(380.)))
            .children(command)
            .child(ways.pt(px(3.)))
    }

    /// One of them, from its title to the last comment.
    fn github_one(&self, i: usize, one: &One, width: f32, back: bool, cx: &mut Cx) -> Div {
        let t = look();
        let (slug, kind, number) = one.clone();
        let web = page(&slug, kind, number);
        let empty = Slot::default();
        let slot = self.projects.github.ones.get(one).unwrap_or(&empty);
        let again = one.clone();
        let open = web.clone();
        let head = row()
            .flex_shrink_0()
            .gap(px(3.))
            .when(back, |d| {
                d.child(tool(
                    "github-back",
                    "chevron.left",
                    tr("Back"),
                    move |app, _, cx| app.open_one(i, None, cx),
                    cx,
                ))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(t.soft)
                    .child(format!("{slug} #{number}")),
            )
            .child(tool(
                "github-one-refresh",
                "arrow.clockwise",
                tr("Refresh"),
                move |app, _, cx| app.load_one(again.clone(), cx),
                cx,
            ))
            .child(tool(
                "github-one-web",
                "safari",
                tr("Open in Browser"),
                move |_, _, cx| browse(&open, cx),
                cx,
            ));
        let room = col().min_h_0().gap(px(7.)).child(head);
        let Some(detail) = slot.value.clone() else {
            return room.child(match &slot.trouble {
                Some(e) => self.github_trouble(e, Some(web), cx),
                None => waiting(),
            });
        };
        let item = &detail.item;
        let (icon, color, state) = sign(kind, item.state);
        let pill = row()
            .flex_shrink_0()
            .gap(px(4.))
            .h(px(19.))
            .px(px(7.))
            .rounded_full()
            .bg(theme::part(color, 0.16))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .child(symbol(icon, 10.5, color))
            .child(stand(state));
        let about = match &detail.pull {
            Some(p) => {
                let from = match (&p.from, p.crosses) {
                    (Some(from), true) => format!("{}:{}", from.owner, p.head),
                    _ => p.head.clone(),
                };
                let commits =
                    ui::counted(p.commits as usize, "1 commit", "%d commits");
                let who = format!("{} · {}", item.author, when(item.created));
                trf(
                    "%1$@ · %2$@ from %3$@ into %4$@",
                    &[&who, &commits, &from, &p.base],
                )
            }
            None => trf("%1$@ · %2$@", &[&item.author, &when(item.created)]),
        };
        let mut text = col()
            .id(("github-text", i))
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.projects.github.here[i].text)
            .gap(px(11.))
            .pb(px(8.))
            .child(
                div()
                    .text_size(px(14.5))
                    .line_height(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(item.title.clone()),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(pill)
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(11.5))
                            .text_color(t.soft)
                            .child(about),
                    ),
            );
        if !item.tags.is_empty() {
            text = text.child(
                row()
                    .flex_wrap()
                    .gap(px(5.))
                    .children(item.tags.iter().map(chip)),
            )
        }
        if let Some(pull) = &detail.pull {
            text = text.child(standing(item, pull))
        }
        text = text.child(rule()).child(if detail.body.is_empty() {
            note(tr("No description")).into_any_element()
        } else {
            super::text::show(&detail.body, 12.5).into_any_element()
        });
        if detail.older > 0 {
            text = text.child(note(ui::counted(
                detail.older,
                "1 earlier comment is on GitHub",
                "%d earlier comments are on GitHub",
            )))
        }
        text = text.children(detail.said.iter().map(remark));
        let foot = self.github_ways(i, one, &detail, width, cx);
        room.child(text).child(rule()).child(foot)
    }
    /// What can be done with it. Each opens a sheet that says what it will do.
    fn github_ways(
        &self,
        i: usize,
        one: &One,
        detail: &Arc<Detail>,
        width: f32,
        cx: &mut Cx,
    ) -> Div {
        use sheet::What;
        let open = detail.item.state.is_open();
        let mut ways = row()
            .flex_wrap()
            .flex_shrink_0()
            .gap(px(6.))
            .when(width >= BOTH - LIST, |d| d.justify_end());
        let ask = |id: &'static str, label: &str, how: Press, what: fn(One, Arc<Detail>) -> What, cx: &mut Cx| {
            let (one, detail) = (one.clone(), detail.clone());
            let open = move |app: &mut Browser, w: &mut Window, cx: &mut Cx| {
                app.active = i;
                app.open_github(what(one.clone(), detail.clone()), w, cx)
            };
            press(id, tr(label), how, open, cx)
        };
        if detail.can_close && detail.item.state != Stand::Merged {
            ways = ways.child(if open {
                ask("github-close", "Close…", Press::Plain, What::Close, cx)
            } else {
                ask("github-reopen", "Reopen…", Press::Plain, What::Close, cx)
            })
        }
        if !detail.locked {
            ways = ways.child(ask("github-comment", "Comment…", Press::Plain, What::Comment, cx))
        }
        if let Some(pull) = &detail.pull {
            if open || pull.from.is_some() {
                let (one, detail) = (one.clone(), detail.clone());
                let check_out = move |app: &mut Browser, w: &mut Window, cx: &mut Cx| {
                    app.active = i;
                    app.ask_check_out(i, one.clone(), detail.clone(), w, cx)
                };
                ways = ways.child(press(
                    "github-checkout",
                    tr("Check Out…"),
                    Press::Plain,
                    check_out,
                    cx,
                ))
            }
            if open && pull.can_merge {
                ways = ways.child(ask("github-merge", "Merge…", Press::Main, What::Merge, cx))
            }
        }
        ways
    }
}
/// Whether it can go in: the lines, the checks and the reviews.
fn standing(item: &Item, pull: &data::Pull) -> Div {
    let t = look();
    let line = |icon: &str, color: Rgba, words: AnyElement| {
        row()
            .items_start()
            .gap(px(7.))
            .child(symbol(icon, 11., color).w(px(14.)).h(px(16.)))
            .child(div().flex_1().min_w_0().child(words))
    };
    let files = ui::counted(pull.files as usize, "1 file", "%d files");
    let lines = row()
        .gap(px(5.))
        .child(files)
        .child(div().text_color(t.added).child(format!("+{}", pull.added)))
        .child(
            div()
                .text_color(t.danger)
                .child(format!("−{}", pull.removed)),
        );
    let mut all = col()
        .w_full()
        .gap(px(5.))
        .p(px(9.))
        .rounded(theme::round(8.))
        .bg(t.button)
        .text_size(px(11.5))
        .line_height(px(16.))
        .child(line("doc.text", t.soft, lines.into_any_element()));
    if let Some((icon, color, said)) = check_sign(item.checks) {
        // How many of them made it what it is. Those that passed are only counted.
        let such = pull.checks.iter().filter(|c| c.state == item.checks);
        let such = such.count();
        let rest = pull.checks.iter().filter(|c| c.state != Checks::Passed);
        let words = col()
            .child(if such > 0 {
                trf("%1$@ (%2$@ of %3$@)", &[&tr(said), &such, &pull.checks.len()])
            } else {
                tr(said)
            })
            .children(rest.take(6).map(|c| {
                let color = check_sign(c.state).map_or(t.soft, |s| s.1);
                row()
                    .gap(px(5.))
                    .text_color(t.soft)
                    .child(div().size(px(6.)).flex_shrink_0().rounded_full().bg(color))
                    .child(div().min_w_0().truncate().child(c.name.clone()))
            }));
        all = all.child(line(icon, color, words.into_any_element()))
    }
    if let Some((icon, color, said)) = review_sign(item.review) {
        all = all.child(line(icon, color, tr(said).into_any_element()))
    }
    if item.state.is_open() {
        let (icon, color, said) = fit(pull.fits);
        all = all.child(line(icon, color, tr(said).into_any_element()))
    }
    all
}
pub(super) fn fit(fits: Fits) -> (&'static str, Rgba, &'static str) {
    let t = look();
    match fits {
        Fits::Yes => ("checkmark", t.added, "No conflicts with the base branch"),
        Fits::Conflicts => (
            "xmark",
            t.danger,
            "It conflicts with the base branch, which has to be solved first",
        ),
        Fits::Blocked => (
            "lock",
            t.warning,
            "The rules of the repository do not allow merging it yet",
        ),
        Fits::Behind => ("arrow.down", t.warning, "The base branch has newer commits"),
        Fits::Unknown => ("clock", t.soft, "GitHub is still checking for conflicts"),
    }
}
/// Something somebody said about it.
fn remark(said: &Said) -> Div {
    let t = look();
    let review = said.review.and_then(review_sign);
    let head = row()
        .gap(px(6.))
        .text_size(px(11.5))
        .child(badge(&said.author, 18.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(said.author.clone()),
        )
        .children(review.map(|(icon, color, words)| {
            row()
                .flex_shrink_0()
                .gap(px(4.))
                .text_color(t.soft)
                .child(symbol(icon, 10.5, color))
                .child(tr(words))
        }))
        .child(
            div()
                .flex_shrink_0()
                .text_color(t.soft)
                .child(when(said.at)),
        );
    col()
        .w_full()
        .gap(px(6.))
        .p(px(9.))
        .rounded(theme::round(8.))
        .border_1()
        .border_color(t.line)
        .child(head)
        .when(!said.body.is_empty(), |d| {
            d.child(super::text::show(&said.body, 12.))
        })
}
fn waiting() -> Div {
    col()
        .flex_1()
        .items_center()
        .justify_center()
        .child(note(tr("Asking GitHub…")))
}
