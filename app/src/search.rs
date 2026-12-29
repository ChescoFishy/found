//! Finding inside a folder. The results take the place of the pane's rows, so
//! selecting, opening and every command work on them as on any other files.
use super::*;
use found_core::search::{self as engine, FileKind, Filter, Search, SizeOp};
use found_core::{content::Needle, fuzzy, name::fold};
use locale::trf;
use platform::watch::Watch;
use std::time::Duration;
use theme::look;
use view::*;

mod tips;

/// What a pane knows about its search besides the text. It goes with the search.
#[derive(Default)]
pub struct Find {
    /// The Git index is a collection even without a text filter.
    pub projects: bool,
    /// Folded, to mark in the names.
    words: Vec<String>,
    /// The filters in the text: where each is and what it means.
    chips: Vec<(std::ops::Range<usize>, SharedString)>,
    /// What has to be inside the files.
    pub texts: Vec<Needle>,
    /// Only what changed since the last commit.
    pub changed: bool,
    /// Nothing was asked for so far, only which way.
    pub unasked: bool,
    /// Values of a filter that is still being typed.
    choices: Vec<String>,
    choice: usize,
    /// All of the home folder and not only this one.
    home: bool,
    /// Hidden files too, whatever the settings say.
    pub hidden: bool,
    /// By a column someone asked for, not the best match first.
    sorted: bool,
    /// The rows are of this text, and not still of the one before.
    fresh: bool,
    /// Return came before the results did, and with it perhaps a command.
    waiting: Option<Option<&'static str>>,
    /// How the folder was when the search began, to go back to.
    before: Option<Arc<history::Seen>>,
}
impl Pane {
    pub fn display_title(&self) -> String {
        if self.find.projects {
            tr("Projects")
        } else {
            paths::shown(self.base())
        }
    }
    pub fn searching(&self) -> bool {
        self.find.projects || !self.query.is_empty()
    }
    /// Whether what is there now is not yet the answer to what was typed.
    fn awaits(&self) -> bool {
        self.loading && (self.rows.is_empty() || !self.find.fresh)
    }
}
impl Find {
    /// How it was asked for besides the text, and the same again.
    pub fn ways(&self) -> [bool; 3] {
        [self.home, self.hidden, self.sorted]
    }
    pub fn before(&self) -> Option<Arc<history::Seen>> {
        self.before.clone()
    }
    pub fn again([home, hidden, sorted]: [bool; 3], before: Option<Arc<history::Seen>>) -> Self {
        Self {
            before,
            home,
            hidden,
            sorted,
            ..Default::default()
        }
    }
}
impl Pane {
    pub fn search_root(&self) -> PathBuf {
        if self.find.home {
            home()
        } else {
            self.path().to_owned()
        }
    }
    /// The words by which the results are ordered, if they are.
    fn best_by(&self) -> Option<Vec<String>> {
        self.shows_best_first().then(|| self.find.words.clone())
    }
    /// Projects have an order of their own.
    pub fn shows_best_first(&self) -> bool {
        !self.find.sorted && !self.find.projects && !self.find.words.is_empty()
    }
}
fn arrange(
    rows: &mut [Entry],
    options: settings::Options,
    root: &Path,
    best: &Option<Vec<String>>,
) {
    listing::sort(rows, options.order());
    if let Some(words) = best {
        engine::best_first(rows, root, words)
    }
}
/// A key and what it does, for where that has to be learned.
pub fn key_hint(key: &'static str, does: String) -> Div {
    let t = look();
    row()
        .flex_shrink_0()
        .gap(px(4.))
        .text_color(t.soft)
        .child(div().text_color(t.ink).child(key))
        .child(does)
}
fn kind_name(kind: FileKind) -> String {
    match kind {
        FileKind::Image => tr("Images"),
        FileKind::Video => tr("Videos"),
        FileKind::Audio => tr("Audio"),
        FileKind::Document => tr("Documents"),
        FileKind::Folder => tr("Folders"),
        FileKind::Archive => tr("Archives"),
        FileKind::Code => tr("Code"),
    }
}
/// What a filter means, in words. `typed` still has its capitals and accents.
fn chip(filter: &Filter, typed: &str) -> String {
    let since = |ms: i64| match ms / 86_400_000 {
        1 => tr("Last 24 hours"),
        365 => tr("Last 12 months"),
        days => trf("Last %d days", &[&days]),
    };
    match filter {
        Filter::Kinds(all) => {
            let all: Vec<_> = all.iter().map(|k| kind_name(*k)).collect();
            all.join(", ")
        }
        Filter::Exts(all) => format!(".{}", all.join(", .")),
        Filter::Size(size) => {
            let sign = match size.op {
                SizeOp::Gt => ">",
                SizeOp::Ge => "≥",
                SizeOp::Lt => "<",
                SizeOp::Le => "≤",
                SizeOp::Eq => "=",
            };
            format!("{sign} {}", platform::bytes(Some(size.bytes)))
        }
        Filter::Modified(ms) => since(*ms),
        Filter::Opened(ms) => trf("Opened: %@", &[&since(*ms)]),
        Filter::Opens(1) => tr("Opened before"),
        Filter::Opens(n) => trf("Opened %d times or more", &[n]),
        Filter::Within(_) => {
            let folder = typed.split_once(':').map_or(typed, |(_, f)| f);
            trf("Inside “%@”", &[&folder])
        }
        Filter::Text(text) => trf("Contains “%@”", &[text]),
        Filter::Changed => tr("Changed"),
    }
}
/// Values that finish a filter. Match accents the same way the search does.
fn completions(last: &str) -> Vec<String> {
    let last = fold(last);
    let kind = tr("kind:");
    let (key, values): (&str, &[&str]) = if last.starts_with(&kind) {
        (
            &kind,
            &[
                "code", "folder", "image", "video", "audio", "document", "archive",
            ],
        )
    } else if last.starts_with("ext:") {
        ("ext:", &["rs", "ts", "py", "md", "json", "pdf", "png"])
    } else if last.starts_with("git:") {
        ("git:", &["changed"])
    } else if last.starts_with('>') {
        (">", &["1mb", "10mb", "100mb", "1gb"])
    } else if last.starts_with('<') {
        ("<", &["1kb", "100kb", "1mb"])
    } else {
        return vec![];
    };
    let typed = &last[key.len()..];
    values
        .iter()
        .map(|v| tr(v))
        .filter(|v| {
            let value = fold(v);
            value != typed && value.starts_with(typed)
        })
        .map(|v| format!("{key}{v}"))
        .collect()
}
/// The last word being typed, unless it is inside quotes or after a space.
fn tail(text: &str) -> &str {
    if text.ends_with(char::is_whitespace) {
        return "";
    }
    let Some(last) = engine::parts(text).pop() else {
        return "";
    };
    if last.range.end != text.len() {
        return "";
    }
    let token = &text[last.range];
    if token.starts_with('"')
        || last
            .filter
            .as_ref()
            .is_some_and(|f| matches!(f, Filter::Text(_)))
    {
        return "";
    }
    token
}
/// Filters to go on with, as they are typed.
fn suggestions(text: &str, git: bool) -> Vec<String> {
    let last = tail(text);
    let known = completions(last);
    if !known.is_empty() {
        return known;
    }
    let parts = engine::parts(text);
    let has = |f: fn(&Filter) -> bool| parts.iter().any(|p| p.filter.as_ref().is_some_and(f));
    [
        (tr("kind:"), has(|f| matches!(f, Filter::Kinds(_)))),
        ("ext:".into(), has(|f| matches!(f, Filter::Exts(_)))),
        (tr("text:"), has(|f| matches!(f, Filter::Text(_)))),
        (">10mb".into(), has(|f| matches!(f, Filter::Size(_)))),
        (tr("today"), has(|f| matches!(f, Filter::Modified(_)))),
        (tr("week"), has(|f| matches!(f, Filter::Modified(_)))),
        (tr("folder:"), has(|f| matches!(f, Filter::Within(_)))),
        (
            format!("git:{}", tr("changed")),
            !git || has(|f| matches!(f, Filter::Changed)),
        ),
    ]
    .into_iter()
    .filter_map(|(s, used)| (!used).then_some(s))
    .collect()
}
/// Use the parser's literal spelling only when inserting the filter.
fn suggestion_label(pick: &str) -> String {
    if pick == tr("kind:") {
        tr("Kind")
    } else if pick == "ext:" {
        tr("Extension")
    } else if pick == tr("text:") {
        tr("Inside files")
    } else if pick == tr("folder:") {
        tr("Folder")
    } else if pick == tr("today") {
        tr("Today")
    } else if pick == tr("week") {
        tr("Last 7 Days")
    } else if pick == ">10mb" {
        tr("Over 10 MB")
    } else if pick.starts_with("git:") {
        tr("Changed")
    } else {
        // When completing e.g. kind:im the prefix is already in the field.
        pick.rsplit(':').next().unwrap_or(pick).to_owned()
    }
}
/// Removing one chip must preserve whitespace inside quoted names and text.
fn without_filter(text: &str, range: std::ops::Range<usize>) -> Option<String> {
    text.get(range.clone())?;
    let left = text[..range.start].trim_end();
    let right = text[range.end..].trim_start();
    let gap = if left.is_empty() || right.is_empty() {
        ""
    } else {
        " "
    };
    Some(format!("{left}{gap}{right}"))
}
/// The text with a suggestion in it, in place of its own beginning.
fn suggested(text: &str, pick: &str) -> String {
    let last = tail(text);
    let begun = !last.is_empty() && fold(pick).starts_with(&fold(last));
    let kept = if begun {
        &text[..text.len() - last.len()]
    } else {
        text
    };
    let gap = if kept.is_empty() || kept.ends_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    // One that is complete makes room for the next word.
    let end = if pick.ends_with(':') { "" } else { " " };
    format!("{kept}{gap}{pick}{end}")
}

