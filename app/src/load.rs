use super::*;
use platform::watch::Watch;
use settings::Options;
fn tree(root: &Path, o: Options, expanded: &HashSet<PathBuf>) -> std::io::Result<Vec<Entry>> {
    let rows = listing::list(root, o.hidden, o.order())?;
    if expanded.is_empty() {
        return Ok(rows);
    }
    let mut flat = Vec::with_capacity(rows.len());
    for r in rows {
        let children = (r.is_folder() && expanded.contains(&r.path))
            .then(|| tree(&r.path, o, expanded).unwrap_or_default());
        flat.push(r);
        if let Some(children) = children {
            flat.extend(children)
        }
    }
    Ok(flat)
}
impl Browser {
    pub fn load(&mut self, i: usize, cx: &mut Cx) {
        self.serial += 1;
        let ticket = self.serial;
        let p = &mut self.panes[i];
        p.ticket = ticket;
        p.loading = true;
        p.watch = None;
        if let Some(cancel) = p.cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed)
        }
        let path = p.path().to_owned();
        let o = self.settings.get(&path);
        p.opts = o;
        p.sizes = self.settings.sizes;
        let sizes = p.sizes;
        let expanded = p.expanded.clone();
        let root = path.clone();
        let open_dirs = expanded.clone();
        let task = cx.background_executor().spawn(async move {
            let watch =
                Watch::new(std::iter::once(path.clone()).chain(expanded.iter().cloned())).ok();
            let rows = tree(&path, o, &expanded);
            let index: HashMap<_, _> = rows
                .iter()
                .flatten()
                .enumerate()
                .map(|(i, e)| (e.path.clone(), i))
                .collect();
            let dirs = if sizes {
                rows.iter()
                    .flatten()
                    .filter(|e| e.is_dir && !e.is_symlink)
                    .map(|e| e.path.clone())
                    .collect()
            } else {
                vec![]
            };
            (rows, index, watch, dirs)
        });
        cx.spawn(async move |this, cx| {
            let (result, index, watch, dirs) = task.await;
            let Some((watch, cancel)) = this
                .update(cx, |app, cx| {
                    let p = app.panes.iter_mut().find(|p| p.ticket == ticket)?;
                    p.loading = false;
                    p.error = result
                        .as_ref()
                        .err()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    let remap = |i: usize| index.get(&p.rows.get(i)?.path).copied();
                    p.selected.retain(|path| index.contains_key(path));
                    p.cursor = p.cursor.and_then(remap).or_else(|| {
                        p.selected
                            .iter()
                            .filter_map(|s| index.get(s))
                            .min()
                            .copied()
                    });
                    p.anchor = p.anchor.and_then(remap).or(p.cursor);
                    if p.rows.is_empty()
                        && let Some(j) = p.cursor
                    {
                        p.scroll
                            .scroll_to_item(j / p.columns, ScrollStrategy::Nearest)
                    }
                    browser::replace_rows(p, Arc::new(result.unwrap_or_default()), cx);
                    let watch = watch.map(|(watch, stop)| {
                        p.watch = Some(stop);
                        watch
                    });
                    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                    p.cancel = Some(cancel.clone());
                    cx.notify();
                    Some((watch, cancel))
                })
                .ok()
                .flatten()
            else {
                return;
            };
            cx.background_executor()
                .spawn(async move { drop(index) })
                .detach();
            if let Some(watch) = watch {
                let rx = watch.wait();
                let weak = this.clone();
                cx.spawn(async move |cx| {
                    if let Ok(moved) = rx.recv().await {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(70))
                            .await;
                        weak.update(cx, |app, cx| {
                            if let Some(i) = app.panes.iter().position(|p| p.ticket == ticket) {
                                if let Some(path) = moved {
                                    app.panes[i].history.path = path
                                }
                                app.load(i, cx)
                            }
                        })
                        .ok();
                    }
                })
                .detach();
            }
            let path = root;
            let expanded = open_dirs;
            if !dirs.is_empty() {
                let task = cx.background_executor().spawn(async move {
                    let job = found_core::size::start(dirs);
                    while !job.0.is_finished() {
                        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                            return None;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(80))
                    }
                    tree(&path, o, &expanded).ok()
                });
                if let Some(rows) = task.await {
                    this.update(cx, |app, cx| {
                        if let Some(p) = app.panes.iter_mut().find(|p| p.ticket == ticket) {
                            let cursor = p.cursor.and_then(|j| p.rows.get(j)).map(|r| &r.path);
                            p.cursor = rows.iter().position(|r| Some(&r.path) == cursor);
                            p.anchor = p.cursor;
                            browser::replace_rows(p, Arc::new(rows), cx);
                            cx.notify();
                        }
                    })
                    .ok();
                }
            }
        })
        .detach();
        cx.notify();
    }
    pub fn expand(&mut self, i: usize, j: usize, cx: &mut Cx) {
        let p = &mut self.panes[i];
        if let Some(e) = p.rows.get(j).filter(|e| e.is_folder()) {
            if !p.expanded.insert(e.path.clone()) {
                p.expanded.retain(|path| !path.starts_with(&e.path))
            }
            self.load(i, cx)
        }
    }
}
