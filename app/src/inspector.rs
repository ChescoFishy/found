//! What there is to know about the selection. While it is closed it reads
//! nothing, and what was asked about an earlier selection is thrown away.
use super::*;
use found_core::job::Job;
use platform::Picture;
use theme::look;
use view::*;

#[derive(Default)]
pub struct Details {
    /// Which selection this is about.
    stamp: Option<(u64, u64, u64)>,
    title: String,
    kind: String,
    size: String,
    pictures: Vec<Picture>,
    tags: Vec<String>,
    facts: Vec<(&'static str, String)>,
    /// Dropping it ends the measuring.
    measuring: Option<Job>,
}
/// Read once per selection, away from the main thread.
#[derive(Default)]
struct Read {
    pictures: Vec<Picture>,
    tags: Vec<String>,
    facts: Vec<(&'static str, String)>,
}
fn read(paths: &[PathBuf]) -> Read {
    let mut out = Read {
        pictures: paths
            .iter()
            .take(3)
            .filter_map(|p| platform::icon(p, 96.))
            .collect(),
        ..Default::default()
    };
    let [path] = paths else { return out };
    out.tags = platform::tags::read(path).unwrap_or_default();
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
/// 0o755 is "rwxr-xr-x".
fn letters(mode: u32) -> String {
    "rwxrwxrwx"
        .chars()
        .enumerate()
        .map(|(i, c)| if mode & (256 >> i) != 0 { c } else { '-' })
        .collect()
}
impl Browser {
    /// Called while drawing, when the inspector is open.
    pub fn inspect(&mut self, cx: &mut Cx) {
        let p = self.pane();
        let stamp = Some((p.selected.revision, p.revision, self.window_id.as_u64()));
        if self.details.stamp == stamp {
            return;
        }
        let old = std::mem::take(&mut self.details);
        let p = self.pane();
        let chosen: Vec<_> = p.chosen().collect();
        let mut d = Details {
            stamp,
            ..Default::default()
        };
        if let Some(job) = old.measuring {
            job.0
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed)
        }
        let paths: Vec<_> = chosen.iter().map(|e| e.path.clone()).collect();
        let files: u64 = chosen
            .iter()
            .filter(|e| !e.is_dir)
            .filter_map(|e| e.size)
            .sum();
        let dirs: Vec<_> = chosen
            .iter()
            .filter(|e| e.is_dir && !e.is_symlink)
            .map(|e| e.path.clone())
            .collect();
        match chosen[..] {
            [] => {
                self.details = d;
                return;
            }
            [e] => {
                d.title = name(&e.path);
                d.kind = platform::kind(e).to_string();
                d.facts = vec![
                    (
                        "Location",
                        paths::short(e.path.parent().unwrap_or(Path::new("/"))),
                    ),
                    (
                        "Created",
                        platform::date(e.created, self.settings.dates).to_string(),
                    ),
                    (
                        "Modified",
                        platform::date(e.modified, self.settings.dates).to_string(),
                    ),
                    (
                        "Last Opened",
                        platform::date(e.accessed, self.settings.dates).to_string(),
                    ),
                ];
                if e.opens > 0 {
                    d.facts.push(("Times Opened", e.opens.to_string()));
                }
            }
            _ => d.title = locale::count(chosen.len()),
        }
        // The same files, read again: keep what is shown until it is replaced.
        if old.title == d.title {
            d.pictures = old.pictures;
            d.tags = old.tags
        }
        let one = (paths.len() == 1).then(|| paths[0].clone());
        if dirs.is_empty() {
            d.size = platform::bytes(Some(files)).to_string()
        } else {
            d.size = tr("Calculating…");
            let job = found_core::size::start(dirs.clone());
            let state = job.0.clone();
            let (notifier, news) = operations::notifier();
            job.set_notifier(notifier);
            d.measuring = Some(job);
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
                    if app.details.stamp == stamp
                        && let Some(total) = total
                    {
                        app.details.size = platform::bytes(Some(total)).to_string();
                        app.details.measuring = None;
                        cx.notify()
                    }
                })
                .ok();
            })
            .detach()
        }
        let facts = cx.background_executor().spawn(async move { read(&paths) });
        cx.spawn(async move |this, cx| {
            let found = facts.await;
            this.update(cx, |app, cx| {
                if app.details.stamp == stamp {
                    app.details.pictures = found.pictures;
                    app.details.tags = found.tags;
                    app.details.facts.extend(found.facts);
                    cx.notify()
                }
            })
            .ok();
            let Some(path) = one else { return };
            let page = cx
                .background_executor()
                .spawn(async move { platform::thumbnail(&path, 240.) })
                .await;
            this.update(cx, |app, cx| {
                if app.details.stamp == stamp
                    && let Some(page) = page
                {
                    app.details.pictures = vec![page];
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
        self.details = d
    }
    pub fn inspector_panel(&self, _: &mut Cx) -> AnyElement {
        let t = look();
        let d = &self.details;
        let panel = col()
            .id("inspector")
            .role(Role::Complementary)
            .aria_label(tr("Info"))
            .w(px(INSPECTOR))
            .flex_shrink_0()
            .h_full()
            .bg(if t.theme.modern { t.list } else { t.window })
            .border_l_1()
            .border_color(t.divider)
            .font_family(t.theme.details)
            .overflow_y_scroll();
        if d.title.is_empty() {
            return panel
                .items_center()
                .justify_center()
                .gap(px(10.))
                .text_size(px(12.))
                .text_color(t.soft)
                .child(symbol("info.circle", 30., t.faint))
                .child(tr("Nothing selected"))
                .into_any_element();
        }
        let count = d.pictures.len();
        let pile = div()
            .relative()
            .w_full()
            .h(px(
                if count == 1 && d.pictures[0].width.max(d.pictures[0].height) > 100. {
                    // A page is as high as it needs to be, up to a point.
                    d.pictures[0].height * 205. / 240. + 4.
                } else {
                    112.
                },
            ))
            .children(d.pictures.iter().enumerate().rev().map(|(i, p)| {
                let most = if count == 1 && p.width.max(p.height) > 100. {
                    205.
                } else {
                    96.
                };
                let scale = (most / p.width.max(p.height)).min(1.);
                let (width, height) = (p.width * scale, p.height * scale);
                // The first in front, the others looking out from behind it.
                let shift = (i as f32 - (count - 1) as f32 / 2.) * 26.;
                div()
                    .absolute()
                    .left(px((INSPECTOR - 32. - width) / 2. + shift))
                    .top(px(4. + i as f32 * 5.))
                    .w(px(width))
                    .h(px(height))
                    .when(p.is_page, |d| {
                        d.shadow_md().rounded(px(3.)).overflow_hidden()
                    })
                    .child(img(p.image.clone()).size_full())
            }));
        let summary = [&d.kind, &d.size]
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
        let facts = d.facts.iter().map(|(label, value)| {
            col()
                .id(*label)
                .role(Role::Group)
                .aria_label(format!("{}: {value}", tr(label)))
                .gap(px(1.))
                .child(div().text_size(px(11.)).text_color(t.soft).child(tr(label)))
                .child(div().text_size(px(12.)).child(value.clone()))
        });
        panel
            .p(px(16.))
            .gap(px(10.))
            .child(theme::arrive(
                pile,
                ("info-preview", self.pane().selected.revision),
                point(0., 4.),
                t.theme.quick,
            ))
            .child(
                div()
                    .text_center()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(3)
                    .child(d.title.clone()),
            )
            .child(
                div()
                    .text_center()
                    .text_size(px(12.))
                    .text_color(t.soft)
                    .child(summary),
            )
            .when(!d.tags.is_empty(), |d| {
                d.child(
                    row()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(5.))
                        .children(tags),
                )
            })
            .when(!d.facts.is_empty(), |d| {
                d.child(div().h(px(1.)).w_full().flex_shrink_0().bg(t.line))
            })
            .children(facts)
            .into_any_element()
    }
}
#[::core::prelude::v1::test]
fn permissions_read_like_ls() {
    assert_eq!(letters(0o100755), "rwxr-xr-x");
    assert_eq!(letters(0o600), "rw-------");
}
