use super::*;
use settings::FIELDS;
use view::*;

fn fields(p: &Pane, width: f32) -> impl Iterator<Item = (usize, f32)> {
    let mut left = width - 185.;
    [160., 160., 84., 145.]
        .into_iter()
        .enumerate()
        .filter_map(move |(i, w)| {
            if p.opts.fields[i] && left >= w {
                left -= w + 8.;
                Some((i + 1, w))
            } else {
                None
            }
        })
}
fn title(e: &Entry, hide: bool) -> String {
    let ext = e
        .path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    // Unknown and executable extensions must remain visible.
    if hide
        && !e.is_dir
        && matches!(
            ext.as_str(),
            "png"
                | "jpg"
                | "jpeg"
                | "txt"
                | "pdf"
                | "mp4"
                | "gif"
                | "heic"
                | "mp3"
                | "md"
                | "webp"
                | "rtf"
        )
    {
        return e
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .replace(':', "/");
    }
    name(&e.path)
}
impl Browser {
    pub fn follow(&mut self, cx: &mut Cx) {
        let p = self.current();
        p.child = Arc::default();
        if p.opts.mode != 2 || p.selected.len() != 1 {
            return;
        }
        let Some(e) = p
            .cursor
            .and_then(|j| p.rows.get(j))
            .filter(|e| e.is_folder() && p.selected.contains(&e.path))
        else {
            return;
        };
        let path = e.path.clone();
        let target = path.clone();
        let o = p.opts;
        let ticket = p.ticket;
        let task = cx
            .background_executor()
            .spawn(async move { listing::list(&path, o.hidden, o.order()).unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let rows = task.await;
            this.update(cx, |app, cx| {
                if let Some(p) = app
                    .panes
                    .iter_mut()
                    .find(|p| p.ticket == ticket && p.selected.contains(&target))
                {
                    p.child = Arc::new(rows);
                    cx.notify()
                }
            })
            .ok();
        })
        .detach()
    }
    fn item(&mut self, i: usize, j: usize, width: f32, child: bool, cx: &mut Cx) -> Stateful<Div> {
        let p = &self.panes[i];
        let rows = if child {
            p.child.clone()
        } else {
            p.rows.clone()
        };
        let e = &rows[j];
        let selected = !child && p.selected.contains(&e.path);
        let opts = p.opts;
        let grid = opts.mode == 0;
        let expanded = p.expanded.contains(&e.path);
        let depth = e
            .path
            .strip_prefix(p.path())
            .map_or(0, |path| path.components().count().saturating_sub(1));
        let mut cell = match opts.mode {
            0 => col()
                .items_center()
                .justify_center()
                .gap_1()
                .px_1()
                .h(px(opts.size + 53.))
                .w(relative(1. / p.columns as f32)),
            _ => row()
                .w_full()
                .h(px(26. + self.settings.density as f32 * 4.))
                .px_3()
                .gap_2(),
        };
        let text = title(e, self.settings.hide_extensions);
        if opts.mode == 1 {
            cell = cell.child(
                div()
                    .id(("disclose", j))
                    .ml(px(depth as f32 * 16.))
                    .text_color(rgb(DIM))
                    .w(px(8.))
                    .text_size(px(16.))
                    .child(if !e.is_folder() {
                        ""
                    } else if expanded {
                        "⌄"
                    } else {
                        "›"
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.expand(i, j, cx)
                        }),
                    ),
            );
        }
        let icon = self.icon(e, if grid { opts.size } else { 19. }, cx);
        cell = cell.child(icon).child(
            div()
                .when_else(
                    grid,
                    |s| s.w_full().text_center().text_size(px(12.)),
                    |s| s.flex_1(),
                )
                .truncate()
                .child(text),
        );
        let stamp = e.changed;
        if self
            .tags
            .get(&e.path)
            .is_none_or(|(time, _)| *time != stamp)
        {
            let key = e.path.clone();
            if self.tags.len() > 8192 {
                self.tags.clear()
            }
            self.tags.insert(key.clone(), (stamp, vec![]));
            let task = cx.background_executor().spawn(async move {
                let colors = platform::tags::read(&key)
                    .unwrap_or_default()
                    .iter()
                    .map(|s| platform::tags::index(s))
                    .filter(|i| *i > 0)
                    .take(3)
                    .collect::<Vec<_>>();
                (key, colors)
            });
            cx.spawn(async move |this, cx| {
                let (key, colors) = task.await;
                if !colors.is_empty() {
                    this.update(cx, |app, cx| {
                        if let Some((time, v)) = app.tags.get_mut(&key)
                            && *time == stamp
                        {
                            *v = colors;
                            cx.notify()
                        }
                    })
                    .ok();
                }
            })
            .detach();
        }
        if let Some((_, colors)) = self.tags.get(&e.path)
            && !colors.is_empty()
        {
            cell = cell.child(row().children(colors.iter().map(|&i| {
                div()
                    .size(px(8.))
                    .rounded_full()
                    .bg(rgb(platform::tags::COLORS[i]))
            })))
        }
        let p = &self.panes[i];
        if opts.mode == 1 {
            cell = cell.children(fields(p, width).map(|(n, w)| {
                let text = match n {
                    1 => platform::date(e.modified, self.settings.dates),
                    2 => platform::date(e.created, self.settings.dates),
                    3 => bytes(if e.is_dir && !p.sizes { None } else { e.size }),
                    _ => {
                        if e.is_folder() {
                            "Folder".into()
                        } else if e.is_symlink {
                            "Alias".into()
                        } else {
                            e.path
                                .extension()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_uppercase()
                        }
                    }
                };
                div()
                    .w(px(w))
                    .truncate()
                    .text_size(px(12.))
                    .when(n == 3, |s| s.text_right().pr_2())
                    .when(!selected, |d| d.text_color(rgb(DIM)))
                    .child(text)
            }));
        } else if opts.mode == 2 && e.is_folder() {
            cell = cell.child("›")
        }
        let path = e.path.clone();
        let folder = e.is_folder();
        let drag = if selected && p.selected.len() > 1 {
            p.drag.clone()
        } else {
            None
        }
        .unwrap_or_else(|| drag::Drag(Arc::new(vec![(path.clone(), e.is_dir)])));
        let cell = drag::source(cell.id(("item", j)), drag);
        let cell = if folder {
            drag::target(cell, path.clone(), cx)
        } else {
            cell
        };
        cell.when(self.cut.contains(&path), |d| d.opacity(0.45))
            .when(!child, |s| {
                s.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, _, w, cx| {
                        app.active = i;
                        if !selected {
                            app.current().select(j, Modifiers::default())
                        }
                        app.check_clip(cx);
                        app.run("Actions", w, cx)
                    }),
                )
            })
            .role(Role::ListItem)
            .aria_label(e.name.clone())
            .rounded_md()
            .when(selected, |s| {
                s.bg(rgb(if self.active == i { 0x1267cd } else { EDGE }))
                    .text_color(rgb(0xffffff))
            })
            .when(e.is_hidden, |s| s.opacity(0.6))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                    app.active = i;
                    if child {
                        if let Some(parent) = path.parent() {
                            app.go(parent.to_owned(), cx);
                            app.current().selected = HashSet::from([path.clone()]);
                        }
                        if event.click_count == 2 && !folder {
                            platform::open(path.clone())
                        }
                    } else {
                        if !selected
                            || event.modifiers.modified()
                            || app.current().selected.len() == 1
                        {
                            app.current().select(j, event.modifiers);
                        }
                        app.follow(cx);
                        if event.click_count == 2 {
                            app.run("Open", w, cx)
                        }
                    }
                    cx.notify();
                }),
            )
    }
    fn header(&self, i: usize, width: f32, cx: &mut Cx) -> Div {
        let p = &self.panes[i];
        row()
            .h(px(28.))
            .bg(rgb(BAR))
            .border_b_1()
            .border_color(rgb(EDGE))
            .px_3()
            .gap_2()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .children(
                std::iter::once((0, 0.))
                    .chain(fields(p, width))
                    .map(|(n, w)| {
                        let mut label = FIELDS[n].to_owned();
                        if n == p.opts.sort.0 {
                            label.push_str(if p.opts.sort.1 { "   ⌃" } else { "   ⌄" })
                        }
                        div()
                            .id(("header", n))
                            .when_else(n == 0, |s| s.pl_4().flex_1(), |s| s.w(px(w)))
                            .when(n == 3, |s| s.text_right().pr_2())
                            .truncate()
                            .child(label)
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.active = i;
                                app.run(FIELDS[n], w, cx)
                            }))
                    }),
            )
    }
    pub fn body(&self, i: usize, width: f32, cx: &mut Cx) -> Div {
        let p = &self.panes[i];
        let n = p.rows.len();
        let cols = p.columns;
        let status = if !self.message.is_empty() {
            self.message.clone()
        } else if p.selected.is_empty() {
            format!("{n} items")
        } else {
            format!("{} of {n} selected", p.selected.len())
        };
        let files = uniform_list(
            ("files", i),
            n.div_ceil(cols),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|r| {
                        row().w_full().children(
                            (r * cols..((r + 1) * cols).min(n))
                                .map(|j| app.item(i, j, width, false, cx)),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&p.scroll)
        .h_full()
        .flex_1();
        let content = drag::target(row().id(("content", i)), p.path().to_owned(), cx)
            .flex_1()
            .min_h_0()
            .mt_1()
            .px_1()
            .when_else(
                n > 0,
                |s| s.child(files),
                |s| {
                    s.child(row().flex_1().justify_center().text_color(rgb(DIM)).child(
                        if p.loading {
                            "Loading…".to_owned()
                        } else if p.error.is_empty() {
                            "This folder is empty".into()
                        } else {
                            p.error.clone()
                        },
                    ))
                },
            )
            .when(p.opts.mode == 2, |d| {
                d.child(div().h_full().w(px(1.)).bg(rgb(EDGE))).child(
                    uniform_list(
                        ("next", i),
                        p.child.len(),
                        cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|j| app.item(i, j, width, true, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .h_full()
                    .flex_1(),
                )
            });
        col()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(p.opts.mode == 1, |d| d.child(self.header(i, width, cx)))
            .child(content)
            .child(
                row()
                    .h(px(31.))
                    .px_3()
                    .gap_3()
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .border_t_1()
                    .border_color(rgb(EDGE))
                    .child(
                        div()
                            .id(("path", i))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.active = i;
                                app.run("Go to Folder", w, cx)
                            }))
                            .flex_1()
                            .truncate()
                            .child(
                                p.path()
                                    .components()
                                    .rev()
                                    .take(4)
                                    .collect::<Vec<_>>()
                                    .into_iter()
                                    .rev()
                                    .map(|c| c.as_os_str().to_string_lossy())
                                    .collect::<Vec<_>>()
                                    .join("  ›  "),
                            ),
                    )
                    .when(self.clip.files, |s| {
                        s.child(
                            button(
                                if self.clip.cut { "Move Here" } else { "Paste" },
                                "Paste",
                                cx,
                            )
                            .h(px(23.)),
                        )
                    })
                    .child(div().max_w(relative(0.5)).truncate().child(status))
                    .child(button("☷", "View Options", cx).h(px(22.))),
            )
    }
}