struct Snapshot {
    rows: Arc<Vec<Entry>>,
    index: load::Index,
    done: bool,
}
#[allow(clippy::too_many_arguments)]
async fn search(
    root: PathBuf,
    text: String,
    options: settings::Options,
    best: Option<Vec<String>>,
    hidden: listing::Hidden,
    among: Option<engine::Among>,
    stop: archive::Stop,
    tx: async_channel::Sender<Snapshot>,
) {
    if archive::around(&root).is_some() {
        let mut all = vec![];
        let send = |all: &[Entry], done| {
            let mut rows = all.to_vec();
            arrange(&mut rows, options, &root, &best);
            let index = load::index(&rows);
            let rows = Arc::new(rows);
            tx.send_blocking(Snapshot { rows, index, done }).is_ok()
        };
        let mut last = std::time::Instant::now();
        let _ = archive::search(&root, &text, hidden, &stop, |more| {
            all.extend(more);
            let wait = last.elapsed() < Duration::from_millis(80);
            wait || {
                last = std::time::Instant::now();
                send(&all, false)
            }
        });
        send(&all, true);
        return;
    }
    let engine = Search::start_among(&root, &text, hidden, among);
    let (notify, updates) = operations::notifier();
    engine.set_notifier(notify);
    let mut last_count = usize::MAX;
    while updates.recv().await.is_ok() {
        // Observe completion before copying; a final hit between these reads
        // still has a pending notification if the engine was not finished.
        let done = engine.is_finished();
        let count = engine.count();
        if !done && count == last_count {
            continue;
        }
        last_count = count;
        let mut entries = engine.results();
        arrange(&mut entries, options, &root, &best);
        let index = load::index(&entries);
        let snapshot = Snapshot {
            rows: Arc::new(entries),
            index,
            done,
        };
        if tx.send(snapshot).await.is_err() || done {
            break;
        }
    }
}

