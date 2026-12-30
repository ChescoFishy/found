//! What there is to know about the selection, beside the files or as the last
//! of the columns. While it is closed it reads nothing, and what was asked
//! about an earlier selection is given up.
use super::*;
use found_core::{content::Needle, job::Job};
use locale::trf;
use platform::Picture;
use std::cell::Cell;
use theme::look;
use view::*;

mod code;
pub(crate) mod editor;
mod inside;
mod table;
mod text;
pub use editor::{bind as bind_editor, dispatch_edit as dispatch_editor_edit};
use table::Table;
mod diff;
use diff::Tone;
pub(crate) use diff::{Diff, parse_commit};
use projects::changed::Edit;
pub(crate) use text::Text;
pub use text::{Start, is_away, start};

pub(crate) fn read_text_preview(path: &Path) -> Option<Text> {
    text::read(path, &[])
}

/// Which inline text editor slot in the inspector is active.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum EditSlot {
    Main,
    Inside,
    History,
    Changes,
}

/// Holding an arrow key passes over files; only where it rests is read.
const REST: std::time::Duration = std::time::Duration::from_millis(45);
/// The kinds that are listed by name; the others are added up.
const KINDS: usize = 5;

/// Between the edge and what is told.
const SIDE: f32 = 14.;

#[derive(Default)]
pub struct Details {
    /// Which selection, place, and date format this was last compared with, and what it is about.
    stamp: Option<(u64, u64, Place, usize, u64)>,
    subject: u64,
    title: String,
    kind: String,
    size: String,
    /// How large a picture is, or where the contents are.
    note: String,
    /// The first of what is chosen, for their icons.
    entries: Vec<Entry>,
    picture: Option<Picture>,
    text: Option<Arc<Text>>,
    table: Option<Arc<Table>>,
    /// The table of a database someone chose.
    picked: Option<(PathBuf, String)>,
    /// What changed in it since the last commit.
    diff: Option<diff::Diff>,
    /// The line of it to begin with, until it was drawn.
    aim: Cell<Option<usize>>,
    /// What a chosen folder has in it.
    inside: Arc<Vec<Entry>>,
    preview: Option<inside::Preview>,
    preview_height: f32,
    editor: Option<Entity<editor::TextEditor>>,
    editor_sub: Option<Subscription>,
    saving: bool,
    /// Nothing more is coming that could take the place of the icon.
    settled: bool,
    scroll: UniformListScrollHandle,
    path: Option<PathBuf>,
    tags: Vec<String>,
    facts: Vec<(&'static str, String)>,
    kinds: Vec<(SharedString, usize)>,
    /// Dropping these ends the measuring and the reading.
    measuring: Option<Job>,
    reading: Option<Task<()>>,
}
/// Where the details are shown.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Panel,
    Column,
}
/// Read once per selection, away from the main thread.
#[derive(Default)]
struct Read {
    text: Option<Text>,
    table: Option<Table>,
    diff: Option<diff::Diff>,
    inside: Vec<Entry>,
    note: String,
    /// Reading it now would fetch it from elsewhere.
    away: bool,
    /// Where a picture of it can be made from, if that is not where it is.
    file: Option<PathBuf>,
    tags: Vec<String>,
    facts: Vec<(&'static str, String)>,
}
#[allow(clippy::too_many_arguments)]
fn read(
    path: &Path,
    folder: bool,
    hidden: listing::Hidden,
    order: Order,
    wanted: &[Needle],
    picked: Option<&str>,
    stop: &archive::Stop,
    edit: Option<Edit>,
) -> Read {
    let mut out = Read::default();
    let packed = archive::is_within(path);
    if !packed {
        out.tags = platform::tags::read(path).unwrap_or_default()
    }
    if folder || archive::is_file(path) {
        match archive::peek(path, hidden, order, stop) {
            Ok(inside) => {
                let folders = inside.iter().filter(|e| e.is_folder()).count();
                let sorts = sorts(folders, inside.len() - folders);
                out.facts.push(("Contents", sorts));
                out.inside = inside;
                let facts = archive::facts(path, stop).unwrap_or_default();
                if facts.cut {
                    out.note = tr("Incomplete")
                }
                if facts.left > 0 {
                    out.facts.push(("Left Out", locale::count(facts.left)))
                }
            }
            Err(e) if !folder => {
                let code = archive::error_code(&e);
                out.away = code == archive::Trouble::Away.code();
                out.note = operations::explain(code)
            }
            Err(_) => {}
        }
    } else if packed {
        if is_small_picture(path) {
            let (mut files, failed) = archive::bring_out(vec![path.to_owned()], PICTURE, stop);
            out.file = files.pop();
            if let Some([wide, high]) = out.file.as_deref().and_then(platform::dimensions) {
                out.note = format!("{wide} × {high}")
            } else if out.file.is_none()
                && let Some((_, why)) = failed.into_iter().next()
                && why != archive::Trouble::TooLarge.words()
            {
                out.note = why;
            }
        } else {
            let table_read = if wanted.is_empty() {
                table::read_or_bytes(path, picked, stop)
            } else {
                table::Read::None
            };
            match table_read {
                table::Read::Table(t) => out.table = Some(t),
                table::Read::Bytes(bytes, cut) => {
                    out.text = text::from_bytes(&bytes, cut, path, wanted)
                }
                table::Read::Error(e) => out.note = operations::explain(archive::error_code(&e)),
                table::Read::None => match text::read_packed(path, wanted, stop) {
                    Ok(text) => out.text = text,
                    Err(e) => out.note = operations::explain(archive::error_code(&e)),
                },
            }
        }
    } else {
        out.away = text::is_away(path);
        if out.away {
            out.note = tr("In iCloud")
        } else {
            out.diff = edit
                .and_then(|edit| edit.read_with_stop(stop))
                .and_then(|raw| diff::parse_diff(&raw, &name(path).to_lowercase()));
            let table_read = if wanted.is_empty() {
                table::read_or_bytes(path, picked, stop)
            } else {
                table::Read::None
            };
            match table_read {
                table::Read::Table(t) => out.table = Some(t),
                table::Read::Bytes(bytes, cut) => {
                    out.text = text::from_bytes(&bytes, cut, path, wanted)
                }
                table::Read::Error(_) | table::Read::None => out.text = text::read(path, wanted),
            }
            if out.table.is_none()
                && out.text.is_none()
                && let Some([wide, high]) = platform::dimensions(path)
            {
                out.note = format!("{wide} × {high}")
            }
        }
    }
    if packed {
        let facts = archive::facts(path, stop).unwrap_or_default();
        out.facts
            .extend(facts.original.map(|original| ("Original", original)));
        out.facts
            .extend(facts.mode.map(|mode| ("Permissions", letters(mode))));
        return out;
    }
    if let Ok(original) = path.read_link() {
        out.facts.push(("Original", original.display().to_string()))
    }
    if let Ok(m) = path.symlink_metadata() {
        use std::os::unix::fs::MetadataExt;
        let owner = platform::owner(m.uid());
        out.facts
            .push(("Permissions", format!("{owner} · {}", letters(m.mode()))))
    }
    out
}
/// How large a picture in an archive may be to be taken out only to show it.
const PICTURE: u64 = 24 << 20;
fn is_small_picture(path: &Path) -> bool {
    const KINDS: [&str; 13] = [
        "png", "jpg", "jpeg", "gif", "webp", "heic", "avif", "tif", "tiff", "bmp", "ico", "icns",
        "svg",
    ];
    let name = name(path);
    let end = platform::extension(&name);
    KINDS.iter().any(|kind| end.eq_ignore_ascii_case(kind))
}
/// 0o755 is "rwxr-xr-x".
fn letters(mode: u32) -> String {
    "rwxrwxrwx"
        .chars()
        .enumerate()
        .map(|(i, c)| if mode & (256 >> i) != 0 { c } else { '-' })
        .collect()
}
/// "2 folders, 1 file", leaving out what there is none of.
fn sorts(folders: usize, files: usize) -> String {
    let folders = match folders {
        0 => None,
        1 => Some(tr("1 folder")),
        n => Some(trf("%d folders", &[&n])),
    };
    let files = match files {
        0 if folders.is_some() => None,
        1 => Some(tr("1 file")),
        n => Some(trf("%d files", &[&n])),
    };
    let both: Vec<_> = folders.into_iter().chain(files).collect();
    both.join(", ")
}
/// How many there are of each kind, the most frequent first. What does not get
/// a line of its own is added up in the last one.
fn by_kind(kinds: impl Iterator<Item = Arc<str>>, most: usize) -> Vec<(SharedString, usize)> {
    let mut all: HashMap<Arc<str>, usize> = HashMap::new();
    for kind in kinds {
        *all.entry(kind).or_default() += 1
    }
    let mut all: Vec<_> = all.into_iter().collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let rest = if all.len() > most {
        all.split_off(most - 1)
    } else {
        vec![]
    };
    let mut lines: Vec<_> = all.into_iter().map(|(k, n)| (k.into(), n)).collect();
    if !rest.is_empty() {
        let n = rest.iter().map(|(_, n)| n).sum();
        lines.push((tr("Other").into(), n))
    }
    lines
}
/// Tells one selection from another, and a file from its next version.
fn subject(p: &Pane, chosen: &[&Entry], git: &projects::Index) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (chosen.len(), p.hidden.shows(b".", true), &p.find.texts).hash(&mut h);
    for e in chosen {
        (e.path.as_os_str().as_encoded_bytes(), e.changed).hash(&mut h)
    }
    match chosen {
        [] => (p.path(), !p.searching()).hash(&mut h),
        // Git can hear of a change after the file was read.
        [e] => git.code(&e.path).hash(&mut h),
        _ => {}
    }
    h.finish()
}
impl Browser {
    /// Cancel any in-flight jobs and clear stale details when hidden.
    pub fn clear_inspector(&mut self, i: usize, cx: &mut Cx) {
        self.projects.maps[i].clear_history_editor();
        self.projects.maps[i].clear_changes_editor();
        self.stop_map(i);
        if self.details[i].stamp.is_some()
            || self.details[i].measuring.is_some()
            || self.details[i].reading.is_some()
        {
            self.restore_history(i);
            self.restore_changes(i);
            self.details[i].discard_preview(cx);
            let mut old = std::mem::take(&mut self.details[i]);
            if let Some(job) = old.measuring.take() {
                job.0
                    .cancelled
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some(gone) = old.picture {
                cx.defer(move |cx| cx.drop_image(gone.image, None));
            }
        }
    }
    /// Called while drawing, for each pane whose details are on show.
    pub fn inspect(&mut self, i: usize, place: Place, cx: &mut Cx) {
        let p = &self.panes[i];
        let dates = self.settings.dates;
        let stamp = Some((
            p.selected.revision,
            p.revision,
            place,
            dates,
            self.projects.index.version,
        ));
        let known = self.details[i].stamp;
        if known == stamp {
            return;
        }
        let chosen: Vec<_> = p.chosen().collect();
        let subject = subject(p, &chosen, &self.projects.index);
        // The sizes of folders coming in renew the rows, but not the files.
        if known.is_some_and(|(_, _, at, d, _)| at == place && d == dates)
            && self.details[i].subject == subject
        {
            self.details[i].stamp = stamp;
            return;
        }
        let mut d = Details {
            stamp,
            subject,
            entries: chosen.iter().take(3).map(|e| (*e).clone()).collect(),
            ..Default::default()
        };
        // What is in an archive was added up with its list.
        let apart = |e: &&&Entry| e.is_dir && !archive::is_inside(&e.path);
        let files: u64 = chosen
            .iter()
            .filter(|e| !apart(e))
            .filter_map(|e| e.size)
            .sum();
        let dirs: Vec<_> = chosen
            .iter()
            .filter(|e| apart(e) && !e.is_symlink)
            .map(|e| e.path.clone())
            .collect();
        let date = |ms| platform::date(ms, dates).to_string();
        // Without a selection it is about the folder on show.
        let here = chosen.is_empty() && !p.searching() && p.error.is_none();
        let here = here.then(|| p.path().to_owned());
        let mut folder = here.is_some();
        match chosen[..] {
            [] => {
                if let Some(path) = &here {
                    d.title = name(path);
                    d.kind = tr(if archive::is_file(path) {
                        "Archive"
                    } else {
                        "Folder"
                    });
                    let folders = p.rows.iter().filter(|e| e.is_folder()).count();
                    let within = path.parent().map(paths::short).unwrap_or_default();
                    d.facts = vec![("Location", within)];
                    if !p.loading {
                        d.facts
                            .push(("Contents", sorts(folders, p.rows.len() - folders)))
                    }
                    d.kinds = by_kind(p.rows.iter().map(platform::kind), KINDS);
                }
            }
            [e] => {
                folder = e.is_folder();
                d.title = name(&e.path);
                d.kind = platform::kind(e).to_string();
                let within = e.path.parent().unwrap_or(Path::new("/"));
                d.facts = vec![
                    ("Location", paths::short(within)),
                    ("Modified", date(e.modified)),
                    ("Created", date(e.created)),
                    ("Last Opened", date(e.accessed)),
                ];
                if archive::is_inside(&e.path) {
                    // It has never been anywhere else.
                    d.facts
                        .retain(|(fact, _)| !matches!(*fact, "Created" | "Last Opened"))
                }
                if e.opens > 0 {
                    d.facts.push(("Times Opened", e.opens.to_string()));
                }
            }
            _ => {
                let folders = chosen.iter().filter(|e| e.is_folder()).count();
                d.title = locale::count(chosen.len());
                d.kind = sorts(folders, chosen.len() - folders);
                let within = chosen[0].path.parent();
                if chosen.iter().all(|e| e.path.parent() == within)
                    && let Some(within) = within
                {
                    d.facts.push(("Location", paths::short(within)))
                }
                let times = chosen.iter().map(|e| e.modified);
                if let (Some(old), Some(new)) = (times.clone().min(), times.max()) {
                    d.facts.push(("Newest", date(new)));
                    d.facts.push(("Oldest", date(old)))
                }
                d.kinds = by_kind(chosen.iter().map(|e| platform::kind(e)), KINDS)
            }
        }
        d.path = match chosen[..] {
            [e] => Some(e.path.clone()),
            [] => here.clone(),
            _ => None,
        };
        let (hidden, order) = (p.hidden, p.opts.order());
        let wanted = p.find.texts.clone();
        let edit = match chosen[..] {
            [e] if !e.is_folder() && wanted.is_empty() => self.projects.index.edit(&e.path),
            _ => None,
        };
        let one = (chosen.len() == 1).then(|| chosen[0].path.clone());
        let mut old = std::mem::take(&mut self.details[i]);
        if let Some(job) = old.measuring.take() {
            job.0
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed)
        }
        // Another version of the same: keep what is shown until it is replaced.
        if old.path == d.path && old.entries.len() == d.entries.len() {
            (d.picture, d.text) = (old.picture.take(), old.text.take());
            d.preview = old.preview.take();
            d.editor = old.editor.take();
            d.editor_sub = old.editor_sub.take();
            d.saving = old.saving;
            d.table = old.table;
            d.diff = old.diff.take();
            (d.tags, d.inside) = (old.tags, old.inside);
            (d.note, d.scroll) = (old.note, old.scroll);
            d.settled = old.settled
        } else {
            old.discard_preview(cx);
        }
        d.picked = old.picked;
        if let Some(gone) = old.picture {
            cx.defer(move |cx| cx.drop_image(gone.image, None))
        }
        if dirs.is_empty() {
            if !chosen.is_empty() {
                d.size = platform::bytes(Some(files)).to_string()
            }
        } else if place == Place::Panel {
            d.size = tr("Calculating…");
            d.measuring = Some(self.measure(i, subject, dirs, files, cx))
        }
        let Some(path) = one else {
            d.settled = true;
            self.details[i] = d;
            return;
        };
        let picked = d.picked.as_ref().filter(|(of, _)| *of == path);
        let picked = picked.map(|(_, table)| table.clone());
        let leash = archive::Leash::default();
        d.reading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            // It goes with this task, and the reading in an archive with it.
            let stop = leash.stop();
            let from = path.clone();
            let found = cx
                .background_executor()
                .spawn(async move {
                    let picked = picked.as_deref();
                    read(&from, folder, hidden, order, &wanted, picked, &stop, edit)
                })
                .await;
            let told = found.text.is_some() || found.table.is_some() || !found.inside.is_empty();
            let packed = archive::is_inside(&path) && found.file.is_none();
            let done = folder || found.away || told || packed;
            let path = found.file.unwrap_or(path);
            let still_current = this
                .update(cx, |app, cx| {
                    let Some(d) = app.about(i, subject, place) else {
                        return false;
                    };
                    if let Some(text) = found.text {
                        d.aim.set(text.hit());
                        d.text = Some(Arc::new(text));
                        d.picture = None
                    } else {
                        d.text = None
                    }
                    d.table = found.table.map(Arc::new);
                    if d.table.is_some() { d.picture = None; }
                    d.diff = found.diff;
                    d.inside = Arc::new(found.inside);
                    d.check_preview(cx);
                    d.note = found.note;
                    d.tags = found.tags;
                    d.facts.extend(found.facts);
                    d.settled |= done;
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if done || !still_current {
                return;
            }
            let side = match place {
                Place::Panel => 320.,
                Place::Column => 560.,
            };
            let page = cx
                .background_executor()
                .spawn(async move { platform::thumbnail(&path, side) })
                .await;
            this.update(cx, |app, cx| {
                let Some(d) = app.about(i, subject, place) else {
                    return;
                };
                let old = std::mem::replace(&mut d.picture, page);
                d.settled = true;
                if let Some(old) = old {
                    cx.drop_image(old.image, None)
                }
                cx.notify()
            })
            .ok();
        }));
        self.details[i] = d
    }
    /// What is shown about `subject` in one pane; the other can have it too.
    fn about(&mut self, i: usize, subject: u64, place: Place) -> Option<&mut Details> {
        let d = &mut self.details[i];
        (d.subject == subject && d.stamp.is_some_and(|s| s.2 == place)).then_some(d)
    }
    /// Add up what is in the folders that are chosen.
    fn measure(&self, i: usize, subject: u64, dirs: Vec<PathBuf>, files: u64, cx: &mut Cx) -> Job {
        let job = found_core::size::start(dirs.clone());
        let state = job.0.clone();
        let (notifier, news) = operations::notifier();
        job.set_notifier(notifier);
        let total = cx.background_executor().spawn(async move {
            while !state.is_finished() {
                news.recv().await.ok()?;
            }
            let sizes = dirs.iter().filter_map(|p| found_core::size::cached(p));
            (!state.is_cancelled()).then(|| files + sizes.sum::<u64>())
        });
        cx.spawn(async move |this, cx| {
            let total = total.await;
            this.update(cx, |app, cx| {
                let d = &mut app.details[i];
                if d.subject == subject
                    && let Some(total) = total
                {
                    d.size = platform::bytes(Some(total)).to_string();
                    d.measuring = None;
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
        job
    }
    pub fn inspector_panel(&mut self, width: f32, cx: &mut Cx) -> AnyElement {
        let t = look();
        let panel = col()
            .id("inspector")
            .role(Role::Complementary)
            .aria_label(tr("Info"))
            .w(px(width))
            .flex_shrink_0()
            .h_full()
            .bg(if t.theme.modern { t.list } else { t.window })
            .border_l_1()
            .border_color(t.divider);
        if self.details[self.active].title.is_empty() {
            return panel
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(t.soft)
                .child(tr("Nothing selected"))
                .into_any_element();
        }
        panel
            .child(self.details_view(self.active, Place::Panel, width, cx))
            .into_any_element()
    }
    /// What it is, then what is in it, then what else there is to know. The
    /// middle takes whatever room is left, so nothing moves as it comes in.
    pub fn details_view(&mut self, i: usize, place: Place, width: f32, cx: &mut Cx) -> Div {
        let t = look();
        let middle = self.contents(i, place, width - 2. * SIDE, cx);
        let d = &self.details[i];
        let summary = [&d.kind, &d.size, &d.note]
            .into_iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
        let tags = d.tags.iter().map(|tag| {
            let color = platform::tags::index(tag);
            let label = tag.split('\n').next().unwrap_or_default().to_owned();
            row()
                .h(px(19.))
                .px(px(8.))
                .gap(px(5.))
                .rounded_full()
                .bg(t.button)
                .text_size(px(11.))
                .child(
                    div()
                        .size(px(8.))
                        .rounded_full()
                        .bg(rgb(platform::tags::COLORS[color])),
                )
                .child(tr(&label))
        });
        let head = if let Some(project_head) =
            self.project_header(i, &d.title, &d.size, &d.note, cx)
        {
            project_head.when(!d.tags.is_empty(), |d| {
                d.child(row().flex_wrap().pt(px(5.)).gap(px(5.)).children(tags))
            })
        } else {
            col()
                .flex_shrink_0()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(15.))
                        .line_height(px(19.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_clamp(3)
                        .child(d.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(t.soft)
                        .child(summary),
                )
                .when(!d.tags.is_empty(), |d| {
                    d.child(row().flex_wrap().pt(px(5.)).gap(px(5.)).children(tags))
                })
        };
        // In a wide column the eye would lose the line on its way across.
        let wide = place == Place::Column;
        let line = |label: SharedString, value: AnyElement| {
            row()
                .min_h(px(20.))
                .gap(px(12.))
                .when(!wide, |d| d.justify_between())
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(relative(0.7))
                        .when(wide, |d| d.w(px(76.)))
                        .truncate()
                        .text_color(t.soft)
                        .child(label),
                )
                .child(value)
        };
        let git = self.panes[i]
            .selected
            .iter()
            .next()
            .filter(|_| self.panes[i].selected.len() == 1)
            .and_then(|path| self.projects.index.info(path))
            .map(|text| ("Git", text));
        let map = self.shows_map(i);
        let facts: Vec<_> = git
            .iter()
            .chain(d.facts.iter())
            .filter(|(label, _)| match place {
                // The map says the rest, and needs the room.
                Place::Panel if map => *label == "Location",
                Place::Panel => true,
                Place::Column => matches!(*label, "Modified" | "Created"),
            })
            .map(|(label, value)| {
                let words = div()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis_middle()
                    .child(value.clone());
                let copies = d.path.as_ref().filter(|_| *label == "Location");
                let words = row()
                    .min_w_0()
                    .gap(px(6.))
                    .child(words)
                    .when(copies.is_some(), |d| {
                        d.child(symbol("doc.on.doc", 10., t.soft))
                    });
                let fact = line(tr(label).into(), words.into_any_element())
                    .id(*label)
                    .role(Role::Group)
                    .aria_label(format!("{}: {value}", tr(label)));
                match copies {
                    // The one fact that is of use elsewhere.
                    Some(path) => {
                        let text = path.display().to_string();
                        let hover = t.hover;
                        fact.role(Role::Button)
                            .aria_label(format!("{}: {value}. {}", tr(label), tr("Copy Path")))
                            .mx(px(-6.))
                            .px(px(6.))
                            .rounded(theme::round(5.))
                            .hover(move |s| s.bg(hover))
                            .tooltip(tip(format!("{}\n{text}", tr("Copy Path"))))
                            .on_click(
                                cx.listener(move |app, _, _, cx| app.copy_text(text.clone(), cx)),
                            )
                    }
                    None => fact.when(value.chars().count() > 24, |d| {
                        d.tooltip(tip(value.clone()))
                    }),
                }
            })
            .collect();
        let kinds: Vec<_> = d
            .kinds
            .iter()
            .filter(|_| place == Place::Panel && !map)
            .map(|(kind, n)| {
                let n = div().child(n.to_string());
                line(kind.clone(), n.into_any_element())
            })
            .collect();
        let rule = || div().h(px(1.)).w_full().flex_shrink_0().bg(t.line);
        let foot = col()
            .flex_shrink_0()
            .text_size(px(11.5))
            .when(!kinds.is_empty(), |d| {
                d.child(rule().mb(px(6.))).children(kinds)
            })
            .when(!facts.is_empty(), |f| {
                f.child(rule().my(px(6.))).children(facts)
            });
        col()
            .size_full()
            .overflow_hidden()
            .px(px(SIDE))
            .pt(px(14.))
            .pb(px(10.))
            .gap(px(12.))
            .font_family(t.theme.details)
            .text_color(t.ink)
            .child(head)
            .child(theme::arrive(
                middle,
                (
                    "info-preview",
                    self.details[i]
                        .subject
                        .wrapping_add(self.details[i].settled.into()),
                ),
                point(0., 0.),
                t.theme.quick,
            ))
            .child(foot)
            .children(self.history_overlay(i, place, width, cx))
            .children(self.changes_overlay(i, place, width, cx))
    }
    /// The middle: what changed in a file, or what is in it.
    fn contents(&mut self, i: usize, place: Place, width: f32, cx: &mut Cx) -> Div {
        if let Some(switch) = self.map_switch(i, width, cx) {
            let shown = if self.shows_map(i) {
                self.map_view(i, place, width, cx)
            } else {
                self.contents_now(i, place, width, cx)
            };
            let room = col().flex_1().min_h_0().w_full().gap(px(8.));
            return room.child(switch).child(shown.flex_1().min_h_0());
        }
        let Some(switch) = self.diff_switch(i, cx) else {
            return self.contents_now(i, place, width, cx);
        };
        let shown = match self.details[i].diff.clone() {
            Some(diff) if self.reads_diff(i) => {
                let text = self.text_view(
                    (i, &self.details[i].scroll),
                    &diff.text,
                    diff.max_line,
                    place,
                    width,
                    cx,
                );
                col().flex_1().min_h_0().w_full().child(text)
            }
            _ => self.contents_now(i, place, width, cx),
        };
        let room = col().flex_1().min_h_0().w_full().gap(px(8.));
        room.child(switch).child(shown)
    }
    /// Text, a picture, what is in a folder, or at least its icon.
    fn contents_now(&mut self, i: usize, place: Place, width: f32, cx: &mut Cx) -> Div {
        let room = col().flex_1().min_h_0().w_full();
        if let Some(table) = self.details[i].table.clone() {
            return room.child(self.table_view(i, &table, place, width, cx));
        }
        if let Some(editor) = self.details[i].editor.clone() {
            return room.child(self.editor_card(i, editor, cx));
        }
        if let Some(text) = self.details[i].text.clone() {
            let editable = self.details[i]
                .path
                .as_ref()
                .filter(|p| !archive::is_inside(p))
                .cloned();
            if let Some(path) = editable {
                return room.child(self.editable_text_card(i, path, &text, place, width, cx));
            }
            let scroll = self.details[i].scroll.clone();
            return room.child(self.text_view((i, &scroll), &text, None, place, width, cx));
        }
        if let Some(picture) = self.details[i].picture.clone() {
            return room.child(page(picture).size_full());
        }
        if !self.details[i].inside.is_empty() {
            let rows = self.details[i].inside.clone();
            let scroll = self.details[i].scroll.clone();
            let list = uniform_list(
                ("inside", i),
                rows.len(),
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    let t = look();
                    let rows = rows.clone();
                    range
                        .filter_map(|j| rows.get(j).map(|e| (j, e)))
                        .map(|(j, e)| {
                            let within = e.path.parent().unwrap_or(&e.path);
                            let (_, mark) = app.projects.index.row_decoration(e, within);
                            let mark = mark.map(str::to_owned);
                            let line = row()
                                .h(px(22.))
                                .w_full()
                                .gap(px(7.))
                                .child(app.picture(e, 16., cx))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .text_ellipsis_middle()
                                        .text_size(px(12.))
                                        .text_color(if e.is_hidden { t.soft } else { t.ink })
                                        .child(name(&e.path)),
                                )
                                .children(mark.map(|code| {
                                    div()
                                        .flex_shrink_0()
                                        .pr(px(4.))
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.accent_text)
                                        .child(code)
                                }));
                            if archive::is_inside(&e.path) {
                                line.id(("packed-child", j))
                            } else {
                                app.inside_row(i, j, e, line, cx)
                            }
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&scroll)
            .size_full();
            let files = self.scrolled(("inside-bar", i), list, &scroll, cx);
            let preview = self.inside_preview(i, place, width, cx);
            return room
                .overflow_hidden()
                .child(div().flex_1().min_h_0().overflow_hidden().child(files))
                .children(preview);
        }
        let d = &self.details[i];
        let room = room.items_center().justify_center();
        if !d.settled {
            return room;
        }
        let entries = d.entries.clone();
        if entries.is_empty() {
            let Some(path) = d.path.clone() else {
                return room;
            };
            return room.child(self.picture_at(&path, 96., cx));
        }
        // Next to each other, as large as the narrowest inspector has room for.
        let side = match entries.len() {
            1 => 96.,
            2 => 80.,
            _ => 56.,
        };
        let icons: Vec<_> = entries.iter().map(|e| self.picture(e, side, cx)).collect();
        room.child(row().gap(px(12.)).children(icons))
    }
    pub fn editing_text(&self, w: &Window, cx: &App) -> Option<Entity<editor::TextEditor>> {
        for d in &self.details {
            if let Some(ed) = &d.editor
                && ed.focus_handle(cx).is_focused(w)
            {
                return Some(ed.clone());
            }
            if let Some(ed) = d.preview.as_ref().and_then(|p| p.editor.as_ref())
                && ed.focus_handle(cx).is_focused(w)
            {
                return Some(ed.clone());
            }
        }
        for m in &self.projects.maps {
            if let Some(ed) = m.history_editor()
                && ed.focus_handle(cx).is_focused(w)
            {
                return Some(ed.clone());
            }
            if let Some(ed) = m.changes_editor()
                && ed.focus_handle(cx).is_focused(w)
            {
                return Some(ed.clone());
            }
        }
        None
    }
    pub(crate) fn start_editing(
        &mut self,
        i: usize,
        path: PathBuf,
        slot: EditSlot,
        place: Place,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let font_size = match place {
            Place::Panel => 11.,
            Place::Column => 11.5 * self.settings.zoom.max(1.),
        };
        let load_path = path.clone();
        let task = cx
            .background_executor()
            .spawn(async move { editor::load(&load_path) });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |app, w, cx| match result {
                Ok(loaded) => {
                    let matches_target = match slot {
                        EditSlot::Inside => app.details[i]
                            .preview
                            .as_ref()
                            .is_some_and(|p| p.path == path && !p.closing),
                        EditSlot::Main => app.details[i].path.as_ref() == Some(&path),
                        EditSlot::History => {
                            app.projects.maps[i].history_file_path().as_ref() == Some(&path)
                        }
                        EditSlot::Changes => {
                            app.projects.maps[i].changes_file_path().as_ref() == Some(&path)
                        }
                    };
                    if !matches_target {
                        return;
                    }
                    let ed =
                        cx.new(|cx| editor::TextEditor::new(path.clone(), loaded, font_size, w, cx));
                    let sub = cx.subscribe_in(&ed, w, move |app, _, event, w, cx| match event {
                        editor::EditorEvent::Save => app.save_editing(i, slot, false, w, cx),
                        editor::EditorEvent::Cancel => {
                            let dirty = app
                                .active_editor(i, slot)
                                .is_some_and(|e| e.read(cx).is_dirty());
                            if !dirty {
                                app.stop_editing(i, slot, w, cx);
                            }
                        }
                    });
                    match slot {
                        EditSlot::Inside => {
                            if let Some(p) = &mut app.details[i].preview {
                                p.editor = Some(ed);
                                p.editor_sub = Some(sub);
                                p.saving = false;
                            }
                        }
                        EditSlot::Main => {
                            app.details[i].editor = Some(ed);
                            app.details[i].editor_sub = Some(sub);
                            app.details[i].saving = false;
                        }
                        EditSlot::History => {
                            app.projects.maps[i].set_history_editor(path, ed, sub);
                        }
                        EditSlot::Changes => {
                            app.projects.maps[i].set_changes_editor(path, ed, sub);
                        }
                    }
                    cx.notify();
                }
                Err(why) => {
                    app.announce(why, "exclamationmark.triangle", cx);
                }
            })
            .ok();
        })
        .detach();
    }
    fn active_editor(&self, i: usize, slot: EditSlot) -> Option<Entity<editor::TextEditor>> {
        match slot {
            EditSlot::Inside => self.details[i].preview.as_ref()?.editor.clone(),
            EditSlot::Main => self.details[i].editor.clone(),
            EditSlot::History => self.projects.maps[i].history_editor().cloned(),
            EditSlot::Changes => self.projects.maps[i].changes_editor().cloned(),
        }
    }
    pub(crate) fn stop_editing(&mut self, i: usize, slot: EditSlot, w: &mut Window, cx: &mut Cx) {
        match slot {
            EditSlot::Inside => {
                if let Some(p) = &mut self.details[i].preview {
                    p.editor = None;
                    p.editor_sub = None;
                    p.saving = false;
                }
            }
            EditSlot::Main => {
                self.details[i].editor = None;
                self.details[i].editor_sub = None;
                self.details[i].saving = false;
            }
            EditSlot::History => {
                self.projects.maps[i].clear_history_editor();
            }
            EditSlot::Changes => {
                self.projects.maps[i].clear_changes_editor();
            }
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }
    pub(crate) fn save_editing(
        &mut self,
        i: usize,
        slot: EditSlot,
        close_after: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let Some(ed) = self.active_editor(i, slot) else {
            return;
        };
        let (path, bytes, saved_text) = {
            let e = ed.read(cx);
            (e.path.clone(), e.serialize(), e.content().to_owned())
        };
        #[cfg(feature = "snapshots")]
        if snap::outside([path.as_path()]).is_some() {
            ed.update(cx, |e, cx| {
                e.error = Some("Outside sandbox".into());
                cx.notify();
            });
            return;
        }
        match slot {
            EditSlot::Inside => {
                if let Some(p) = &mut self.details[i].preview {
                    if p.saving {
                        return;
                    }
                    p.saving = true;
                }
            }
            EditSlot::Main => {
                if self.details[i].saving {
                    return;
                }
                self.details[i].saving = true;
            }
            EditSlot::History => {
                if !self.projects.maps[i].begin_history_save() {
                    return;
                }
            }
            EditSlot::Changes => {
                if !self.projects.maps[i].begin_changes_save() {
                    return;
                }
            }
        }
        cx.notify();
        let write_path = path.clone();
        let task = cx.background_executor().spawn(async move {
            editor::save(&write_path, &bytes)?;
            let preview = text::from_bytes(&bytes, false, &write_path, &[]).map(Arc::new);
            Ok::<_, String>(preview)
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |app, w, cx| {
                let still_this = app.active_editor(i, slot).as_ref() == Some(&ed);
                if still_this {
                    match slot {
                        EditSlot::Inside => {
                            if let Some(p) = &mut app.details[i].preview {
                                p.saving = false;
                            }
                        }
                        EditSlot::Main => {
                            app.details[i].saving = false;
                        }
                        EditSlot::History => {
                            app.projects.maps[i].end_history_save();
                        }
                        EditSlot::Changes => {
                            app.projects.maps[i].end_changes_save();
                        }
                    }
                }
                match result {
                    Ok(preview) => {
                        ed.update(cx, |e, cx| {
                            e.mark_saved(&saved_text);
                            cx.notify();
                        });
                        match slot {
                            EditSlot::Inside => {
                                if let Some(p) = &mut app.details[i].preview
                                    && p.path == path
                                {
                                    p.text = preview;
                                }
                            }
                            EditSlot::Main => {
                                if app.details[i].path.as_ref() == Some(&path) {
                                    app.details[i].text = preview;
                                }
                            }
                            EditSlot::History | EditSlot::Changes => {}
                        }
                        if let Some(parent) = path.parent() {
                            projects::visit(parent, cx);
                        }
                        app.announce(tr("Saved"), "checkmark.circle", cx);
                        if close_after && still_this && !ed.read(cx).is_dirty() {
                            app.stop_editing(i, slot, w, cx);
                        }
                    }
                    Err(err) => {
                        ed.update(cx, |e, cx| {
                            e.error = Some(trf("Couldn’t save “%@”.", &[&name(&path)]) + " " + &err);
                            cx.notify();
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    fn editable_text_card(
        &self,
        i: usize,
        path: PathBuf,
        text: &Arc<Text>,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> Div {
        let t = look();
        let size = match place {
            Place::Panel => 10.5,
            Place::Column => 11.5 * self.settings.zoom.max(1.),
        };
        let height = (size * 1.5).round();
        let numbers = place == Place::Column;
        let digits = (text.skipped + text.lines.len()).to_string().len();
        let letter = size * 0.602;
        let aside = if numbers {
            digits as f32 * letter + 12.
        } else {
            0.
        };
        let rows = text.rows(((width - 31. - aside) / letter).max(0.) as usize);
        let whole = (rows.all.len() + usize::from(text.more)) as f32 * height + 16.;
        const BAR: f32 = 28.;
        let edit_btn = row()
            .id(("text-edit", i))
            .role(Role::Button)
            .aria_label(tr("Edit File"))
            .h(px(20.))
            .px(px(7.))
            .gap(px(4.))
            .rounded(theme::round(5.))
            .cursor_pointer()
            .text_size(px(11.))
            .text_color(t.ink)
            .hover(|s| s.bg(look().hover))
            .child(symbol("pencil", 10.5, t.ink))
            .child(tr("Edit File"))
            .tooltip(tip(tr("Edit File")))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.start_editing(i, path.clone(), EditSlot::Main, place, w, cx);
            }));
        let header = row()
            .h(px(BAR))
            .flex_shrink_0()
            .px(px(8.))
            .border_b_1()
            .border_color(t.line)
            .justify_end()
            .child(edit_btn);
        let viewer = self
            .text_view((i, &self.details[i].scroll), text, None, place, width, cx)
            .bg(transparent_black())
            .rounded(px(0.))
            .h_full();
        col()
            .w_full()
            .h(px(whole + BAR))
            .max_h_full()
            .rounded(theme::round(6.))
            .overflow_hidden()
            .bg(t.button)
            .child(header)
            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(viewer))
    }
    fn editor_card(&self, i: usize, editor: Entity<editor::TextEditor>, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let (dirty, error) = {
            let e = editor.read(cx);
            (e.is_dirty(), e.error.clone())
        };
        let saving = self.details[i].saving;
        let status = row()
            .flex_1()
            .min_w_0()
            .gap(px(5.))
            .text_size(px(11.))
            .when(dirty, |d| {
                d.child(div().size(px(6.)).rounded_full().bg(t.accent))
            })
            .child(
                div()
                    .truncate()
                    .text_color(if error.is_some() { t.danger } else { t.soft })
                    .child(error.unwrap_or_else(|| {
                        tr(if dirty { "Unsaved changes" } else { "Editing" })
                    })),
            );
        let cancel = row()
            .id(("editor-cancel", i))
            .role(Role::Button)
            .aria_label(tr(if dirty { "Cancel" } else { "Done" }))
            .h(px(21.))
            .px(px(8.))
            .rounded(theme::round(5.))
            .cursor_pointer()
            .text_size(px(11.))
            .text_color(t.ink)
            .hover(|s| s.bg(look().hover))
            .child(tr(if dirty { "Cancel" } else { "Done" }))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.stop_editing(i, EditSlot::Main, w, cx);
            }));
        let save = row()
            .id(("editor-save", i))
            .role(Role::Button)
            .aria_label(tr("Save"))
            .h(px(21.))
            .px(px(8.))
            .rounded(theme::round(5.))
            .cursor_pointer()
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .bg(if dirty { t.accent_fill } else { t.pressed })
            .text_color(if dirty { t.on_accent } else { t.soft })
            .when(!saving, |d| {
                d.on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.save_editing(i, EditSlot::Main, true, w, cx);
                }))
            })
            .tooltip(tip(format!("{} (⌘S)", tr("Save"))))
            .child(tr("Save"));
        let bar = row()
            .h(px(30.))
            .flex_shrink_0()
            .px(px(8.))
            .gap(px(5.))
            .border_b_1()
            .border_color(t.line)
            .child(status)
            .child(cancel)
            .child(save);
        col()
            .id(("editor-card", i))
            .size_full()
            .rounded(theme::round(6.))
            .overflow_hidden()
            .bg(t.button)
            .border_1()
            .border_color(t.accent)
            .child(bar)
            .child(div().flex_1().min_h_0().w_full().child(editor))
    }
    pub(crate) fn history_diff(
        &self,
        i: usize,
        diff: &Diff,
        scroll: &UniformListScrollHandle,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        self.text_view((i, scroll), &diff.text, diff.max_line, place, width, cx)
    }
    pub(crate) fn changes_text(
        &self,
        i: usize,
        text: &Arc<Text>,
        scroll: &UniformListScrollHandle,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        self.text_view((i, scroll), text, None, place, width, cx)
    }
    fn text_view(
        &self,
        (i, handle): (usize, &UniformListScrollHandle),
        text: &Arc<Text>,
        max_line: Option<usize>,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let back = if t.theme.modern { t.list } else { t.window };
        let quote = quote_on(theme::over(t.button, theme::over(back, t.panel)));
        let size = match place {
            Place::Panel => 10.5,
            Place::Column => 11.5 * self.settings.zoom.max(1.),
        };
        let height = (size * 1.5).round();
        let lines = text.clone();
        // Numbers are for the wide one; beside the files every letter counts.
        let skipped = text.skipped;
        let digits = max_line.unwrap_or(skipped + text.lines.len());
        let digits = digits.to_string().len();
        let numbers = place == Place::Column;
        // Every letter of Menlo is this wide.
        let letter = size * 0.602;
        let aside = if numbers {
            digits as f32 * letter + 12.
        } else {
            0.
        };
        let rows = text.rows(((width - 31. - aside) / letter).max(0.) as usize);
        let (count, widest) = (rows.all.len(), rows.widest);
        if let Some(line) = self.details[i].aim.take()
            && let Some(hit) = text.lines.get(line).and_then(|l| l.hits.first())
        {
            let row = |r: &text::Row| r.line == line && r.part.end > hit.start;
            let row = rows.all.iter().position(row).unwrap_or(0);
            handle.scroll_to_item(row, ScrollStrategy::Center)
        }
        let mark = HighlightStyle {
            background_color: Some(Hsla::from(theme::part(t.accent, 0.3))),
            ..Default::default()
        };
        let end = text.more;
        let list = uniform_list(("text", i), count + usize::from(end), move |range, _, _| {
            let t = look();
            range
                .map(|n| {
                    let line = row()
                        .h(px(height))
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .px(px(10.));
                    let Some(shown) = rows.all.get(n) else {
                        return line.text_color(t.soft).child("⋯");
                    };
                    let this = &lines.lines[shown.line];
                    let part = &shown.part;
                    let begins = part.start == 0;
                    let tone = this.part.map(|p| p.tone);
                    let number = match this.part {
                        Some(part) => part.number,
                        None => Some(skipped + shown.line + 1),
                    };
                    let number = number.filter(|_| begins);
                    let here = |range: &std::ops::Range<usize>| {
                        let from = range.start.max(part.start);
                        let to = range.end.min(part.end);
                        (from < to).then(|| from - part.start..to - part.start)
                    };
                    let inks = this.inks.iter();
                    let inks =
                        inks.filter_map(|(r, ink)| Some((here(r)?, ink.style(t.soft, quote))));
                    let marks = this.hits.iter().filter_map(|r| Some((here(r)?, mark)));
                    let inks: Vec<_> = combine_highlights(inks, marks).collect();
                    let words: SharedString = if part.len() == this.text.len() {
                        this.text.clone()
                    } else {
                        this.text[part.clone()].to_owned().into()
                    };
                    let line = match tone {
                        Some(Tone::Added) => line.bg(theme::part(t.added, 0.14)),
                        Some(Tone::Removed) => line.bg(theme::part(t.danger, 0.14)),
                        Some(Tone::Place) => line.text_color(t.soft),
                        _ => line,
                    };
                    line.min_w_full().when(numbers, |d| {
                        d.child(div().flex_shrink_0().pr(px(12.)).text_color(t.faint).child(
                            number.map_or(" ".repeat(digits), |n| format!("{n:>digits$}")),
                        ))
                    })
                    .when(shown.inset > 0, |d| {
                        d.child(div().flex_shrink_0().w(px(shown.inset as f32 * letter)))
                    })
                    .child(StyledText::new(words).with_highlights(inks))
                })
                .collect::<Vec<_>>()
        })
        .with_width_from_item(Some(widest))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(handle)
        .py(px(8.))
        .size_full();
        // Short ones only take what they need.
        let whole = (count + usize::from(end)) as f32 * height + 16.;
        div()
            .id(("text-room", i))
            .role(Role::Document)
            .aria_label(tr("Contents"))
            .w_full()
            .h(px(whole))
            .max_h_full()
            .rounded(theme::round(6.))
            .overflow_hidden()
            .bg(t.button)
            .font_family(theme::MONO)
            .text_size(px(size))
            .child(self.scrolled(("text-bar", i), list, handle, cx))
    }
}
/// The color of strings: the accent, as near to it as can be read there.
fn quote_on(surface: Rgba) -> Rgba {
    theme::readable(look().accent, &[surface], 4.5)
}
/// The beginning of a text file as a sheet of paper in the colors of the
/// theme, where a picture of it would be a white page with specks.
pub fn small_sheet(start: &Start, side: f32) -> Div {
    let t = look();
    let under = theme::over(t.list, t.panel);
    let paper = theme::over(if t.dark { t.button } else { t.field }, under);
    let quote = quote_on(paper);
    let size = (side / 13.).clamp(4., 10.);
    let edge = (side / 14.).round();
    let inks = start.inks.iter();
    let inks = inks.map(|(range, ink)| (range.clone(), ink.style(t.soft, quote)));
    div()
        .w(px((side * 0.8).round()))
        .h(px(side))
        .flex_shrink_0()
        .overflow_hidden()
        .rounded(theme::round(side / 24.))
        .bg(paper)
        .border(px(0.5))
        .border_color(t.line)
        .pl(px(edge))
        .pt(px(edge))
        .font_family(theme::MONO)
        .font_weight(FontWeight::NORMAL)
        .text_size(px(size))
        .line_height(px((size * 2.8).round() / 2.))
        .text_color(t.ink)
        .whitespace_nowrap()
        .child(StyledText::new(start.text.clone()).with_highlights(inks))
}
/// A picture as large as it was drawn or as there is room for, with an edge.
fn page(p: Picture) -> Canvas<()> {
    let t = look();
    let edge = if t.dark {
        rgba(0xFFFFFF_2E)
    } else {
        rgba(0x000000_2E)
    };
    canvas(
        |_, _, _| {},
        move |bounds, _, w, _| {
            let scale = (f32::from(bounds.size.width) / p.width)
                .min(f32::from(bounds.size.height) / p.height)
                .min(1.);
            if scale <= 0. {
                return;
            }
            let shown = size(px(p.width * scale), px(p.height * scale));
            let at = Bounds::centered_at(bounds.center(), shown);
            let corners = Corners::all(px(if p.is_page { 4. } else { 0. }));
            // It only fails for pictures the graphics card has no room for.
            let _ = w.paint_image(at, at, corners, p.image.clone(), 0, false);
            if p.is_page {
                w.paint_quad(outline(at, edge, BorderStyle::Solid).corner_radii(corners))
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn permissions_read_like_ls() {
        assert_eq!(letters(0o100755), "rwxr-xr-x");
        assert_eq!(letters(0o600), "rw-------");
    }
    #[::core::prelude::v1::test]
    fn what_there_is_none_of_is_left_out() {
        assert_eq!(sorts(1, 0), "1 folder");
        assert_eq!(sorts(2, 1), "2 folders, 1 file");
        assert_eq!(sorts(0, 3), "3 files");
        assert_eq!(sorts(0, 0), "0 files");
    }
    #[::core::prelude::v1::test]
    fn rare_kinds_are_added_up() {
        let all = |text: &str| -> Vec<Arc<str>> { text.split(' ').map(Arc::from).collect() };
        let lines = by_kind(all("b a a c d b a").into_iter(), 3);
        let lines: Vec<_> = lines.iter().map(|(k, n)| (k.as_ref(), *n)).collect();
        assert_eq!(lines, [("a", 3), ("b", 2), ("Other", 2)]);
        // One more line instead of "Other" with a single kind in it.
        assert_eq!(by_kind(all("a b c").into_iter(), 3).len(), 3);
        assert!(by_kind(std::iter::empty(), 3).is_empty());
    }
}
