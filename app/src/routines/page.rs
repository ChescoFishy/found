//! The page of routines in settings, the sheets over it, and the offer in the
//! corner of a window.
use super::*;
use settings::{Choice, Form, Switch, choice, menu_button};
use view::{button, col, disabled_button, main_button, row, symbol};

const EDIT: &str = "Edit Routine";
const APPLY: &str = "Apply Routine";
const DELETE: &str = "Delete Routine";
/// How many of the files that would move are shown by name.
const SHOWN: usize = 200;

/// What is open on the page. There is one settings window, so one of these.
#[derive(Default)]
pub struct Sheet {
    /// The routine that shows what it did.
    open: Option<u64>,
    draft: Draft,
    /// The files that would move, or why nobody can say.
    preview: Option<Result<Vec<(PathBuf, found_core::sys::Identity)>, String>>,
    /// Goes up with every question to the disk; only the last answer counts.
    turn: u64,
    /// Active background scan for the open sheet; assigning cancels the previous one.
    task: Option<Task<()>>,
}
#[derive(Default)]
struct Draft {
    /// None for a new one.
    id: Option<u64>,
    from: Option<PathBuf>,
    to: Option<PathBuf>,
    /// What there is now that would fit.
    fits: Option<(usize, String)>,
    /// Cached complete filenames of `from` (sorted), so typing filters in-memory.
    cached: Option<(PathBuf, Option<Vec<String>>)>,
    /// Folder currently being scanned by `Sheet::task`, if any.
    loading: Option<PathBuf>,
}

fn fits_from(names: &[String], pattern: &Pattern) -> (usize, String) {
    let matched: Vec<&Path> = names
        .iter()
        .filter(|n| pattern.matches(n))
        .map(|n| Path::new(n.as_str()))
        .collect();
    let count = matched.len();
    let listed = operations::listed(matched.into_iter());
    (count, listed)
}