impl Browser {
    pub fn search_changed(&mut self, cx: &mut Cx) {
        let text = self.input.read(cx).content.trim().to_owned();
        if self.panel == "Command Palette" {
            return self.rank_palette(text, cx);
        }
        if self.edit.search_tips.take().is_some() {
            cx.notify();
        }
        self.search_for(text, cx);
        if self.pane().find.projects {
            return;
        }
        let raw = self.input.read(cx).content.to_string();
        let last = tail(&raw);
        let choices = if last.contains(':')
            && engine::parts(last)
                .first()
                .is_some_and(|p| p.filter.is_none())
        {
            completions(last)
        } else {
            vec![]
        };
        let find = &mut self.current().find;
        find.choices = choices;
        find.choice = 0;
    }
    fn search_for(&mut self, text: String, cx: &mut Cx) {
        self.search_in(text, self.pane().find.projects, cx)
    }
    pub fn browse_projects(&mut self, w: &mut Window, cx: &mut Cx) {
        self.dismiss(w, cx);
        let p = self.current();
        if !p.find.projects {
            // They are a place of their own to go back and forward to.
            let seen = p.seen();
            p.fold();
            p.history.here = Some(seen);
            p.history.visit_projects()
        }
        self.search_in(String::new(), true, cx);
        self.run("Find", w, cx);
    }
    fn search_in(&mut self, text: String, projects: bool, cx: &mut Cx) {
        if self.pane().query == text && self.pane().find.projects == projects {
            return;
        }
        if text.is_empty() && !projects {
            return self.end_search(cx);
        }
        let home = self.panel == "Find" && !projects && self.edit.search_home;
        let p = self.current();
        if !p.searching() {
            p.find = Find {
                home,
                projects,
                before: Some(p.seen()),
                ..Default::default()
            };
            p.back = None;
            p.expanded.clear();
            p.before.clear();
            // Other results of the same search stay until better ones are
            // there; the files of the folder are none.
            p.after = None;
            p.after_watch = None;
            browser::replace_rows(p, Arc::default(), cx);
        }
        p.selected.clear();
        p.cursor = None;
        p.anchor = None;
        p.scroll = Default::default();
        p.find.fresh = false;
        p.find.waiting = None;
        if p.find.projects != projects {
            p.find = Find {
                projects,
                before: p.find.before.take(),
                ..Default::default()
            };
            browser::replace_rows(p, Arc::default(), cx);
        }
        p.query = text;
        self.refresh_search(self.active, cx)
    }
    /// Search for something else, wherever the text is now.
    pub fn retype(&mut self, text: String, w: &mut Window, cx: &mut Cx) {
        if self.panel == "Find" {
            self.input.update(cx, |input, cx| input.set(text, 0, w, cx))
        } else {
            self.search_for(text.trim().to_owned(), cx)
        }
    }
    /// Back to the folder as it was, or with what was chosen if it is in it.
    pub fn end_search(&mut self, cx: &mut Cx) {
        let mode = self.settings.get(self.pane().path()).mode;
        let p = self.current();
        if !p.searching() {
            return;
        }
        if p.find.projects && p.history.can(false) {
            return self.step_by(false, 1, cx);
        }
        p.query.clear();
        p.expanded.clear();
        p.stop();
        p.scroll = Default::default();
        let before = std::mem::take(&mut p.find).before;
        if let Some(seen) = before.filter(|b| b.folder == p.path()) {
            let here = |path: &&PathBuf| path.parent() == Some(seen.folder.as_path());
            let chosen: HashSet<_> = p.selected.iter().filter(here).cloned().collect();
            p.selected.clear();
            p.come_back(seen, mode);
            // Chosen meanwhile, which wins over what was before.
            if !chosen.is_empty() {
                p.selected = chosen.into()
            }
        }
        // It comes into view if it is not where it was.
        p.cursor = None;
        p.reveal = true;
        browser::replace_rows(p, Arc::default(), cx);
        self.load(self.active, cx);
    }
    pub fn refresh_search(&mut self, i: usize, cx: &mut Cx) {
        self.serial += 1;
        let ticket = self.serial;
        let p = &mut self.panes[i];
        p.stop();
        p.ticket = ticket;
        p.loading = true;
        p.error = None;
        let root = p.search_root();
        let query = p.query.clone();
        p.find.words.clear();
        p.find.chips.clear();
        p.find.texts.clear();
        p.find.changed = false;
        let projects = p.find.projects.then(|| self.projects.index.clone());
        let open = p.expanded.clone();
        p.find.unasked = !p.find.projects && engine::Query::parse(&query, 0).is_empty();
        if p.find.projects {
            p.find.words = query.split_whitespace().map(fold).collect();
        } else {
            for part in engine::parts(&query) {
                if let Some(Filter::Text(text)) = &part.filter {
                    let Some(needle) = Needle::new(text) else {
                        continue;
                    };
                    p.find.texts.push(needle)
                }
                p.find.changed |= part.filter == Some(Filter::Changed);
                if let Some(filter) = &part.filter {
                    let means = chip(filter, &query[part.range.clone()]);
                    p.find.chips.push((part.range, means.into()))
                }
                if !part.word.is_empty() {
                    p.find.words.push(part.word)
                }
            }
        }
        let best = p.best_by();
        let mut opts = self.settings.get(p.path());
        opts.mode = 1;
        p.take_view(opts, &self.settings.project_list);
        p.columns = 1;
        // Nobody would guess that a change is missing because it is hidden.
        p.hidden = if p.find.hidden || p.find.changed {
            listing::Hidden::All
        } else {
            self.settings.hidden_for(p.opts)
        };
        p.sizes = self.settings.folder_sizes();
        let options = p.opts;
        let hidden = p.hidden;
        let leash = archive::Leash::default();
        let stopped = leash.stop();
        p.leash = Some(leash);
        let among = p
            .find
            .changed
            .then(|| self.projects.index.changed().among());
        let order = p.project_list.sort;
        // Projects are all at hand, and one that is opened should be so at once.
        let pause = if projects.is_some() { 0 } else { 45 };
        let delay = cx.background_executor().timer(Duration::from_millis(pause));
        p.search_task = Some(cx.spawn(async move |this, cx| {
            delay.await;
            // Project results follow the shared index, independent of the folder underneath.
            if projects.is_none() {
                let folder = root.clone();
                let watch = cx
                    .background_executor()
                    .spawn(async move {
                        let watched = archive::around(&folder).unwrap_or(folder);
                        Watch::new(&watched, []).ok()
                    })
                    .await;
                if let Some((watch, stop)) = watch {
                    let known = this.update(cx, |app, _| {
                        let p = app.panes.iter_mut().find(|p| p.ticket == ticket)?;
                        p.watch = Some(stop);
                        Some(())
                    });
                    if !matches!(known, Ok(Some(()))) {
                        return;
                    }
                    let this = this.clone();
                    cx.spawn(async move |cx| attend(this, watch, ticket, cx).await)
                        .detach();
                }
            }
            // Dropping the pane's task cancels its worker and drops Search,
            // which wakes the engine's folder walkers even without a new hit.
            let (tx, rx) = async_channel::bounded(1);
            let _worker = cx.background_executor().spawn(async move {
                if let Some(projects) = projects {
                    let rows = projects.entries(&query, &open, order, &stopped);
                    let index = load::index(&rows);
                    let _ = tx
                        .send(Snapshot {
                            rows: Arc::new(rows),
                            index,
                            done: true,
                        })
                        .await;
                } else {
                    search(root, query, options, best, hidden, among, stopped, tx).await
                }
            });
            while let Ok(Snapshot { rows, index, done }) = rx.recv().await {
                let current = this.update(cx, |app, cx| {
                    let Some(p) = app.panes.iter_mut().find(|p| p.ticket == ticket) else {
                        return false;
                    };
                    p.loading = !done;
                    p.show(rows, &index, cx);
                    p.find.fresh = true;
                    if done && p.find.projects {
                        app.measure_projects(ticket, cx)
                    }
                    let Some(p) = app.panes.iter_mut().find(|p| p.ticket == ticket) else {
                        return false;
                    };
                    // What was chosen or opened meanwhile is not changed.
                    let free = p.cursor.is_none() && p.selected.is_empty();
                    if done
                        && let Some(then) = p.find.waiting.take()
                        && free
                        && app.panel.is_empty()
                        && app.pane().ticket == ticket
                    {
                        app.current().select(0, Modifiers::default());
                        if let Some(cmd) = then {
                            app.soon(cx, move |app, w, cx| {
                                // Only if nothing came between.
                                if app.pane().ticket == ticket
                                    && app.panel.is_empty()
                                    && app.enabled(cmd)
                                {
                                    app.run(cmd, w, cx)
                                }
                            })
                        }
                    }
                    cx.notify();
                    true
                });
                if done || !current.unwrap_or(false) {
                    break;
                }
            }
        }));
        cx.notify();
    }
    /// Finish dates and sizes for the checkouts in this view.
    fn measure_projects(&mut self, ticket: u64, cx: &mut Cx) {
        let projects = self.projects.index.clone();
        let Some(p) = self.panes.iter_mut().find(|p| p.ticket == ticket) else {
            return;
        };
        let dirs = projects.unmeasured(&p.rows);
        // Another pane can finish measuring between building the rows and showing them.
        if dirs.is_empty() && p.rows.iter().all(|row| row.size.is_some() && !row.size_estimated) {
            return;
        }
        let local_only = p.sizes != settings::FolderSizes::Exact;
        p.size_task = Some(cx.spawn(async move |this, cx| {
            let index = projects.clone();
            let job = found_core::job::Job::start(move |job| index.measure(&dirs, local_only, job));
            let (notifier, news) = operations::notifier();
            job.set_notifier(notifier);
            let mut any = false;
            while news.recv().await.is_ok() {
                let done = job.0.is_finished();
                let current = this.update(cx, |app, cx| {
                    let i = app.panes.iter().position(|p| p.ticket == ticket)?;
                    let p = &mut app.panes[i];
                    let rows = projects.measured(&p.rows);
                    let same = |(a, b): (&Entry, &Entry)| {
                        a.size == b.size && a.size_estimated == b.size_estimated && a.modified == b.modified
                    };
                    if !rows.iter().zip(p.rows.iter()).all(same) {
                        any = true;
                        let index = load::index(&rows);
                        p.show(Arc::new(rows), &index, cx);
                        cx.notify()
                    }
                    Some((i, p.project_list.sort.is_some_and(|(field, _)| matches!(field, 1 | 3))))
                });
                let Ok(Some((i, resort))) = current else {
                    return;
                };
                if done {
                    // Once more in their order, now that all are known.
                    if any && resort {
                        this.update(cx, |app, cx| app.refresh_search(i, cx)).ok();
                    }
                    return;
                }
                cx.background_executor().timer(Duration::from_millis(150)).await
            }
        }));
    }
    /// Another view or order of a folder whose rows are all here.
    pub fn rearrange(&mut self, i: usize, options: settings::Options, cx: &mut Cx) {
        let p = &mut self.panes[i];
        let reordered = p.opts.by() != options.by();
        let was = std::mem::replace(&mut p.opts, options).mode;
        if was != options.mode {
            p.after_watch = None;
            p.reveal = reordered;
            if let Some(j) = p.cursor {
                p.scroll.scroll_to_item(j, ScrollStrategy::Nearest)
            }
        }
        if reordered {
            self.resort(i, options, cx)
        }
        self.follow_in(i, cx)
    }
    /// Another order needs no other search, nor another reading of the folder.
    pub fn resort(&mut self, i: usize, options: settings::Options, cx: &mut Cx) {
        let p = &self.panes[i];
        // Worktrees stay with their project in every order.
        if p.loading || p.find.projects {
            return if !p.searching() {
                self.load(i, cx)
            } else {
                self.refresh_search(i, cx)
            };
        }
        let (root, best) = (p.search_root(), p.best_by());
        let (from, ticket) = (p.rows.clone(), p.ticket);
        let rows = from.clone();
        let task = cx.background_executor().spawn(async move {
            let mut rows = (*rows).clone();
            arrange(&mut rows, options, &root, &best);
            let index = load::index(&rows);
            (Arc::new(rows), index)
        });
        cx.spawn(async move |this, cx| {
            let (rows, index) = task.await;
            this.update(cx, |app, cx| {
                let Some(i) = app.panes.iter().position(|p| p.ticket == ticket) else {
                    return;
                };
                let p = &mut app.panes[i];
                if p.opts.by() != options.by() {
                    // Yet another order was asked for meanwhile.
                    return;
                }
                if !Arc::ptr_eq(&p.rows, &from) {
                    // Files came or went while these were put in order.
                    return app.resort(i, options, cx);
                }
                p.show(rows, &index, cx);
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    pub fn begin_search_edit(&mut self) {
        self.edit.search_home = self.pane().find.home;
    }

    pub fn search_label(&self) -> String {
        let p = self.pane();
        if p.find.projects {
            tr("Search projects…")
        } else if p.find.home || (!p.searching() && self.panel == "Find" && self.edit.search_home) {
            tr("Search Home")
        } else {
            tr("Search this folder")
        }
    }

    /// A filter belongs to Projects. Clearing it should leave the list open.
    pub fn clear_project_filter(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        self.activate(i, cx);
        self.retype(String::new(), w, cx);
        if self.panel != "Find" {
            self.run("Find", w, cx);
        }
    }

    /// Where the words to look for go: a field, or a button if it is too
    /// narrow for one, which then opens the strip below the toolbar.
    pub fn search_field(&self, width: f32, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let p = self.pane();
        let typing = self.panel == "Find";
        let label = self.search_label();
        let hover = t.hover;
        let filtered = p.find.projects && !p.query.is_empty();
        let clear = tr(match (p.find.projects, filtered) {
            (_, true) => "Clear Project Filters",
            (true, false) => "Close Projects",
            _ => "End Search",
        });
        theme::tool_field(row())
            .id("find")
            .role(Role::SearchInput)
            .aria_label(label.clone())
            .w(px(width))
            .h(px(t.tool_height()))
            .flex_shrink_0()
            .px(px(if t.tools == theme::ToolStyle::Tray {
                11.
            } else {
                8.
            }))
            .gap(px(7.))
            .when(typing, |d| d.border_color(t.accent))
            .cursor_text()
            .tooltip(tip(self.tool_hint("Find", label.clone())))
            .child(symbol("magnifyingglass", 13., t.soft))
            .child(if typing {
                div().flex_1().min_w_0().child(self.input.clone())
            } else {
                let (text, ink) = if p.query.is_empty() {
                    (label, t.soft)
                } else {
                    (p.query.clone(), t.ink)
                };
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ink)
                    .child(text)
            })
            .when(p.searching(), |d| {
                d.child(
                    row()
                        .id("end-search")
                        .role(Role::Button)
                        .aria_label(clear.clone())
                        .tooltip(tip(clear))
                        .size(px(22.))
                        .mr(px(-4.))
                        .flex_shrink_0()
                        .rounded_full()
                        .justify_center()
                        .hover(move |s| s.bg(hover))
                        .cursor_default()
                        .child(symbol("xmark.circle.fill", 13., t.soft))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            if filtered {
                                app.clear_project_filter(app.active, w, cx)
                            } else {
                                app.dismiss(w, cx);
                                app.end_search(cx)
                            }
                        })),
                )
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|app, _, w, cx| {
                if app.panel != "Find" {
                    app.run("Find", w, cx)
                }
            }))
    }
    pub fn search_strip(&self, cx: &mut Cx) -> Div {
        row()
            .h(px(38.))
            .flex_shrink_0()
            .justify_end()
            .px(px(10.))
            .child(
                self.search_field(320., cx)
                    .h(px(28.))
                    .min_w_0()
                    .flex_shrink(1.),
            )
    }
    pub fn search_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        if self.panel == "Command Palette" {
            return self.palette_key(k, w, cx);
        }
        if !self.pane().find.projects && self.tips_key(k, cx) {
            return;
        }
        if !k.modifiers.modified() && self.choosing_filter(self.active) {
            let find = &mut self.panes[self.active].find;
            let count = find.choices.len();
            match k.key.as_str() {
                "down" => find.choice = (find.choice + 1) % count,
                "up" => find.choice = (find.choice + count - 1) % count,
                "enter" | "tab" => {
                    let value = &find.choices[find.choice];
                    let text = suggested(&self.input.read(cx).content, value);
                    return self.retype(text, w, cx);
                }
                _ => {}
            }
            if matches!(k.key.as_str(), "down" | "up") {
                return cx.notify();
            }
        }
        match k.key.as_str() {
            "escape" => {
                self.dismiss(w, cx);
                self.end_search(cx)
            }
            "enter" if self.pane().find.projects && !k.modifiers.modified() => {
                let p = self.current();
                if p.awaits() {
                    p.find.waiting = Some(Some("Open"));
                    return self.dismiss(w, cx);
                }
                if let Some(row) = p.rows.get(p.cursor.unwrap_or(0)) {
                    let path = row.path.clone();
                    self.dismiss(w, cx);
                    self.go(path, cx)
                }
            }
            "enter" if k.modifiers.platform => {
                const SHOW: &str = "Show in Its Folder";
                let p = self.current();
                if p.awaits() {
                    p.find.waiting = Some(Some(SHOW));
                    return self.dismiss(w, cx);
                }
                if p.cursor.is_none() {
                    p.select(0, Modifiers::default())
                }
                if self.enabled(SHOW) {
                    self.dismiss(w, cx);
                    self.run(SHOW, w, cx)
                }
            }
            "tab" if self.pane().find.projects => self.enter_results(w, cx),
            "tab" if !k.modifiers.modified() => {
                let text = self.input.read(cx).content.to_string();
                let last = text.rsplit(char::is_whitespace).next().unwrap_or("");
                let begun = |s: &&String| last.len() > 1 && fold(s).starts_with(&fold(last));
                match suggestions(&text, self.in_repo()).iter().find(begun) {
                    Some(pick) => self.retype(suggested(&text, pick), w, cx),
                    None => self.enter_results(w, cx),
                }
            }
            // Nothing here: it may be somewhere else.
            "enter" if !k.modifiers.modified() && self.can_widen() => {
                self.search_command("Search Home Folder", cx);
            }
            "enter" | "down" if !k.modifiers.modified() => self.enter_results(w, cx),
            _ => {}
        }
    }
    /// On to the results, beginning with the first.
    fn enter_results(&mut self, w: &mut Window, cx: &mut Cx) {
        let p = self.current();
        if p.awaits() {
            p.find.waiting = Some(None)
        } else if p.cursor.is_none() {
            p.select(0, Modifiers::default())
        }
        self.dismiss(w, cx)
    }
    /// With the results in front Return opens, and the arrows lead back to
    /// the field above the first of them.
    pub fn result_key(&self, k: &Keystroke) -> Option<&'static str> {
        let p = self.pane();
        if !p.searching() {
            return None;
        }
        match k.key.as_str() {
            "enter" if k.modifiers.platform => Some("Show in Its Folder"),
            "enter" if !k.modifiers.modified() => Some("Open"),
            "up" if !k.modifiers.modified() && p.cursor.is_none_or(|j| j == 0) => Some("Find"),
            _ => None,
        }
    }
    fn can_widen(&self) -> bool {
        let p = self.pane();
        let nothing = p.searching() && p.rows.is_empty() && !p.loading;
        nothing && !p.find.projects && !p.find.home && self.has_wider(self.active)
    }
    /// Whether the home folder is more than what is searched anyway.
    fn has_wider(&self, i: usize) -> bool {
        !home().starts_with(self.panes[i].path())
    }
    /// What the strip and the empty list offer. Says whether it was one of those.
    pub fn search_command(&mut self, cmd: &str, cx: &mut Cx) -> bool {
        let scope = matches!(cmd, "Search Home Folder" | "Search Only Here");
        if scope && self.panel == "Find" {
            self.edit.search_home = cmd == "Search Home Folder";
            let label = if self.edit.search_home {
                "Search Home"
            } else {
                "Search this folder"
            };
            self.input.update(cx, |input, _| input.hint(tr(label)));
            cx.notify();
        }
        let p = &mut self.panes[self.active];
        if !p.searching() {
            return scope && self.panel == "Find";
        }
        match cmd {
            _ if scope => {
                let home = cmd == "Search Home Folder";
                if home == p.find.home {
                    return true;
                }
                p.find.home = home;
            }
            "Include Hidden Files" => p.find.hidden = true,
            // The first click on a column asks for its order, not the reverse.
            _ if settings::FIELDS.contains(&cmd) && p.shows_best_first() => {
                p.find.sorted = true;
                if settings::FIELDS[p.opts.sort.0] != cmd {
                    return false;
                }
                let options = p.opts;
                self.resort(self.active, options, cx);
                return true;
            }
            _ => return false,
        }
        p.selected.clear();
        p.cursor = None;
        p.scroll = Default::default();
        browser::replace_rows(p, Arc::default(), cx);
        self.refresh_search(self.active, cx);
        true
    }
    /// The name of a result with what was looked for standing out, or nothing
    /// if this pane shows no results.
    pub fn found_title(
        &self,
        i: usize,
        e: &Entry,
        nested: bool,
        chosen: bool,
    ) -> Option<StyledText> {
        let words = &self.panes[i].find.words;
        let text = if self.panes[i].find.projects {
            self.projects.index.project_title(&e.path, nested)?
        } else if words.is_empty() {
            return None;
        } else {
            self.shown_name(e)
        };
        let t = look();
        let style = t.found(chosen);
        let marks = fuzzy::occurrences(&text, words);
        Some(StyledText::new(text).with_highlights(marks.into_iter().map(|r| (r, style))))
    }
    /// A partial filter is a choice, not a failed search. A real filename wins.
    pub fn choosing_filter(&self, i: usize) -> bool {
        let p = &self.panes[i];
        self.active == i
            && self.panel == "Find"
            && !p.find.choices.is_empty()
            && (p.rows.is_empty() || p.awaits())
    }
    pub fn filter_choices(&self, i: usize, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let f = &self.panes[i].find;
        let bar = self.search_bar(i, w, cx);
        let choices = f.choices.iter().enumerate().map(|(n, value)| {
            let label = value.rsplit(':').next().unwrap_or(value).to_owned();
            let pick = value.clone();
            let on = n == f.choice;
            let hover = t.hover;
            row()
                .id(("filter-choice", n))
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .aria_label(trf("Add filter %@", &[value]))
                .h(px(24.))
                .px(px(10.))
                .rounded(theme::round(5.))
                .text_color(if on { t.chosen } else { t.ink })
                .when(on, |d| d.bg(t.selection))
                .when(!on, |d| d.hover(move |s| s.bg(hover)))
                .child(label)
                .on_click(cx.listener(move |app, _, w, cx| {
                    let text = suggested(&app.input.read(cx).content, &pick);
                    app.retype(text, w, cx)
                }))
        });
        col().size_full().children(bar).child(
            col()
                .id("filter-choices")
                .role(Role::ListBox)
                .aria_label(tr("Filter By"))
                .p(px(6.))
                .text_size(px(13.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(choices),
        )
    }
    /// Above the results: the filters as they were understood, more of them to
    /// add while typing, and how far the search goes.
    pub fn search_bar(&self, i: usize, w: &Window, cx: &mut Cx) -> Option<Stateful<Div>> {
        let p = &self.panes[i];
        let typing = self.active == i && self.panel == "Find";
        if !p.searching() && !typing {
            return None;
        }
        let t = look();
        let bar = row()
            .id(("search-bar", i))
            .h(px(32.))
            .flex_shrink_0()
            .w_full()
            .px(px(10.))
            .gap(px(8.))
            .border_b_1()
            .border_color(t.divider)
            .font_family(t.theme.details)
            .text_size(px(11.))
            // The field keeps the keyboard.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(typing && !p.find.projects, |bar| {
                bar.child(self.tips_button(cx))
            });
        if p.find.projects {
            return Some(self.projects_bar(bar, i, w, cx));
        }
        if typing && self.edit.search_tips.is_some() {
            return Some(
                bar.child(div().flex_1().truncate().child(tr("Search Tips")))
                    .when(p.room() >= 320., |bar| {
                        bar.child(key_hint("↑↓", tr("Scroll")))
                    }),
            );
        }
        let text = if typing {
            self.input.read(cx).content.to_string()
        } else {
            String::new()
        };
        let choosing = self.choosing_filter(i);
        let more = if typing && !choosing {
            suggestions(&text, self.in_repo())
        } else {
            vec![]
        };
        let small = || {
            row()
                .h(px(20.))
                .px(px(8.))
                .gap(px(4.))
                .flex_shrink_0()
                .rounded(theme::pill())
                .whitespace_nowrap()
        };
        let (hover, pressed) = (t.hover, t.pressed);
        let chips = p.find.chips.iter().enumerate().map(|(n, (range, means))| {
            let range = range.clone();
            let label = trf("Remove filter %@", &[means]);
            small()
                .id(("filter", n))
                .role(Role::Button)
                .aria_label(label.clone())
                .tooltip(tip(label))
                .bg(t.button)
                .text_color(t.ink)
                .child(means.clone())
                .child(symbol("xmark", 7.5, t.soft))
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.activate(i, cx);
                    let query = &app.pane().query;
                    if let Some(text) = without_filter(query, range.clone()) {
                        app.retype(text, w, cx)
                    }
                }))
                .hover(move |s| s.bg(pressed))
        });
        // Always offer the whole set, even if the first suggestion won't fit.
        let filters = (!more.is_empty() && p.room() >= 212.).then(|| {
            let title = tr("Add Filter");
            small()
                .id(("search-filters", i))
                .role(Role::Button)
                .aria_label(title.clone())
                .tooltip(tip(title.clone()))
                .bg(t.button)
                .hover(move |s| s.bg(pressed))
                .child(symbol("line.3.horizontal.decrease.circle", 12., t.ink))
                .when(p.room() >= 470., |d| d.child(title))
                .child(symbol("chevron.down", 8., t.soft))
                .on_click(cx.listener(|app, _, w, cx| {
                    let text = app.input.read(cx).content.to_string();
                    let mut choices = context::Choices::default();
                    for pick in suggestions(&text, app.in_repo()) {
                        choices.add(suggestion_label(&pick), move |app, w, cx| {
                            if app.panel == "Find" {
                                let text = app.input.read(cx).content.to_string();
                                app.retype(suggested(&text, &pick), w, cx);
                            }
                        });
                    }
                    choices.open(w, cx);
                }))
        });
        // In a narrow pane the menu is enough. Leave the scope visible.
        let inline = if p.room() >= 410. { 3 } else { 0 };
        let more = more.into_iter().take(inline).enumerate().map(|(n, pick)| {
            let label = suggestion_label(&pick);
            let help = trf("Add filter %@", &[&pick]);
            small()
                .id(("suggested-filter", n))
                .role(Role::Button)
                .aria_label(label.clone())
                .tooltip(tip(help))
                .border_1()
                .border_color(t.line)
                .text_color(t.soft)
                .hover(move |s| s.bg(hover))
                .when(pick.ends_with(':'), |d| d.child(symbol("plus", 8., t.soft)))
                .child(label)
                .on_click(cx.listener(move |app, _, w, cx| {
                    let text = app.input.read(cx).content.to_string();
                    app.retype(suggested(&text, &pick), w, cx)
                }))
        });
        // Return in the field selects a result. Only in the list does it open it.
        let results = self.active == i
            && (typing || self.panel.is_empty())
            && !p.rows.is_empty()
            && p.find.fresh
            && !choosing;
        // The first hint must fit even beside a long folder name.
        let reveal = results && p.width >= if self.has_wider(i) { 410. } else { 210. };
        let hint = |key, label| {
            key_hint(key, tr(label))
                .h(px(20.))
                .px(px(4.))
                .whitespace_nowrap()
        };
        let hints = [
            choosing.then(|| hint("↑↓", "Choose")),
            choosing.then(|| hint("↩", "Apply")),
            reveal.then(|| hint("⌘↩", "Show in Its Folder")),
            (results && !typing && p.cursor.is_some()).then(|| hint("↩", "Open")),
        ];
        let busy = (!choosing && p.loading && p.searching() && p.width >= 520.).then(|| {
            // Most searches are over before anyone could read this.
            div()
                .flex_shrink_0()
                .text_color(t.soft)
                .child(tr("Searching…"))
                .with_animation(
                    ("busy", p.ticket),
                    Animation::new(Duration::from_millis(300)),
                    |d, part| d.when(part < 1., |d| d.invisible()),
                )
        });
        let scopes = self.has_wider(i).then(|| {
            let here = paths::shown(p.path());
            let limit = (p.room() - 266.).clamp(32., 140.);
            let home = if p.searching() {
                p.find.home
            } else {
                self.edit.search_home
            };
            let all = [
                (here, "Search Only Here", !home),
                (tr("Home"), "Search Home Folder", home),
            ];
            row()
                .flex_shrink_0()
                .id("scopes")
                .role(Role::RadioGroup)
                .aria_label(tr("Where to search"))
                .when(p.room() >= 520., |d| {
                    d.child(div().mr(px(6.)).text_color(t.soft).child(tr("Search in")))
                })
                .children(all.into_iter().map(|(name, cmd, on)| {
                    small()
                        .id(cmd)
                        .role(Role::RadioButton)
                        .aria_label(name.clone())
                        .aria_selected(on)
                        .tooltip(tip(name.clone()))
                        .text_color(if on { t.on_accent } else { t.ink })
                        .when(on, |d| d.bg(t.accent_fill))
                        .when(!on, |d| d.hover(move |s| s.bg(hover)))
                        .child(div().max_w(px(limit)).truncate().child(name))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.activate(i, cx);
                            app.search_command(cmd, cx);
                        }))
                }))
        });
        Some(
            bar.children(filters)
                .child(
                    row()
                        .flex_1()
                        .min_w_0()
                        // Only whole suggestions fit on the first line.
                        .h(px(20.))
                        .flex_wrap()
                        .gap(px(5.))
                        .overflow_hidden()
                        .children(chips)
                        .children(hints.into_iter().flatten())
                        .children(more),
                )
                .children(busy)
                .children(scopes),
        )
    }
    /// In place of results when there are none, with what else could be tried.
    pub fn nothing_found(&self, i: usize, cx: &mut Cx) -> Div {
        let t = look();
        let p = &self.panes[i];
        if p.find.projects {
            return self.no_projects(i, cx);
        }
        if p.find.unasked {
            return col()
                .size_full()
                .items_center()
                .justify_center()
                .px(px(24.))
                .text_center()
                .text_size(px(13.))
                .text_color(t.soft)
                .child(tr("Type what the files should contain"));
        }
        let place = if p.find.home {
            tr("Home")
        } else {
            paths::shown(p.path())
        };
        let hidden = p.hidden != listing::Hidden::All;
        let detail = if hidden {
            trf(
                "Looked in “%@” and everything inside it, except hidden files.",
                &[&place],
            )
        } else {
            trf("Looked in “%@” and everything inside it.", &[&place])
        };
        let wider = !p.find.home && self.has_wider(i);
        let compact = p.room() < 470.;
        let notice = col()
            .min_h(relative(1.))
            .py(px(8.))
            .items_center()
            .justify_center()
            .gap(px(if compact { 4. } else { 8. }))
            .px(px(if compact { 8. } else { 24. }))
            .text_center()
            .when(!compact, |d| {
                d.child(symbol("magnifyingglass", 34., t.faint))
            })
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(px(if compact { 13. } else { 15. }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.ink)
                    .child(trf("No results for “%@”", &[&p.query])),
            )
            .child(
                div()
                    .w_full()
                    .max_w(px(360.))
                    .line_clamp(3)
                    .text_size(px(12.))
                    .text_color(t.soft)
                    .child(detail),
            )
            .child(
                row()
                    .mt(px(6.))
                    .gap(px(8.))
                    .flex_wrap()
                    .justify_center()
                    .when(wider, |d| {
                        let title = tr(if compact {
                            "Search Home"
                        } else {
                            "Search Home Folder"
                        });
                        d.child(main_button(title, "Search Home Folder", cx))
                    })
                    .when(hidden, |d| {
                        let title = tr(if compact {
                            "Include Hidden"
                        } else {
                            "Include Hidden Files"
                        });
                        d.child(button(title, "Include Hidden Files", cx))
                    })
                    .when(!hidden && !wider, |d| {
                        d.child(button(tr("Edit Search"), "Find", cx))
                    }),
            );
        div().size_full().child(
            div()
                .id(("no-results", i))
                .size_full()
                .overflow_y_scroll()
                .child(notice),
        )
    }
}
/// While results are on show, what happens in the folder does not start the
/// search over, but files that are gone go, and the folder itself is followed.
async fn attend(this: WeakEntity<Browser>, watch: Watch, ticket: u64, cx: &mut AsyncApp) {
    let mut watch = watch;
    loop {
        let Ok(moved) = watch.wait().recv().await else {
            return;
        };
        cx.background_executor()
            .timer(Duration::from_millis(230))
            .await;
        let state = this.update(cx, |app, cx| {
            let i = app.panes.iter().position(|p| p.ticket == ticket)?;
            let p = &mut app.panes[i];
            if let Some(file) = archive::outermost(&p.search_root()) {
                // Its list is another now, and quickly gone through.
                if let Some(to) = moved.filter(|to| !load::in_trash(to)) {
                    let rest = p.path().strip_prefix(&file).unwrap_or(Path::new(""));
                    p.history.path = to.components().chain(rest.components()).collect();
                    app.persist(cx)
                }
                app.refresh_search(i, cx);
                return None;
            }
            if let Some(path) = moved.filter(|path| !p.find.home && !load::in_trash(path)) {
                p.history.path = path;
                app.persist(cx);
                app.refresh_search(i, cx);
                return None;
            }
            Some((p.search_root(), p.rows.clone()))
        });
        let Ok(Some((root, rows))) = state else {
            return;
        };
        let (left, next) = cx
            .background_executor()
            .spawn(async move {
                let next = Watch::new(&root, []).ok();
                // Avoid cloning thousands of entries when nothing disappeared.
                let alive: Vec<bool> = rows
                    .iter()
                    .map(|e| e.path.symlink_metadata().is_ok())
                    .collect();
                let left = alive.iter().any(|ok| !ok).then(|| {
                    let kept: Vec<_> = rows
                        .iter()
                        .zip(alive)
                        .filter(|&(_, ok)| ok)
                        .map(|(e, _)| e.clone())
                        .collect();
                    let index = load::index(&kept);
                    (Arc::new(kept), index)
                });
                (left, next)
            })
            .await;
        let Some((again, stop)) = next else { return };
        watch = again;
        let known = this.update(cx, |app, cx| {
            let p = app.panes.iter_mut().find(|p| p.ticket == ticket)?;
            p.watch = Some(stop);
            // A search that still runs brings a newer list by itself.
            if let Some((rows, index)) = left.filter(|_| !p.loading) {
                p.show(rows, &index, cx);
                cx.notify()
            }
            Some(())
        });
        if !matches!(known, Ok(Some(()))) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn removing_a_filter_preserves_the_other_terms() {
        let query = r#"text:"a  b"  ext:rs  "un  día""#;
        let part = engine::parts(query)
            .into_iter()
            .find(|p| &query[p.range.clone()] == "ext:rs")
            .unwrap();
        assert_eq!(
            without_filter(query, part.range).unwrap(),
            r#"text:"a  b" "un  día""#
        );
        assert_eq!(without_filter("ext:rs  x", 0..6).unwrap(), "x");
        assert_eq!(without_filter("x   ext:rs", 4..10).unwrap(), "x");
        assert!(without_filter("á", 1..2).is_none());
    }
    #[::core::prelude::v1::test]
    fn every_suggestion_is_a_filter() {
        // As in the Spanish table.
        for text in ["", "kind:", "ext:", "git:", ">", "<"] {
            let all = suggestions(text, true);
            assert!(!all.is_empty(), "{text}");
            for pick in all.iter().filter(|s| !s.ends_with(':')) {
                let parts = engine::parts(pick);
                assert!(parts[0].filter.is_some(), "{pick}");
                assert!(!chip(parts[0].filter.as_ref().unwrap(), pick).is_empty());
            }
        }
        let spanish = [
            "imagen",
            "video",
            "audio",
            "documento",
            "carpeta",
            "comprimido",
            "código",
        ];
        for kind in spanish.map(|k| format!("tipo:{k}")) {
            assert!(engine::parts(&kind)[0].filter.is_some(), "{kind}");
        }
        for word in ["hoy", "semana", "carpeta:src", "texto:src", "git:cambios"] {
            assert!(engine::parts(word)[0].filter.is_some(), "{word}");
        }
    }
    #[::core::prelude::v1::test]
    fn suggestions_go_on_from_what_is_typed() {
        assert_eq!(suggestions("main kind:a", true), ["kind:audio", "kind:archive"]);
        assert_eq!(
            suggestions("ext:rs >10mb", false),
            ["kind:", "text:", "today", "week", "folder:"]
        );
        assert_eq!(suggested("mai TIPO:cod", "tipo:código"), "mai tipo:código ");
        assert_eq!(suggested("main ki", "kind:"), "main kind:");
        assert_eq!(suggested("kind:im", "kind:image"), "kind:image ");
        assert_eq!(suggested("main", "ext:"), "main ext:");
        assert_eq!(suggested("", "today"), "today ");
        assert_eq!(suggested("main ", ">10mb"), "main >10mb ");
        // Trailing empty or whitespace-only quotes must not slice into an earlier UTF-8 token.
        assert_eq!(tail("tipo:cód \"    \""), "");
        assert_eq!(suggested("tipo:cód \"    \"", "tipo:código"), "tipo:cód \"    \" tipo:código ");
        assert_eq!(suggested("kind:i \"\"", "kind:image"), "kind:i \"\" kind:image ");
        assert_eq!(tail("text:\"use kind:"), "");
        assert_eq!(tail("\"use kind:"), "");
        assert_eq!(tail("text:\"use kind:\" kind:im"), "kind:im");
    }
}
