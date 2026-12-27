//! Finding inside a folder. The results take the place of the pane's rows, so
//! selecting, opening and every command work on them as on any other files.
use super::*;
use found_core::search::Search;
use platform::watch::Watch;
use std::time::Duration;
use theme::look;
use view::*;

struct Snapshot {
    rows: Arc<Vec<Entry>>,
    index: load::Index,
    done: bool,
}
async fn search(
    root: PathBuf,
    text: String,
    options: settings::Options,
    hidden: listing::Hidden,
    tx: async_channel::Sender<Snapshot>,
) {
    let engine = Search::start_with_hidden(&root, &text, hidden);
    let (notify, updates) = operations::notifier();
    engine.set_notifier(notify);
    while updates.recv().await.is_ok() {
        // Observe completion before copying; a final hit between these reads
        // still has a pending notification if the engine was not finished.
        let done = engine.is_finished();
        let mut entries = engine.results();
        listing::sort(&mut entries, options.order());
        let snapshot = Snapshot {
            index: load::index(&entries),
            rows: Arc::new(entries),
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
        if self.pane().query == text {
            return;
        }
        if text.is_empty() {
            return self.end_search(cx);
        }
        let p = self.current();
        if p.query.is_empty() {
            // Other results of the same search stay until better ones are
            // there; the files of the folder are none.
            p.before.clear();
            p.after = None;
            p.expanded.clear();
            browser::replace_rows(p, Arc::default(), cx);
        }
        p.selected.clear();
        p.cursor = None;
        p.anchor = None;
        p.scroll = Default::default();
        p.query = text;
        self.refresh_search(self.active, cx)
    }
    pub fn end_search(&mut self, cx: &mut Cx) {
        let p = self.current();
        if p.query.is_empty() {
            return;
        }
        p.query.clear();
        p.stop();
        p.scroll = Default::default();
        // What was chosen stays chosen if it is in this folder.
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
        let root = p.path().to_owned();
        let query = p.query.clone();
        p.opts = self.settings.get(&root);
        p.opts.mode = 1;
        p.columns = 1;
        p.hidden = self.settings.hidden_for(p.opts);
        p.sizes = self.settings.folder_sizes();
        let options = p.opts;
        let hidden = p.hidden;
        let delay = cx.background_executor().timer(Duration::from_millis(45));
        p.search_task = Some(cx.spawn(async move |this, cx| {
            delay.await;
            let folder = root.clone();
            let watch = cx
                .background_executor()
                .spawn(async move { Watch::new(&folder, []).ok() })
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
            // Dropping the pane's task cancels its worker and drops Search,
            // which wakes the engine's folder walkers even without a new hit.
            let (tx, rx) = async_channel::bounded(1);
            let _worker = cx
                .background_executor()
                .spawn(search(root, query, options, hidden, tx));
            while let Ok(Snapshot { rows, index, done }) = rx.recv().await {
                let current = this.update(cx, |app, cx| {
                    let Some(p) = app.panes.iter_mut().find(|p| p.ticket == ticket) else {
                        return false;
                    };
                    p.loading = !done;
                    p.show(rows, &index, cx);
                    cx.notify();
                    true
                });
                cx.background_executor()
                    .spawn(async move { drop(index) })
                    .detach();
                if done || !current.unwrap_or(false) {
                    break;
                }
            }
        }));
        cx.notify();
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
        if p.loading {
            return self.refresh_search(i, cx);
        }
        let (from, ticket) = (p.rows.clone(), p.ticket);
        let rows = from.clone();
        let task = cx.background_executor().spawn(async move {
            let mut rows = (*rows).clone();
            listing::sort(&mut rows, options.order());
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
    /// Where the words to look for go: a field, or a button if it is too
    /// narrow for one, which then opens the strip below the toolbar.
    pub fn search_field(&self, width: f32, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let p = self.pane();
        let typing = self.panel == "Find";
        row()
            .id("find")
            .role(Role::SearchInput)
            .aria_label(tr("Search this folder"))
            .w(px(width))
            .h(px(if t.theme.compact { 28. } else { 36. }))
            .flex_shrink_0()
            .px(px(11.))
            .gap(px(7.))
            .rounded_full()
            .bg(t.tool_fill())
            .border_1()
            .border_color(rgba(0))
            .when(t.theme.modern, theme::raised)
            .when(typing, |d| d.border_color(t.accent))
            .cursor_text()
            .tooltip(tip(tr("Search this folder")))
            .child(symbol("magnifyingglass", 13., t.soft))
            .child(if typing {
                div().flex_1().min_w_0().child(self.input.clone())
            } else {
                let (text, ink) = if p.query.is_empty() {
                    (tr("Search this folder"), t.soft)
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
            .when(!p.query.is_empty(), |d| {
                d.child(
                    symbol("xmark.circle.fill", 13., t.soft)
                        .id("end-search")
                        .role(Role::Button)
                        .aria_label(tr("Cancel"))
                        .cursor_default()
                        .on_click(cx.listener(|app, _, w, cx| {
                            cx.stop_propagation();
                            app.dismiss(w, cx);
                            app.end_search(cx)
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
        match k.key.as_str() {
            "escape" => {
                self.dismiss(w, cx);
                self.end_search(cx)
            }
            // On to the results, beginning with the first.
            "enter" | "down" if !k.modifiers.modified() => {
                let p = self.current();
                if p.cursor.is_none() {
                    p.select(0, Modifiers::default())
                }
                self.dismiss(w, cx)
            }
            _ => {}
        }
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
            .timer(Duration::from_millis(300))
            .await;
        let state = this.update(cx, |app, cx| {
            let i = app.panes.iter().position(|p| p.ticket == ticket)?;
            let p = &mut app.panes[i];
            if let Some(path) = moved {
                p.history.path = path;
                app.persist(cx);
                app.refresh_search(i, cx);
                return None;
            }
            Some((p.path().to_owned(), p.rows.clone()))
        });
        let Ok(Some((root, rows))) = state else {
            return;
        };
        let (left, next) = cx
            .background_executor()
            .spawn(async move {
                let next = Watch::new(&root, []).ok();
                let there = |e: &&Entry| e.path.symlink_metadata().is_ok();
                let left: Vec<_> = rows.iter().filter(there).cloned().collect();
                let left = (left.len() < rows.len()).then(|| {
                    let index = load::index(&left);
                    (Arc::new(left), index)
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