/// Offers what was noticed, without getting in the way.
pub fn card(question: String, cx: &mut Cx) -> AnyElement {
    let t = theme::look();
    let card = col()
        .id("routine-offer")
        .role(Role::Status)
        .aria_label(question.clone())
        .w(px(320.))
        .p(px(14.))
        .gap(px(12.))
        .rounded(theme::round(18.))
        .bg(t.panel)
        .border_1()
        .border_color(t.line)
        .shadow_lg()
        .occlude()
        .child(
            row()
                .items_start()
                .gap(px(9.))
                .child(symbol("wand.and.stars", 14., t.soft).h(px(17.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(question),
                ),
        )
        .child(
            row()
                .gap(px(6.))
                .child(button(tr("Never for This"), "Never for This", cx))
                .child(div().flex_1())
                .child(button(tr("Not Now"), "Not Now", cx))
                .child(main_button(tr("Create"), "Create Routine", cx)),
        );
    theme::arrive(card, "routine-offer", point(0., 7.), t.theme.standard).into_any_element()
}
/// From one folder to another, in words.
fn way(r: &Routine) -> Div {
    let t = theme::look();
    let names = paths::told_apart(&[&r.from, &r.to]);
    let mut names = names
        .into_iter()
        .map(|(n, inside)| paths::titled(n, inside));
    let mut next = || names.next().unwrap_or_default();
    row()
        .gap(px(5.))
        .text_size(px(12.))
        .text_color(t.soft)
        .child(div().truncate().child(next()))
        .child(symbol("arrow.right", 9., t.soft))
        .child(div().truncate().child(next()))
}
fn small(text: String) -> Div {
    let t = theme::look();
    div().text_size(px(11.)).text_color(t.soft).child(text)
}

/// Folders to choose from: the usual ones, and those of other routines.
fn folders(source: bool, now: &Option<PathBuf>, used: &[PathBuf]) -> Vec<Choice> {
    let mut all: Vec<_> = ["Downloads", "Desktop", "Documents", "Pictures", "Movies"]
        .map(|n| home().join(n))
        .into();
    for path in used.iter().chain(now) {
        if !all.contains(path) {
            all.push(path.clone())
        }
    }
    let names: Vec<_> = all.iter().map(PathBuf::as_path).collect();
    let names = paths::told_apart(&names);
    let choose = move |path: PathBuf, app: &mut Browser, cx: &mut Cx| {
        let draft = &mut cx.global_mut::<Routines>().sheet.draft;
        *if source {
            &mut draft.from
        } else {
            &mut draft.to
        } = Some(path);
        app.routine_changed(cx);
        cx.notify()
    };
    let choices = all.into_iter().zip(names).map(|(path, (title, inside))| {
        let on = now.as_ref() == Some(&path);
        choice(paths::titled(title, inside), on, move |app, _, cx| {
            choose(path, app, cx)
        })
    });
    let mut choices: Vec<_> = choices.collect();
    if now.is_none() {
        choices.insert(0, choice(tr("Choose…"), true, |_, _, _| {}))
    }
    choices.push(choice(tr("Other…"), false, move |app, w, cx| {
        app.choose_folders(false, w, cx, move |app, paths, cx| {
            if let Some(path) = paths.into_iter().next() {
                choose(path, app, cx)
            }
        })
    }));
    choices
}

impl Browser {
    pub fn routines_page(&self, cx: &mut Cx) -> Div {
        let all = cx.global::<Routines>();
        let silent = all.saved.silent;
        let refused = all.saved.refused.len();
        let count = all.list().len();
        let mut form = Form::default()
            .section(tr("Suggestions"))
            .toggle(
                "suggest-routines",
                tr("Offer a routine when I move the same kind of file again"),
                !silent,
                cx,
                |_, _, cx| {
                    let all = cx.global_mut::<Routines>();
                    all.silence(!all.saved.silent)
                },
            )
            .note(tr(
                "To notice it, Found remembers the names of the files you moved last, for 30 days. They stay on this Mac, and go when you turn this off.",
            ));
        if refused > 0 {
            let text = if refused == 1 {
                tr("1 suggestion is not made any more")
            } else {
                trf("%d suggestions are not made any more", &[&refused])
            };
            form = form.status(text, String::new(), tr("Allow Again"), "Allow Again", cx)
        }
        form = form.section(tr("Routines"));
        for index in 0..count {
            let item = self.routine_row(index, cx);
            form = form.item(item)
        }
        if count == 0 {
            form = form.item(
                div()
                    .px(px(12.))
                    .py(px(12.))
                    .text_color(theme::look().soft)
                    .child(tr("Files that arrive in a folder can go on to another by themselves. There are no routines yet.")),
            )
        }
        col()
            .gap(px(10.))
            // A sheet needs room, however little there is under it.
            .min_h(px(350.))
            .child(form)
            .child(
                row()
                    .justify_end()
                    .child(button(tr("New Routine…"), "New Routine", cx)),
            )
            .child(
                small(tr(
                    "Routines run while Found is open. They only move files that arrive from now on, never replace one, and can be undone.",
                ))
                .px(px(12.)),
            )
    }
    fn routine_row(&self, index: usize, cx: &mut Cx) -> AnyElement {
        let t = theme::look();
        let dates = self.settings.dates;
        let date = move |d: &Deed| platform::date(d.at as i64 * 1000, dates).to_string();
        let (id, off, open, pattern, way_el, status, title, deeds) = {
            let all = cx.global::<Routines>();
            let Some(r) = all.list().get(index) else {
                return div().into_any_element();
            };
            let id = r.id;
            let open = all.sheet.open == Some(id);
            let trouble = all.trouble.get(&id).filter(|_| !r.off);
            let paused = trouble.map(|t| trf("Paused. %@", &[&reason(t, r)]));
            let last = (!open).then(|| {
                r.done.first().map(|d| match (&d.error, d.undone) {
                    (Some(_), _) => trf("Left “%1$@” in place · %2$@", &[&d.name, &date(d)]),
                    (_, true) => trf("Moved “%1$@” · Undone", &[&d.name]),
                    _ => trf("Moved “%1$@” · %2$@", &[&d.name, &date(d)]),
                })
            });
            let status = match (paused, last.flatten()) {
                (Some(why), _) => small(why).text_color(t.danger),
                (_, Some(last)) if !open => small(last).truncate(),
                (_, None) if !open => small(tr("Nothing arrived yet")),
                _ => div(),
            };
            let title = trf(
                "%1$@ from “%2$@” to “%3$@”",
                &[&r.pattern, &paths::shown(&r.from), &paths::shown(&r.to)],
            );
            let deeds = open.then(|| {
                r.done
                    .iter()
                    .map(|d| {
                        let (icon, color, what) = match (&d.error, d.undone) {
                            (Some(why), _) => ("exclamationmark.triangle", t.danger, why.clone()),
                            (_, true) => ("arrow.uturn.backward", t.soft, tr("Undone")),
                            _ => ("checkmark", t.soft, String::new()),
                        };
                        // It can have got another name, or have gone on since.
                        let now = name(&d.path);
                        let title = if now == d.name {
                            now
                        } else {
                            format!("{} → {now}", d.name)
                        };
                        row()
                            .gap(px(7.))
                            .text_size(px(12.))
                            .child(view::symbol_in(14., icon, 10., color))
                            .child(div().min_w_0().truncate().child(title))
                            .child(small(what).flex_1().min_w(px(20.)).truncate())
                            .child(small(date(d)).flex_shrink_0())
                    })
                    .collect::<Vec<_>>()
            });
            (
                id,
                r.off,
                open,
                r.pattern.clone(),
                way(r),
                status,
                title,
                deeds,
            )
        };
        let switch = div()
            .id(("routine-on", id as usize))
            .role(Role::CheckBox)
            .aria_label(title.clone())
            .aria_toggled(if off { Toggled::False } else { Toggled::True })
            .flex_shrink_0()
            .child(Switch(!off))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |_, _, _, cx| {
                let all = cx.global_mut::<Routines>();
                let from = all.saved.list.iter_mut().find(|r| r.id == id).map(|r| {
                    r.off = !r.off;
                    r.from.clone()
                });
                all.trouble.remove(&id);
                all.save();
                keeper::tend_where(|d| from.as_deref() == Some(d), cx);
                cx.stop_propagation()
            }));
        let soft = t.soft;
        let head = row()
            .id(("routine", id as usize))
            .role(Role::Button)
            .aria_label(title)
            .aria_expanded(open)
            .px(px(12.))
            .py(px(9.))
            .gap(px(10.))
            .hover(move |s| s.bg(t.hover))
            .child(
                symbol(
                    if open {
                        "chevron.down"
                    } else {
                        "chevron.right"
                    },
                    10.,
                    soft,
                )
                .w(px(12.)),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .when(off, |d| d.opacity(0.6))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(pattern),
                    )
                    .child(way_el)
                    .child(status),
            )
            .child(switch)
            .on_click(cx.listener(move |_, _, _, cx| {
                let sheet = &mut cx.global_mut::<Routines>().sheet;
                sheet.open = (sheet.open != Some(id)).then_some(id)
            }));
        let more = deeds.map(|deeds| {
            col()
                .pl(px(34.))
                .pr(px(12.))
                .pb(px(11.))
                .gap(px(5.))
                .when(deeds.is_empty(), |d| {
                    d.child(small(tr("Nothing arrived yet")))
                })
                .children(deeds)
                .child(
                    row()
                        .pt(px(6.))
                        .gap(px(6.))
                        .child(button(tr("Edit…"), EDIT, cx))
                        .child(button(tr("Apply to Files Already Here…"), APPLY, cx))
                        .child(div().flex_1())
                        .child(button(tr("Delete…"), DELETE, cx)),
                )
        });
        col().child(head).children(more).into_any_element()
    }

    pub fn routine_sheet_open(&self) -> bool {
        self.page == Some("Routines") && matches!(self.panel, EDIT | APPLY | DELETE)
    }
    pub fn routine_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) -> bool {
        if !self.routine_sheet_open() {
            return false;
        }
        match k.key.as_str() {
            "escape" => self.dismiss(w, cx),
            "enter" if !k.modifiers.modified() => match self.panel {
                EDIT => self.run("Save Routine", w, cx),
                APPLY => self.run("Move These Files", w, cx),
                _ => {}
            },
            _ => {}
        }
        true
    }
    fn open_routine(&self, cx: &App) -> Option<Routine> {
        let all = cx.global::<Routines>();
        let open = all.sheet.open?;
        all.list().iter().find(|r| r.id == open).cloned()
    }
    pub(super) fn routine_page_command(&mut self, cmd: &str, w: &mut Window, cx: &mut Cx) -> bool {
        match cmd {
            "New Routine" => {
                let downloads = home().join("Downloads");
                let sheet = &mut cx.global_mut::<Routines>().sheet;
                sheet.task = None;
                sheet.draft = Draft {
                    from: Some(downloads),
                    ..Default::default()
                };
                self.prompt(EDIT, String::new(), w, cx)
            }
            EDIT => {
                if let Some(r) = self.open_routine(cx) {
                    let sheet = &mut cx.global_mut::<Routines>().sheet;
                    sheet.task = None;
                    sheet.draft = Draft {
                        id: Some(r.id),
                        from: Some(r.from),
                        to: Some(r.to),
                        ..Default::default()
                    };
                    self.prompt(EDIT, r.pattern, w, cx)
                }
            }
            "Save Routine" if self.panel == EDIT => self.save_routine(w, cx),
            APPLY => {
                if let Some(r) = self.open_routine(cx) {
                    self.panel = APPLY;
                    w.focus(&self.focus, cx);
                    self.preview_routine(r, cx)
                }
            }
            "Move These Files" if self.panel == APPLY => {
                let sheet = &mut cx.global_mut::<Routines>().sheet;
                sheet.task = None;
                let files = sheet.preview.take();
                self.dismiss(w, cx);
                if let (Some(r), Some(Ok(files))) = (self.open_routine(cx), files) {
                    let ready = files.into_iter().map(|(path, id)| arrivals::Ready {
                        routine: r.id,
                        path,
                        id,
                    });
                    let ready: Vec<_> = ready.collect();
                    let this = cx.entity();
                    // The window with files says how it went, if there is one.
                    cx.defer(move |cx| {
                        let window = keeper::speaker(cx).unwrap_or(this);
                        keeper::set_off(&ready, window, cx)
                    })
                }
            }
            DELETE => {
                if self.open_routine(cx).is_some() {
                    self.panel = DELETE;
                    w.focus(&self.focus, cx)
                }
            }
            "Delete This Routine" if self.panel == DELETE => {
                let all = cx.global_mut::<Routines>();
                let open = all.sheet.open.take();
                let from = all
                    .saved
                    .list
                    .iter()
                    .find(|r| Some(r.id) == open)
                    .map(|r| r.from.clone());
                all.saved.list.retain(|r| Some(r.id) != open);
                all.save();
                keeper::tend_where(|d| from.as_deref() == Some(d), cx);
                self.dismiss(w, cx)
            }
            "Allow Again" => {
                let all = cx.global_mut::<Routines>();
                all.saved.refused.clear();
                all.save()
            }
            _ => return false,
        }
        true
    }
    fn draft_error(&self, cx: &App) -> Option<String> {
        let all = cx.global::<Routines>();
        let d = &all.sheet.draft;
        let text = self.input.read(cx).content.trim().to_owned();
        if Pattern::new(&text).is_empty() {
            return Some(tr("Say which files, such as invoice-*.pdf."));
        }
        let (Some(from), Some(to)) = (&d.from, &d.to) else {
            return Some(tr("Choose both folders."));
        };
        if from == to {
            return Some(tr("Both folders are the same."));
        }
        let same = |r: &Routine| {
            Some(r.id) != d.id && r.from == *from && r.pattern.eq_ignore_ascii_case(&text)
        };
        all.list()
            .iter()
            .any(same)
            .then(|| tr("There is a routine for these files already."))
    }
    fn save_routine(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.draft_error(cx).is_some() {
            return;
        }
        let pattern = self.input.read(cx).content.trim().to_owned();
        let all = cx.global_mut::<Routines>();
        all.sheet.task = None;
        let d = std::mem::take(&mut all.sheet.draft);
        let (Some(from), Some(to)) = (d.from, d.to) else {
            return;
        };
        let new_from = from.clone();
        let old_from = match all.saved.list.iter_mut().find(|r| Some(r.id) == d.id) {
            Some(r) => {
                let prev = r.from.clone();
                if r.from != from {
                    r.from_id = None
                }
                if r.to != to {
                    r.to_id = None
                }
                (r.pattern, r.from, r.to) = (pattern, from, to);
                all.trouble.remove(&d.id.unwrap_or_default());
                Some(prev)
            }
            None => {
                all.add(pattern, from, to);
                all.sheet.open = all.list().last().map(|r| r.id);
                None
            }
        };
        all.save();
        keeper::tend_where(
            |dir| dir == new_from || old_from.as_deref() == Some(dir),
            cx,
        );
        self.dismiss(w, cx)
    }
    /// Something about the routine being edited changed: count what fits.
    pub fn routine_changed(&mut self, cx: &mut Cx) {
        if self.panel != EDIT {
            return;
        }
        let pattern = Pattern::new(&self.input.read(cx).content);
        let sheet = &mut cx.global_mut::<Routines>().sheet;
        let Some(from) = sheet.draft.from.clone() else {
            sheet.draft.fits = None;
            sheet.draft.loading = None;
            sheet.task = None;
            return;
        };
        if pattern.is_empty() {
            sheet.draft.fits = None;
            return;
        }
        if let Some((cached_from, cached_names)) = &sheet.draft.cached
            && cached_from == &from
        {
            sheet.draft.fits = cached_names.as_deref().map(|n| fits_from(n, &pattern));
            sheet.draft.loading = None;
            sheet.task = None;
            return;
        }
        if sheet.draft.loading.as_ref() == Some(&from) {
            // Scan for this folder is already in flight; when it finishes it
            // will filter against the latest pattern in `self.input`.
            return;
        }
        sheet.turn += 1;
        let turn = sheet.turn;
        sheet.draft.loading = Some(from.clone());
        sheet.draft.fits = None;
        let scan_from = from.clone();
        let look = cx
            .background_executor()
            .spawn(async move { arrivals::complete_names(&scan_from).ok() });
        let task = cx.spawn(async move |this, cx| {
            let names = look.await;
            let _ = this.update(cx, |app, cx| {
                if app.panel != EDIT {
                    return;
                }
                let current = Pattern::new(&app.input.read(cx).content);
                let sheet = &mut cx.global_mut::<Routines>().sheet;
                if sheet.turn != turn || sheet.draft.from.as_ref() != Some(&from) {
                    return;
                }
                sheet.draft.loading = None;
                sheet.draft.fits = if current.is_empty() {
                    None
                } else {
                    names.as_deref().map(|n| fits_from(n, &current))
                };
                sheet.draft.cached = Some((from, names));
                cx.notify();
            });
        });
        cx.global_mut::<Routines>().sheet.task = Some(task);
    }
    fn preview_routine(&mut self, r: Routine, cx: &mut Cx) {
        let sheet = &mut cx.global_mut::<Routines>().sheet;
        sheet.turn += 1;
        sheet.preview = None;
        sheet.draft.loading = None;
        let turn = sheet.turn;
        let look = cx.background_executor().spawn(async move {
            let trouble = if !r.from.is_dir() {
                Some(Trouble::NoSource)
            } else if !r.to.is_dir() {
                Some(Trouble::NoTarget)
            } else if identity::of(&r.from) == identity::of(&r.to) {
                Some(Trouble::Same)
            } else {
                None
            };
            if let Some(trouble) = trouble {
                return Err(reason(&trouble, &r));
            }
            arrivals::there(&r.from, &Pattern::new(&r.pattern))
                .map_err(|_| reason(&Trouble::Closed, &r))
        });
        let task = cx.spawn(async move |_, cx| {
            let files = look.await;
            cx.update(|cx| {
                if cx.global::<Routines>().sheet.turn == turn {
                    cx.global_mut::<Routines>().sheet.preview = Some(files)
                }
            })
        });
        cx.global_mut::<Routines>().sheet.task = Some(task);
    }
    pub fn routine_sheet(&self, cx: &mut Cx) -> AnyElement {
        match self.panel {
            EDIT => self.edit_sheet(cx).into_any_element(),
            APPLY => self.apply_sheet(cx).into_any_element(),
            _ => {
                let title = self.open_routine(cx).map(|r| r.pattern).unwrap_or_default();
                self.message_box(
                    "exclamationmark.triangle.fill",
                    trf("Delete the routine for %@?", &[&title]),
                    tr("The files it moved stay where they are."),
                )
                .child(
                    row()
                        .justify_end()
                        .gap(px(8.))
                        .child(button(tr("Cancel"), "Dismiss", cx))
                        .child(dialog::risky(button(
                            tr("Delete"),
                            "Delete This Routine",
                            cx,
                        ))),
                ).into_any_element()
            }
        }
    }
    fn edit_sheet(&self, cx: &mut Cx) -> Div {
        let t = theme::look();
        let error = self.draft_error(cx);
        let draft = &cx.global::<Routines>().sheet.draft;
        let new = draft.id.is_none();
        let hint = match (&error, &draft.fits) {
            (Some(error), _) => error.clone(),
            (_, Some((0, _))) => tr("No file there fits now."),
            (_, Some((_, names))) => trf("Already there, and staying: %@", &[names]),
            _ => String::new(),
        };
        let line = |label: String, control: AnyElement| {
            row()
                .gap(px(10.))
                .child(
                    div()
                        .w(px(56.))
                        .flex_shrink_0()
                        .text_color(t.soft)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(control))
        };
        let folders = |source: bool, cx: &mut Cx| {
            let all = cx.global::<Routines>();
            let used = all
                .list()
                .iter()
                .map(|r| if source { &r.from } else { &r.to });
            let used: Vec<_> = used.cloned().collect();
            let draft = &all.sheet.draft;
            let now = if source { &draft.from } else { &draft.to }.clone();
            let id = if source { "routine-from" } else { "routine-to" };
            let choices = move |_: &Browser| folders(source, &now, &used);
            row()
                .child(menu_button(id, choices, self, cx))
                .into_any_element()
        };
        dialog::sheet(430.)
            .child(dialog::heading(tr(if new {
                "New Routine"
            } else {
                "Edit Routine"
            })))
            .child(
                col()
                    .gap(px(9.))
                    .text_size(px(13.))
                    .child(line(
                        tr("Files"),
                        view::field(&self.input).h(px(25.)).into_any_element(),
                    ))
                    .child(line(tr("From"), folders(true, cx)))
                    .child(line(tr("To"), folders(false, cx))),
            )
            .child(small(tr(
                "* stands for anything, ? for one letter, and {png,jpg} for one of several.",
            )))
            .child(small(hint).min_h(px(30.)))
            .child(
                row()
                    .justify_end()
                    .gap(px(8.))
                    .child(button(tr("Cancel"), "Dismiss", cx))
                    .child(if error.is_some() {
                        disabled_button(tr("Save"), "Save Routine")
                    } else {
                        main_button(tr("Save"), "Save Routine", cx)
                    }),
            )
    }
    fn apply_sheet(&self, cx: &mut Cx) -> Div {
        let t = theme::look();
        let r = self.open_routine(cx);
        let to = r.map(|r| paths::shown(&r.to)).unwrap_or_default();
        let preview = &cx.global::<Routines>().sheet.preview;
        let (title, detail, total, lines) = match preview {
            None => (tr("Looking for files…"), String::new(), 0, vec![]),
            Some(Err(why)) => (tr("Nothing can be moved now"), why.clone(), 0, vec![]),
            Some(Ok(files)) if files.is_empty() => {
                (tr("No file here fits"), String::new(), 0, vec![])
            }
            Some(Ok(files)) => (
                trf("Move %1$@ to “%2$@”?", &[&count(files.len()), &to]),
                tr("Nothing is replaced. A file whose name is taken gets a new one."),
                files.len(),
                files
                    .iter()
                    .take(SHOWN)
                    .map(|(p, _)| div().truncate().child(name(p)))
                    .collect(),
            ),
        };
        let more = total.saturating_sub(SHOWN);
        let ready = total > 0;
        dialog::sheet(430.)
            .child(dialog::heading(title))
            .when(!detail.is_empty(), |d| {
                d.child(div().text_size(px(12.)).text_color(t.soft).child(detail))
            })
            .when(ready, |d| {
                d.child(
                    col()
                        .id("routine-files")
                        .max_h(px(170.))
                        .overflow_y_scroll()
                        .p(px(10.))
                        .gap(px(3.))
                        .rounded(theme::round(8.))
                        .bg(t.hover)
                        .text_size(px(12.))
                        .children(lines)
                        .when(more > 0, |d| d.child(small(trf("and %d more", &[&more])))),
                )
            })
            .child(
                row()
                    .justify_end()
                    .gap(px(8.))
                    .child(button(
                        tr(if ready { "Cancel" } else { "Close" }),
                        "Dismiss",
                        cx,
                    ))
                    .when(ready, |d| {
                        d.child(main_button(tr("Move"), "Move These Files", cx))
                    }),
            )
    }
}
